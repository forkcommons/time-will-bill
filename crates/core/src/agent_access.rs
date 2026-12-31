//! Fail-closed operator policy, rate limiting, and audit trail for delegated AI agents.
//!
//! State lives in `<data_dir>/agent-access.json` with Unix `0600` permissions at creation time.
//! Defaults match the ForkCommons Agent-Ready Standard v1.0:
//! - `public_agents_enabled`: `true` (`ai-input=yes`)
//! - `ai_training_allowed`: `false` (`ai-train=no`)
//! - `delegated_agents_enabled`: `false` (OFF until an operator explicitly enables it)
//! - `rate_limit_per_minute`: `60` (bounded `1..=600`)

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant as MonoInstant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ts_rs::TS;

use crate::private;
use crate::seal::hex;

pub const SIDECAR_FILENAME: &str = "agent-access.json";
pub const MAX_AUDIT_ENTRIES: usize = 500;
pub const MAX_RATE_LIMIT_KEYS: usize = 4096;
pub const DEFAULT_RATE_LIMIT_PER_MINUTE: u32 = 60;
pub const MAX_RATE_LIMIT_PER_MINUTE: u32 = 600;
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
pub const MAX_MCP_BODY_BYTES: usize = 64 * 1024;

pub const ENV_PUBLIC_AGENTS: &str = "TWB_PUBLIC_AGENTS_ENABLED";
pub const ENV_AI_TRAINING: &str = "TWB_AI_TRAINING_ALLOWED";
pub const ENV_DELEGATED_AGENTS: &str = "TWB_DELEGATED_AGENTS_ENABLED";
pub const ENV_RATE_LIMIT: &str = "TWB_AGENT_RATE_LIMIT_PER_MINUTE";

pub const HUMAN_ONLY_GATES: &[&str] = &[
    "Agent Access policy and audit administration (/api/v1/agent-access/*)",
    "API token administration and OAuth, user, and role mutation administration",
    "Initial office setup and SSO provider configuration",
];

fn default_true() -> bool {
    true
}

fn default_rate_limit() -> u32 {
    DEFAULT_RATE_LIMIT_PER_MINUTE
}

/// Operator-controlled Agent Access policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct AgentAccessPolicy {
    #[serde(default = "default_true")]
    pub public_agents_enabled: bool,
    #[serde(default)]
    pub ai_training_allowed: bool,
    #[serde(default)]
    pub delegated_agents_enabled: bool,
    #[serde(default = "default_rate_limit")]
    pub rate_limit_per_minute: u32,
}

impl Default for AgentAccessPolicy {
    fn default() -> Self {
        Self {
            public_agents_enabled: true,
            ai_training_allowed: false,
            delegated_agents_enabled: false,
            rate_limit_per_minute: DEFAULT_RATE_LIMIT_PER_MINUTE,
        }
    }
}

/// Partial update accepted by `PATCH /api/v1/agent-access/policy`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct AgentAccessPolicyPatch {
    pub public_agents_enabled: Option<bool>,
    pub ai_training_allowed: Option<bool>,
    pub delegated_agents_enabled: Option<bool>,
    pub rate_limit_per_minute: Option<u32>,
}

/// Persisted record of one authenticated non-`ping`, non-`429` delegated agent call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct AgentAuditEntry {
    pub timestamp: String,
    pub token_id: String,
    pub token_name: String,
    pub method: String,
    pub path_or_tool: String,
    pub outcome: String,
    pub status_code: u16,
}

/// Bounded in-memory counters for rejected/unauthenticated probes (zero disk churn).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RejectedCallSummary {
    pub disabled: u64,
    pub unauthorized: u64,
    pub rate_limited: u64,
    pub forbidden: u64,
    pub bad_request: u64,
    pub payload_too_large: u64,
}

/// Response body for `GET /api/v1/agent-access/policy`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AgentAccessStatus {
    pub policy: AgentAccessPolicy,
    pub content_signal: String,
    pub ping_count: u64,
    pub rejected_summary: RejectedCallSummary,
    pub corrupt_state_detected: bool,
    pub env_overrides: Vec<String>,
}

