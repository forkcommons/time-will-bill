//! Privacy-first, opt-in local activity sampler (never enabled by default).

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_INTERVAL_SEC: u64 = 60;
pub const DEFAULT_RETENTION_DAYS: i64 = 14;
pub const SAMPLES_FILENAME: &str = "activity-samples.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityConfig {
    pub enabled: bool,
    pub interval_sec: u64,
    pub exclusions: Vec<String>,
    pub retention_days: i64,
}

impl Default for ActivityConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_sec: DEFAULT_INTERVAL_SEC,
            exclusions: Vec::new(),
            retention_days: DEFAULT_RETENTION_DAYS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivitySample {
    pub timestamp: String,
    pub duration: u64,
    pub app: String,
    pub title: String,
    pub idle: bool,
    #[serde(default)]
    pub synced: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SamplesFile {
    updated_at: String,
    samples: Vec<ActivitySample>,
}

pub fn is_excluded(app: &str, title: &str, exclusions: &[String]) -> bool {
    let app_l = app.to_ascii_lowercase();
    let title_l = title.to_ascii_lowercase();
    exclusions.iter().any(|rule| {
        let needle = rule.trim().to_ascii_lowercase();
        !needle.is_empty() && (app_l.contains(&needle) || title_l.contains(&needle))
    })
}

pub fn prune_samples(
    samples: Vec<ActivitySample>,
    retention_days: i64,
    now: DateTime<Utc>,
) -> Vec<ActivitySample> {
    let cutoff = now - Duration::days(retention_days.max(1));
    samples
        .into_iter()
        .filter(|s| {
            DateTime::parse_from_rfc3339(&s.timestamp)
                .map(|dt| dt.with_timezone(&Utc) >= cutoff)
                .unwrap_or(false)
        })
        .collect()
}

pub fn samples_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SAMPLES_FILENAME)
}

pub fn read_samples(data_dir: &Path) -> Vec<ActivitySample> {
    let path = samples_path(data_dir);
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<SamplesFile>(&raw)
        .map(|f| f.samples)
        .unwrap_or_default()
}

pub fn write_samples(data_dir: &Path, samples: &[ActivitySample]) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("cannot create activity dir: {e}"))?;
    let path = samples_path(data_dir);
    let payload = SamplesFile {
        updated_at: Utc::now().to_rfc3339(),
        samples: samples.to_vec(),
    };
    let json = serde_json::to_string(&payload).map_err(|e| format!("serialize error: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("write error: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn purge_samples(data_dir: &Path) -> Result<(), String> {
    write_samples(data_dir, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_matching_apps_and_prunes_old_samples() {
        let rules = vec!["1password".to_owned(), "private".to_owned()];
        assert!(is_excluded("1Password", "Vault", &rules));
        assert!(is_excluded("Browser", "Private Tab", &rules));
        assert!(!is_excluded("Code", "main.rs", &rules));

        let now = Utc::now();
        let fresh = ActivitySample {
            timestamp: (now - Duration::days(2)).to_rfc3339(),
            duration: 60,
            app: "Code".to_owned(),
            title: "desktop".to_owned(),
            idle: false,
            synced: false,
        };
        let stale = ActivitySample {
            timestamp: (now - Duration::days(20)).to_rfc3339(),
            duration: 60,
            app: "Code".to_owned(),
            title: "old".to_owned(),
            idle: false,
            synced: false,
        };
        let kept = prune_samples(vec![fresh.clone(), stale], 14, now);
        assert_eq!(kept, vec![fresh]);
    }
}
