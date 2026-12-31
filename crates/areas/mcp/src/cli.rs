//! `twb mcp`: the MCP server over stdin and stdout, for a local AI assistant.
//!
//! Each line is one JSON-RPC message. Only MCP messages go to stdout; notes go to stderr. The key
//! comes from `--api-key`, `TWB_API_TOKEN` or `TIMETRACKER_API_TOKEN` (the old name).

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{Value, json};
use twb_core::agent_access::{AgentAuditEntry, MAX_MCP_BODY_BYTES};
use twb_core::{App, Area, Options};

use crate::api::path_or_tool_for;
use crate::backend::{self, Backend, Caller};
use crate::protocol;

/// One line in, one line out (or nothing for a notification).
/// Enforces the exact same `AgentAccessStore` policy, body cap, rate limit, ping isolation,
/// and audit trail as `POST /mcp`.
pub async fn handle_line(backend: &Backend, line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let store = backend.app.agent_access();
    store.refresh_from_disk();
    if !store.effective_policy().delegated_agents_enabled {
        store.record_rejected("disabled");
        return Some(
            json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32001, "message": "Delegated MCP agent access is disabled by the operator."},
            })
            .to_string(),
        );
    }
    if trimmed.len() > MAX_MCP_BODY_BYTES {
        store.record_rejected("payload_too_large");
        return Some(
            json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32600, "message": "MCP request body exceeds 64 KiB."},
            })
            .to_string(),
        );
    }
    let value: Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(_) => {
            store.record_rejected("bad_request");
            return Some(
                json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {"code": -32700, "message": "Parse error"},
                })
                .to_string(),
            );
        }
    };
    if !value.is_object() {
        store.record_rejected("bad_request");
        let msg = if value.is_array() {
            "Batch requests are not supported; send one JSON-RPC object per line."
        } else {
            "Invalid Request"
        };
        return Some(
            json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32600, "message": msg},
            })
            .to_string(),
        );
    }
    let rate_key = backend
        .caller
        .user_id
        .map(|id| format!("stdio:user:{id}"))
        .unwrap_or_else(|| "stdio".to_owned());
    if let Err(retry_after) = store.check_rate_limit(&rate_key) {
        store.record_rejected("rate_limited");
        return Some(
            json!({
                "jsonrpc": "2.0",
                "id": value.get("id").cloned().unwrap_or(Value::Null),
                "error": {"code": -32002, "message": format!("Too many MCP requests. Retry after {retry_after}s.")},
            })
            .to_string(),
        );
    }
    let reply = protocol::handle_one(backend, &value).await;
    let (path_or_tool, is_ping) = path_or_tool_for(&value);
    if is_ping {
        store.record_ping();
    } else {
        let outcome = match &reply {
            Some(v) if v.get("error").is_some() => "error",
            Some(v)
                if v.get("result")
                    .and_then(|r| r.get("isError"))
                    .and_then(Value::as_bool)
                    == Some(true) =>
            {
                "tool_error"
            }
            None => "accepted",
            _ => "ok",
        };
        let status_code = if reply.is_some() { 200 } else { 202 };
        store
            .record_audit(AgentAuditEntry {
                timestamp: backend.app.now().to_string(),
                token_id: "stdio".to_owned(),
                token_name: "stdio".to_owned(),
                method: "STDIO".to_owned(),
                path_or_tool,
                outcome: outcome.to_owned(),
                status_code,
            })
            .await;
    }
    reply.map(|reply| reply.to_string())
}

/// Reads JSON-RPC messages from stdin until it ends; writes the replies to stdout.
async fn serve_stdin(backend: &Backend) -> Result<(), String> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Option<String>>(32);
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(text) => {
                    if tx.blocking_send(Some(text)).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.blocking_send(None);
    });
    let stdout = std::io::stdout();
    while let Some(item) = rx.recv().await {
        let Some(line) = item else { break };
        if let Some(reply) = handle_line(backend, &line).await {
            let mut out = stdout.lock();
            writeln!(out, "{reply}").map_err(|e| e.to_string())?;
            out.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// `twb mcp [--data <folder>] [--api-key <key>]`.
pub async fn run(
    data_dir: PathBuf,
    api_key: Option<String>,
    areas: Vec<Area>,
) -> Result<(), String> {
    let key = api_key
        .or_else(|| std::env::var("TWB_API_TOKEN").ok())
        .or_else(|| std::env::var("TIMETRACKER_API_TOKEN").ok())
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .ok_or_else(|| {
            "An API key is needed for `twb mcp`: set TWB_API_TOKEN (or TIMETRACKER_API_TOKEN), \
             or give --api-key <key>."
                .to_owned()
        })?;
    let options = Options {
        data_dir,
        trusted_proxies: Vec::new(),
    };
    let app = App::open(options, areas).await.map_err(|e| e.message)?;
    app.agent_access().refresh_from_disk();
    if !app
        .agent_access()
        .effective_policy()
        .delegated_agents_enabled
    {
        app.agent_access().record_rejected("disabled");
        app.shutdown().await;
        return Err(
            "Delegated MCP agent access is disabled by the operator. Enable it in Admin -> AI Helper Tools (MCP) or set TWB_DELEGATED_AGENTS_ENABLED=true."
                .to_owned(),
        );
    }
    let mut backend = Backend {
        app: app.clone(),
        auth: format!("Bearer {key}"),
        caller: Caller::default(),
        http_mode: false,
        toolset_override: std::env::var("MCP_TOOLSET")
            .ok()
            .filter(|s| !s.trim().is_empty()),
        peer: None,
    };
    let token_for_scopes = key.clone();
    let scopes = app
        .read(move |r| backend::token_scopes(r, None, &token_for_scopes))
        .await
        .unwrap_or_default();
    match backend.whoami().await {
        Ok(me) => backend.caller = backend::caller_from_whoami(&me, scopes),
        Err(f) => {
            eprintln!(
                "Could not read the person of the API key ({}); user tools only.",
                f.show("GET", "/api/v1/users/me")
            );
            backend.caller = Caller {
                user_id: None,
                is_admin: false,
                scopes: Vec::new(),
            };
        }
    }
    app.start();
    let result = serve_stdin(&backend).await;
    app.shutdown().await;
    result
}