/// Response body for `GET /api/v1/agent-access/audit`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AgentAuditResponse {
    pub entries: Vec<AgentAuditEntry>,
    pub ping_count: u64,
    pub rejected_summary: RejectedCallSummary,
}

/// On-disk sidecar representation. All top-level fields required when validating loaded files.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SidecarFile {
    schema_version: u32,
    policy: AgentAccessPolicy,
    audit: Vec<AgentAuditEntry>,
}

/// Strict env-flag parser: missing/empty returns `default`; invalid/typo fails closed to `false`.
pub fn parse_bool_env(raw: Option<&str>, name: &str, default: bool) -> bool {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return default;
    };
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        other => {
            tracing::warn!("invalid boolean for {name}={other:?}; failing closed to false");
            false
        }
    }
}

pub fn parse_rate_limit_env(raw: Option<&str>, name: &str, default: u32) -> u32 {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return default;
    };
    match value.parse::<u32>() {
        Ok(n) if (1..=MAX_RATE_LIMIT_PER_MINUTE).contains(&n) => n,
        _ => {
            tracing::warn!(
                "invalid rate limit for {name}={value:?} (must be 1..={MAX_RATE_LIMIT_PER_MINUTE}); using {default}"
            );
            default
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct EnvOverrides {
    pub public_agents_enabled: Option<bool>,
    pub ai_training_allowed: Option<bool>,
    pub delegated_agents_enabled: Option<bool>,
    pub rate_limit_per_minute: Option<u32>,
    pub rate_limit_invalid: bool,
}

impl EnvOverrides {
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let public = lookup(ENV_PUBLIC_AGENTS).and_then(|v| {
            (!v.trim().is_empty()).then(|| parse_bool_env(Some(&v), ENV_PUBLIC_AGENTS, false))
        });
        let train = lookup(ENV_AI_TRAINING).and_then(|v| {
            (!v.trim().is_empty()).then(|| parse_bool_env(Some(&v), ENV_AI_TRAINING, false))
        });
        let delegated = lookup(ENV_DELEGATED_AGENTS).and_then(|v| {
            (!v.trim().is_empty()).then(|| parse_bool_env(Some(&v), ENV_DELEGATED_AGENTS, false))
        });
        let mut rate_limit_invalid = false;
        let rate = lookup(ENV_RATE_LIMIT).and_then(|v| {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return None;
            }
            match trimmed.parse::<u32>() {
                Ok(n) if (1..=MAX_RATE_LIMIT_PER_MINUTE).contains(&n) => Some(n),
                _ => {
                    tracing::warn!(
                        "invalid rate limit for {ENV_RATE_LIMIT}={trimmed:?} (must be 1..={MAX_RATE_LIMIT_PER_MINUTE}); clamping to <= {DEFAULT_RATE_LIMIT_PER_MINUTE}"
                    );
                    rate_limit_invalid = true;
                    None
                }
            }
        });
        Self {
            public_agents_enabled: public,
            ai_training_allowed: train,
            delegated_agents_enabled: delegated,
            rate_limit_per_minute: rate,
            rate_limit_invalid,
        }
    }

    pub fn active_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        if self.public_agents_enabled.is_some() {
            names.push(ENV_PUBLIC_AGENTS.to_owned());
        }
        if self.ai_training_allowed.is_some() {
            names.push(ENV_AI_TRAINING.to_owned());
        }
        if self.delegated_agents_enabled.is_some() {
            names.push(ENV_DELEGATED_AGENTS.to_owned());
        }
        if self.rate_limit_per_minute.is_some() || self.rate_limit_invalid {
            names.push(ENV_RATE_LIMIT.to_owned());
        }
        names
    }

    pub fn apply(&self, mut policy: AgentAccessPolicy) -> AgentAccessPolicy {
        if let Some(v) = self.public_agents_enabled {
            policy.public_agents_enabled = v;
        }
        if let Some(v) = self.ai_training_allowed {
            policy.ai_training_allowed = v;
        }
        if let Some(v) = self.delegated_agents_enabled {
            policy.delegated_agents_enabled = v;
        }
        if let Some(v) = self.rate_limit_per_minute {
            policy.rate_limit_per_minute = v;
        } else if self.rate_limit_invalid {
            policy.rate_limit_per_minute = policy
                .rate_limit_per_minute
                .min(DEFAULT_RATE_LIMIT_PER_MINUTE);
        }
        policy
    }
}

