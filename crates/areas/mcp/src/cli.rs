//! `twb mcp`: the MCP server over stdin and stdout, for a local AI assistant.
//!
//! Each line is one JSON-RPC message. Only MCP messages go to stdout; notes go to stderr. The key
//! comes from `--api-key`, `TWB_API_TOKEN` or `TIMETRACKER_API_TOKEN` (the old name).

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{Value, json};
use twb_core::{App, Area, Options};

use crate::backend::{self, Backend, Caller};
use crate::protocol;

/// One line in, one line out (or nothing for a notification).
pub async fn handle_line(backend: &Backend, line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(_) => {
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
    protocol::handle_one(backend, &value)
        .await
        .map(|reply| reply.to_string())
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