/// Strip CR/LF and control characters so dynamic strings cannot inject lines in `robots.txt`/`llms.txt`.
pub fn sanitize_line(text: &str) -> String {
    text.chars()
        .map(|c| if c >= ' ' && c != '\x7f' { c } else { ' ' })
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn render_content_signal(policy: &AgentAccessPolicy) -> String {
    let ai_train = if policy.ai_training_allowed {
        "yes"
    } else {
        "no"
    };
    let ai_input = if policy.public_agents_enabled {
        "yes"
    } else {
        "no"
    };
    format!("Content-Signal: ai-train={ai_train}, search=yes, ai-input={ai_input}")
}

pub fn render_robots_txt(policy: &AgentAccessPolicy) -> String {
    let mut lines = vec!["User-agent: *".to_owned(), render_content_signal(policy)];
    if policy.public_agents_enabled {
        lines.push("Allow: /health".to_owned());
        lines.push("Allow: /llms.txt".to_owned());
        lines.push("Allow: /api/public/".to_owned());
        lines.push("Allow: /api/docs/".to_owned());
    } else {
        lines.push("Disallow: /".to_owned());
    }
    lines.push("Disallow: /api/v1/".to_owned());
    lines.push("Disallow: /mcp".to_owned());
    lines.join("\n") + "\n"
}

pub fn render_llms_txt(company_name: &str, version: &str, policy: &AgentAccessPolicy) -> String {
    let title = if company_name.trim().is_empty() {
        "Time Will Bill".to_owned()
    } else {
        format!("Time Will Bill — {}", sanitize_line(company_name))
    };
    let pub_state = if policy.public_agents_enabled {
        "on"
    } else {
        "off"
    };
    let train_state = if policy.ai_training_allowed {
        "on"
    } else {
        "off"
    };
    let mcp_state = if policy.delegated_agents_enabled {
        "on"
    } else {
        "off"
    };
    let mut out = format!(
        "# {title}\n\n\
         > Self-hosted, open-source time tracking, expenses, and billing on SQLite (GPL-3.0-only).\n\n\
         - Version: {}\n\
         - License: GPL-3.0-only\n\
         - Public agent read access (ai-input): {pub_state}\n\
         - AI model training crawlers (ai-train): {train_state}\n\
         - Delegated agent MCP access (POST /mcp): {mcp_state} (off by default)\n\n\
         ## Public Endpoints\n\n\
         - `/health`: Unauthenticated JSON liveness check.\n\
         - `/api/v1/health`: Existing health check with failed-event count.\n\
         - `/robots.txt`: Crawler rules and Content-Signal directive.\n\
         - `/llms.txt`: This summary.\n\
         - `/api/public/info`: Effective public agent policy and endpoint metadata.\n\
         - `/api/public/openapi.json`: Filtered OpenAPI schema (public GET routes only).\n\
         - `/api/docs/`: Offline REST API documentation page.\n\n\
         ## Delegated Agent Access (MCP)\n\n\
         - HTTP endpoint: `POST /mcp` (Streamable HTTP JSON-RPC 2.0; requires operator toggle ON + scoped Bearer API key).\n\
         - Local CLI: `twb mcp --data <folder> --api-key <key>` (stdio).\n\
         - Admin controls (human session only): `GET/PATCH /api/v1/agent-access/policy`, `GET /api/v1/agent-access/audit`.\n\n\
         ## Human-Only Gates\n\n",
        sanitize_line(version)
    );
    for gate in HUMAN_ONLY_GATES {
        out.push_str(&format!("- {gate}\n"));
    }
    out.push_str(
        "\n## Links\n\n\
         - Website: https://forkcommons.github.io/time-will-bill/\n\
         - Source code: https://github.com/forkcommons/time-will-bill\n\
         - Agent API guide: https://github.com/forkcommons/time-will-bill/blob/rebuild/docs/AGENT-API.md\n",
    );
    out
}

/// Strictly validate a loaded sidecar JSON byte slice (no silent missing-field coercion).
fn parse_sidecar(bytes: &[u8]) -> io::Result<SidecarFile> {
    let parsed: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "sidecar root must be object"))?;
    for required in ["schema_version", "policy", "audit"] {
        if !obj.contains_key(required) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("missing required field '{required}'"),
            ));
        }
    }
    let pol = obj
        .get("policy")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "policy must be object"))?;
    for field in [
        "public_agents_enabled",
        "ai_training_allowed",
        "delegated_agents_enabled",
        "rate_limit_per_minute",
    ] {
        if !pol.contains_key(field) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("missing policy field '{field}'"),
            ));
        }
    }
    let sidecar: SidecarFile = serde_json::from_value(parsed)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if sidecar.schema_version != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported schema_version {}", sidecar.schema_version),
        ));
    }
    if !(1..=MAX_RATE_LIMIT_PER_MINUTE).contains(&sidecar.policy.rate_limit_per_minute) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "rate_limit_per_minute out of range",
        ));
    }
    if sidecar.audit.len() > MAX_AUDIT_ENTRIES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "audit log exceeds max {MAX_AUDIT_ENTRIES} entries (got {})",
                sidecar.audit.len()
            ),
        ));
    }
    Ok(sidecar)
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn quarantine_corrupt(path: &Path, raw: &[u8]) -> io::Result<PathBuf> {
    let digest = Sha256::digest(raw);
    let hash12 = &hex(&digest)[..12];
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(SIDECAR_FILENAME);
    // Deduplicate by content hash so repeated restarts with the same corrupt file do not flood disk.
    let backup = path.with_file_name(format!("{file_name}.corrupt.{hash12}"));
    if backup.exists() {
        return Ok(backup);
    }
    let mut file = private::new_file().truncate(true).open(&backup)?;
    file.write_all(raw)?;
    file.sync_all()?;
    Ok(backup)
}

fn atomic_write_sidecar(path: &Path, sidecar: &SidecarFile) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(sidecar)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(SIDECAR_FILENAME);
    let tmp = path.with_file_name(format!(
        "{file_name}.tmp-{}-{}",
        unix_ms(),
        std::process::id()
    ));
    let mut file = private::new_file().truncate(true).open(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(dir) = std::fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Non-mutating validation helper for `twb doctor --json`.
pub fn check_sidecar_read_only(data_dir: &Path) -> std::result::Result<String, String> {
    let path = data_dir.join(SIDECAR_FILENAME);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(
            "Not yet created (safe defaults apply: delegated MCP OFF, AI training OFF).".to_owned(),
        ),
        Err(e) => Err(format!("Cannot stat {}: {e}", path.display())),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!("{} is not a regular file.", path.display()));
            }
            let raw =
                std::fs::read(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
            let sidecar =
                parse_sidecar(&raw).map_err(|e| format!("Corrupt {}: {e}", path.display()))?;
            Ok(format!(
                "Valid (public={}, ai_train={}, delegated_mcp={}, audit_entries={}).",
                sidecar.policy.public_agents_enabled,
                sidecar.policy.ai_training_allowed,
                sidecar.policy.delegated_agents_enabled,
                sidecar.audit.len()
            ))
        }
    }
}

struct MemoryState {
    policy: AgentAccessPolicy,
    audit: VecDeque<AgentAuditEntry>,
    ping_count: u64,
    rejected: RejectedCallSummary,
    corrupt_detected: bool,
    quarantine_failed: bool,
    windows: BTreeMap<String, VecDeque<MonoInstant>>,
}

struct Inner {
    path: PathBuf,
    env: EnvOverrides,
    mem: Mutex<MemoryState>,
    io_lock: tokio::sync::Mutex<()>,
}

const LOCK_FILENAME: &str = "agent-access.json.lock";

enum DiskSidecar {
    Missing,
    Valid(SidecarFile),
    Corrupt(String),
}

fn read_disk_sidecar(path: &Path) -> DiskSidecar {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => DiskSidecar::Missing,
        Err(e) => DiskSidecar::Corrupt(format!("cannot stat {}: {e}", path.display())),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return DiskSidecar::Corrupt(format!("{} is not a regular file", path.display()));
            }
            match std::fs::read(path) {
                Err(e) => DiskSidecar::Corrupt(format!("cannot read {}: {e}", path.display())),
                Ok(raw) => match parse_sidecar(&raw) {
                    Ok(sidecar) => DiskSidecar::Valid(sidecar),
                    Err(e) => DiskSidecar::Corrupt(format!("corrupt {}: {e}", path.display())),
                },
            }
        }
    }
}

fn closed_policy() -> AgentAccessPolicy {
    AgentAccessPolicy {
        public_agents_enabled: false,
        ai_training_allowed: false,
        delegated_agents_enabled: false,
        rate_limit_per_minute: DEFAULT_RATE_LIMIT_PER_MINUTE,
    }
}

fn acquire_file_lock(sidecar_path: &Path) -> io::Result<std::fs::File> {
    let lock_path = sidecar_path.with_file_name(LOCK_FILENAME);
    let file = private::new_file()
        .read(true)
        .truncate(false)
        .open(&lock_path)?;
    let deadline = MonoInstant::now() + LOCK_TIMEOUT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if MonoInstant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "agent-access cross-process lock timed out",
                ));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Thread-safe, fail-closed agent-access store attached to [`crate::App`].
#[derive(Clone)]
pub struct AgentAccessStore(Arc<Inner>);

impl AgentAccessStore {
    /// Load or initialize policy from `<data_dir>/agent-access.json` without creating the file on
    /// clean boot. Corrupt files fail closed and are quarantined (with Unix `0600`).
    pub fn load(data_dir: &Path) -> Self {
        Self::load_with_env(data_dir, EnvOverrides::from_env())
    }

    pub fn load_with_env(data_dir: &Path, env: EnvOverrides) -> Self {
        let path = data_dir.join(SIDECAR_FILENAME);
        let mut policy = AgentAccessPolicy::default();
        let mut audit = VecDeque::new();
        let mut corrupt_detected = false;
        let mut quarantine_failed = false;

        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!("cannot stat {}: {e}; failing closed", path.display());
                corrupt_detected = true;
                quarantine_failed = true;
                policy = AgentAccessPolicy {
                    public_agents_enabled: false,
                    ai_training_allowed: false,
                    delegated_agents_enabled: false,
                    rate_limit_per_minute: DEFAULT_RATE_LIMIT_PER_MINUTE,
                };
            }
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    tracing::warn!("{} is not a regular file; failing closed", path.display());
                    corrupt_detected = true;
                    quarantine_failed = true;
                    policy = AgentAccessPolicy {
                        public_agents_enabled: false,
                        ai_training_allowed: false,
                        delegated_agents_enabled: false,
                        rate_limit_per_minute: DEFAULT_RATE_LIMIT_PER_MINUTE,
                    };
                } else {
                    match std::fs::read(&path) {
                        Err(e) => {
                            tracing::warn!("cannot read {}: {e}; failing closed", path.display());
                            corrupt_detected = true;
                            quarantine_failed = true;
                            policy = AgentAccessPolicy {
                                public_agents_enabled: false,
                                ai_training_allowed: false,
                                delegated_agents_enabled: false,
                                rate_limit_per_minute: DEFAULT_RATE_LIMIT_PER_MINUTE,
                            };
                        }
                        Ok(raw) => match parse_sidecar(&raw) {
                            Ok(sidecar) => {
                                policy = sidecar.policy;
                                for entry in sidecar.audit.into_iter().take(MAX_AUDIT_ENTRIES) {
                                    audit.push_back(entry);
                                }
                            }
                            Err(e) => {
                                tracing::warn!(
                                    "corrupt {}: {e}; failing closed and quarantining",
                                    path.display()
                                );
                                corrupt_detected = true;
                                policy = AgentAccessPolicy {
                                    public_agents_enabled: false,
                                    ai_training_allowed: false,
                                    delegated_agents_enabled: false,
                                    rate_limit_per_minute: DEFAULT_RATE_LIMIT_PER_MINUTE,
                                };
                                match quarantine_corrupt(&path, &raw) {
                                    Ok(backup) => {
                                        tracing::warn!(
                                            "quarantined corrupt sidecar to {}",
                                            backup.display()
                                        );
                                    }
                                    Err(qe) => {
                                        tracing::error!(
                                            "failed to quarantine corrupt sidecar {}: {qe}; refusing future overwrites",
                                            path.display()
                                        );
                                        quarantine_failed = true;
                                    }
                                }
                            }
                        },
                    }
                }
            }
        }

        Self(Arc::new(Inner {
            path,
            env,
            mem: Mutex::new(MemoryState {
                policy,
                audit,
                ping_count: 0,
                rejected: RejectedCallSummary::default(),
                corrupt_detected,
                quarantine_failed,
                windows: BTreeMap::new(),
            }),
            io_lock: tokio::sync::Mutex::new(()),
        }))
    }

    /// Re-read policy and audit state from `<data_dir>/agent-access.json` so a separate process
    /// (such as `twb mcp` over stdio) immediately obeys operator toggles made in the server.
    /// Missing files leave in-memory defaults intact; corrupt/symlinked files fail closed.
    pub fn refresh_from_disk(&self) {
        match read_disk_sidecar(&self.0.path) {
            DiskSidecar::Missing => {}
            DiskSidecar::Valid(sidecar) => {
                let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
                mem.policy = sidecar.policy;
                mem.audit = sidecar.audit.into_iter().take(MAX_AUDIT_ENTRIES).collect();
                mem.corrupt_detected = false;
            }
            DiskSidecar::Corrupt(reason) => {
                tracing::warn!("{reason}; failing closed");
                let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
                mem.policy = closed_policy();
                mem.corrupt_detected = true;
            }
        }
    }

    pub fn effective_policy(&self) -> AgentAccessPolicy {
        let mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
        self.0.env.apply(mem.policy.clone())
    }

    pub fn status(&self) -> AgentAccessStatus {
        let mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
        let policy = self.0.env.apply(mem.policy.clone());
        AgentAccessStatus {
            content_signal: render_content_signal(&policy),
            policy,
            ping_count: mem.ping_count,
            rejected_summary: mem.rejected.clone(),
            corrupt_state_detected: mem.corrupt_detected,
            env_overrides: self.0.env.active_names(),
        }
    }

    pub fn audit_snapshot(&self) -> AgentAuditResponse {
        let mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
        AgentAuditResponse {
            entries: mem.audit.iter().cloned().collect(),
            ping_count: mem.ping_count,
            rejected_summary: mem.rejected.clone(),
        }
    }

    pub fn record_ping(&self) {
        let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
        mem.ping_count = mem.ping_count.saturating_add(1);
    }

    pub fn record_rejected(&self, kind: &str) {
        let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
        match kind {
            "disabled" => mem.rejected.disabled = mem.rejected.disabled.saturating_add(1),
            "unauthorized" => {
                mem.rejected.unauthorized = mem.rejected.unauthorized.saturating_add(1)
            }
            "rate_limited" => {
                mem.rejected.rate_limited = mem.rejected.rate_limited.saturating_add(1)
            }
            "forbidden" => mem.rejected.forbidden = mem.rejected.forbidden.saturating_add(1),
            "bad_request" => mem.rejected.bad_request = mem.rejected.bad_request.saturating_add(1),
            "payload_too_large" => {
                mem.rejected.payload_too_large = mem.rejected.payload_too_large.saturating_add(1)
            }
            _ => {}
        }
    }

    /// Bounded monotonic sliding-window rate limiter. Returns `Ok(())` or `Err(retry_after_secs)`.
    pub fn check_rate_limit(&self, key: &str) -> std::result::Result<(), u64> {
        let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
        let limit = self
            .0
            .env
            .apply(mem.policy.clone())
            .rate_limit_per_minute
            .clamp(1, MAX_RATE_LIMIT_PER_MINUTE) as usize;
        let window = Duration::from_secs(60);
        let now = MonoInstant::now();
        if !mem.windows.contains_key(key) && mem.windows.len() >= MAX_RATE_LIMIT_KEYS {
            mem.windows
                .retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < window));
            if mem.windows.len() >= MAX_RATE_LIMIT_KEYS
                && let Some(oldest_key) = mem
                    .windows
                    .iter()
                    .min_by_key(|(_, q)| q.back().copied())
                    .map(|(k, _)| k.clone())
            {
                mem.windows.remove(&oldest_key);
            }
        }
        let q = mem.windows.entry(key.to_owned()).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) >= window) {
            q.pop_front();
        }
        if q.len() >= limit {
            let oldest = *q.front().unwrap_or(&now);
            let elapsed = now.duration_since(oldest);
            let retry_after = window
                .saturating_sub(elapsed)
                .as_secs()
                .saturating_add(1)
                .max(1);
            return Err(retry_after);
        }
        q.push_back(now);
        Ok(())
    }

    /// Persist a policy patch atomically under a cross-process file lock, merging any audit
    /// entries written by another process (`twb mcp`). Refuses overwrite if corrupt backup failed
    /// or lock timed out.
    pub async fn update_policy(
        &self,
        patch: AgentAccessPolicyPatch,
    ) -> std::result::Result<AgentAccessStatus, String> {
        if let Some(rate) = patch.rate_limit_per_minute
            && !(1..=MAX_RATE_LIMIT_PER_MINUTE).contains(&rate)
        {
            return Err(format!(
                "rate_limit_per_minute must be between 1 and {MAX_RATE_LIMIT_PER_MINUTE}."
            ));
        }
        let _guard = tokio::time::timeout(LOCK_TIMEOUT, self.0.io_lock.lock())
            .await
            .map_err(|_| "Agent access store lock timed out.".to_owned())?;
        let (fallback_policy, fallback_audit) = {
            let mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
            if mem.quarantine_failed {
                return Err(
                    "Refusing to overwrite unreadable agent-access.json because backup failed."
                        .to_owned(),
                );
            }
            (
                mem.policy.clone(),
                mem.audit.iter().cloned().collect::<Vec<_>>(),
            )
        };
        let path = self.0.path.clone();
        let sidecar = tokio::task::spawn_blocking(move || -> io::Result<SidecarFile> {
            let _file_lock = acquire_file_lock(&path)?;
            let (base_policy, base_audit) = match read_disk_sidecar(&path) {
                DiskSidecar::Valid(disk) => (disk.policy, disk.audit),
                DiskSidecar::Missing | DiskSidecar::Corrupt(_) => (fallback_policy, fallback_audit),
            };
            let mut next = base_policy;
            if let Some(v) = patch.public_agents_enabled {
                next.public_agents_enabled = v;
            }
            if let Some(v) = patch.ai_training_allowed {
                next.ai_training_allowed = v;
            }
            if let Some(v) = patch.delegated_agents_enabled {
                next.delegated_agents_enabled = v;
            }
            if let Some(v) = patch.rate_limit_per_minute {
                next.rate_limit_per_minute = v;
            }
            let sidecar = SidecarFile {
                schema_version: 1,
                policy: next,
                audit: base_audit.into_iter().take(MAX_AUDIT_ENTRIES).collect(),
            };
            atomic_write_sidecar(&path, &sidecar)?;
            Ok(sidecar)
        })
        .await
        .map_err(|e| format!("Failed to persist agent-access policy: {e}"))?
        .map_err(|e| format!("Failed to persist agent-access policy: {e}"))?;
        {
            let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
            mem.policy = sidecar.policy;
            mem.audit = sidecar.audit.into_iter().collect();
            mem.corrupt_detected = false;
        }
        Ok(self.status())
    }

    /// Record an authenticated non-`ping`, non-`429` agent call in memory and persist atomically
    /// under a cross-process file lock. Always re-reads policy from disk before writing so a
    /// stale process (such as `twb mcp`) can never overwrite an operator's OFF switch.
    pub async fn record_audit(&self, entry: AgentAuditEntry) {
        let should_persist = {
            let mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
            !mem.quarantine_failed
        };
        if !should_persist {
            let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
            mem.audit.push_front(entry);
            while mem.audit.len() > MAX_AUDIT_ENTRIES {
                mem.audit.pop_back();
            }
            return;
        }
        let Ok(_guard) = tokio::time::timeout(LOCK_TIMEOUT, self.0.io_lock.lock()).await else {
            tracing::warn!(
                "agent-access audit lock timeout; entry kept in memory, disk persist skipped"
            );
            let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
            mem.audit.push_front(entry);
            while mem.audit.len() > MAX_AUDIT_ENTRIES {
                mem.audit.pop_back();
            }
            return;
        };
        let (fallback_policy, fallback_audit) = {
            let mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
            if mem.quarantine_failed {
                drop(mem);
                let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
                mem.audit.push_front(entry);
                while mem.audit.len() > MAX_AUDIT_ENTRIES {
                    mem.audit.pop_back();
                }
                return;
            }
            (
                mem.policy.clone(),
                mem.audit.iter().cloned().collect::<Vec<_>>(),
            )
        };
        let path = self.0.path.clone();
        let entry_for_disk = entry.clone();
        enum AuditDiskResult {
            Written(SidecarFile),
            Corrupt(String),
        }
        let res = tokio::task::spawn_blocking(move || -> io::Result<AuditDiskResult> {
            let _file_lock = acquire_file_lock(&path)?;
            let (policy, mut audit) = match read_disk_sidecar(&path) {
                DiskSidecar::Valid(disk) => (disk.policy, disk.audit),
                DiskSidecar::Missing => (fallback_policy, fallback_audit),
                DiskSidecar::Corrupt(reason) => return Ok(AuditDiskResult::Corrupt(reason)),
            };
            audit.insert(0, entry_for_disk);
            audit.truncate(MAX_AUDIT_ENTRIES);
            let sidecar = SidecarFile {
                schema_version: 1,
                policy,
                audit,
            };
            atomic_write_sidecar(&path, &sidecar)?;
            Ok(AuditDiskResult::Written(sidecar))
        })
        .await;
        match res {
            Ok(Ok(AuditDiskResult::Written(sidecar))) => {
                let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
                mem.policy = sidecar.policy;
                mem.audit = sidecar.audit.into_iter().collect();
                mem.corrupt_detected = false;
            }
            Ok(Ok(AuditDiskResult::Corrupt(reason))) => {
                tracing::warn!("{reason}; failing closed and skipping audit overwrite");
                let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
                mem.policy = closed_policy();
                mem.corrupt_detected = true;
                mem.audit.push_front(entry);
                while mem.audit.len() > MAX_AUDIT_ENTRIES {
                    mem.audit.pop_back();
                }
            }
            Ok(Err(e)) => {
                tracing::warn!("failed to persist agent-access audit log: {e}");
                let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
                mem.audit.push_front(entry);
                while mem.audit.len() > MAX_AUDIT_ENTRIES {
                    mem.audit.pop_back();
                }
            }
            Err(e) => {
                tracing::warn!("failed to persist agent-access audit log task: {e}");
                let mut mem = self.0.mem.lock().unwrap_or_else(|e| e.into_inner());
                mem.audit.push_front(entry);
                while mem.audit.len() > MAX_AUDIT_ENTRIES {
                    mem.audit.pop_back();
                }
            }
        }
    }
}
