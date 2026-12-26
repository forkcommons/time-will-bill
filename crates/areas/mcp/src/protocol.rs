//! JSON-RPC 2.0 and the MCP methods: initialize, ping, tools/list, tools/call, the empty
//! resources and prompts lists, and the toolset rules of the old MCP server.

use serde_json::{Value, json};

use crate::backend::Backend;
use crate::catalog::{self, Access, Group, ToolDef};

pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
pub const LATEST_PROTOCOL: &str = "2025-06-18";
pub const SERVER_NAME: &str = "TimeTracker";
pub const INSTRUCTIONS: &str = "TimeTracker MCP server. Time-tracking tools never take user_id for regular users. \
Destructive and log_time writes require confirm=true. \
No tools send email, Peppol, SDI, or charge payments.";

/// Scopes of the user preset (`MCP_USER_SCOPES` of the old program). A token with only these is
/// never an admin token, even when its owner is an administrator.
const USER_PRESET_SCOPES: [&str; 7] = [
    "read:users",
    "read:projects",
    "read:tasks",
    "read:time_entries",
    "write:time_entries",
    "read:time_approvals",
    "write:time_approvals",
];

/// True if the token carries any scope beyond the user preset; a token with no scope list keeps
/// the rule by role (the API still enforces the scopes).
pub fn has_admin_scopes(scopes: &[String]) -> bool {
    if scopes.is_empty() {
        return true;
    }
    scopes
        .iter()
        .any(|scope| !USER_PRESET_SCOPES.contains(&scope.as_str()))
}

/// True if a write tool may be offered. A token with no scope list keeps the rule by role.
pub fn has_write_scope(scopes: &[String]) -> bool {
    if scopes.is_empty() {
        return true;
    }
    scopes.iter().any(|scope| {
        scope == "admin:all"
            || scope == "*"
            || scope == "write:*"
            || scope.starts_with("write:")
    })
}

/// `(admin toolset, allow writes)` as `_resolve_toolset` of the old `mcp_server/server.py`.
pub fn resolve_toolset(
    is_admin: bool,
    scopes: &[String],
    http_mode: bool,
    override_toolset: Option<&str>,
) -> (bool, bool) {
    let allow_writes = has_write_scope(scopes);
    let admin = is_admin && has_admin_scopes(scopes);
    let chosen = override_toolset
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    match chosen.as_deref() {
        Some("user") => (false, allow_writes),
        Some("admin_readonly" | "admin-readonly" | "readonly") => (admin, false),
        Some("admin") => {
            if http_mode && !admin {
                (false, allow_writes)
            } else {
                (true, allow_writes)
            }
        }
        _ => (admin, allow_writes),
    }
}

/// True if this person gets this tool in `tools/list` and may call it.
pub fn tool_allowed(tool: &ToolDef, admin: bool, allow_writes: bool) -> bool {
    let group_ok = tool.group == Group::User || admin;
    let write_ok = tool.access == Access::Read || allow_writes;
    group_ok && write_ok
}

/// The tools of this caller, with the filters of the old MCP server.
pub fn allowed_tools(backend: &Backend) -> Vec<ToolDef> {
    let (admin, allow_writes) = resolve_toolset(
        backend.caller.is_admin,
        &backend.caller.scopes,
        backend.http_mode,
        backend.toolset_override.as_deref(),
    );
    catalog::all()
        .into_iter()
        .filter(|tool| tool_allowed(tool, admin, allow_writes))
        .collect()
}

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message.into()},
    })
}

fn result(id: Value, value: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": value})
}

async fn handle_request(backend: &Backend, id: Value, method: &str, params: &Value) -> Value {
    match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let version = if PROTOCOL_VERSIONS.contains(&asked) {
                asked
            } else {
                LATEST_PROTOCOL
            };
            result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => {
            let tools: Vec<Value> = allowed_tools(backend)
                .iter()
                .map(catalog::to_mcp)
                .collect();
            result(id, json!({"tools": tools}))
        }
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return error(id, -32602, "Invalid params: name is required");
            };
            let admin = resolve_toolset(
                backend.caller.is_admin,
                &backend.caller.scopes,
                backend.http_mode,
                backend.toolset_override.as_deref(),
            );
            let allowed = catalog::find(name)
                .map(|tool| tool_allowed(&tool, admin.0, admin.1))
                .unwrap_or(false);
            if !allowed {
                return error(id, -32602, format!("Unknown tool: {name}"));
            }
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match crate::tools::call(backend, name, &arguments).await {
                Ok(text) => result(
                    id,
                    json!({
                        "content": [{"type": "text", "text": text}],
                        "isError": false,
                    }),
                ),
                Err(text) => result(
                    id,
                    json!({
                        "content": [{"type": "text", "text": text}],
                        "isError": true,
                    }),
                ),
            }
        }
        "resources/list" => result(id, json!({"resources": []})),
        "resources/templates/list" => result(id, json!({"resourceTemplates": []})),
        "prompts/list" => result(id, json!({"prompts": []})),
        "logging/setLevel" => result(id, json!({})),
        other => error(id, -32601, format!("Method not found: {other}")),
    }
}

/// One JSON-RPC message. `Some(reply)` for a request, `None` for a notification or a reply of
/// the client.
pub async fn handle_one(backend: &Backend, message: &Value) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(error(Value::Null, -32600, "Invalid Request"));
    };
    match object.get("method").and_then(Value::as_str) {
        Some(method) => {
            let params = object
                .get("params")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match object.get("id").cloned() {
                Some(id) => Some(handle_request(backend, id, method, &params).await),
                // A notification: notifications/initialized, notifications/cancelled, ...
                None => None,
            }
        }
        None => {
            if object.contains_key("result") || object.contains_key("error") {
                None
            } else {
                Some(error(
                    object.get("id").cloned().unwrap_or(Value::Null),
                    -32600,
                    "Invalid Request",
                ))
            }
        }
    }
}

/// A body of the HTTP door: one message or a batch of them. `None`: accept with 202 and no body.
pub async fn handle_http(backend: &Backend, value: &Value) -> Option<Value> {
    match value {
        Value::Array(list) => {
            if list.is_empty() {
                return Some(error(Value::Null, -32600, "Invalid Request"));
            }
            let mut replies = Vec::new();
            for message in list {
                if let Some(reply) = handle_one(backend, message).await {
                    replies.push(reply);
                }
            }
            if replies.is_empty() {
                None
            } else {
                Some(Value::Array(replies))
            }
        }
        Value::Object(_) => handle_one(backend, value).await,
        _ => Some(error(Value::Null, -32600, "Invalid Request")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scopes(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn an_admin_with_the_user_preset_gets_the_user_toolset_only() {
        let preset = scopes(&USER_PRESET_SCOPES);
        assert_eq!(resolve_toolset(true, &preset, true, None), (false, true));
        assert_eq!(resolve_toolset(true, &preset, false, None), (false, true));
    }

    #[test]
    fn an_admin_with_admin_scopes_gets_admin_tools_and_writes() {
        assert_eq!(
            resolve_toolset(true, &scopes(&["admin:all"]), true, None),
            (true, true)
        );
        let readonly = scopes(&[
            "read:users",
            "read:projects",
            "read:tasks",
            "read:time_entries",
            "read:clients",
            "read:invoices",
            "read:quotes",
            "read:expenses",
            "read:reports",
            "read:time_approvals",
        ]);
        // read:clients is outside the user preset, so the admin toolset shows; no write scope.
        assert_eq!(resolve_toolset(true, &readonly, true, None), (true, false));
    }

    #[test]
    fn a_non_admin_never_gets_admin_tools_and_the_http_override_never_widens() {
        let write = scopes(&["read:users", "write:time_entries"]);
        assert_eq!(resolve_toolset(false, &write, true, None), (false, true));
        assert_eq!(
            resolve_toolset(false, &write, true, Some("admin")),
            (false, true)
        );
        // stdio keeps the old rule: the local user of the command may ask for admin tools.
        assert_eq!(
            resolve_toolset(false, &write, false, Some("admin")),
            (true, true)
        );
        assert_eq!(
            resolve_toolset(true, &scopes(&["admin:all"]), true, Some("readonly")),
            (true, false)
        );
    }

    #[test]
    fn a_token_without_write_scopes_gets_no_write_tools() {
        let read = scopes(&["read:users", "read:projects", "read:tasks", "read:time_entries"]);
        assert_eq!(resolve_toolset(false, &read, true, None), (false, false));
        let tools: Vec<ToolDef> = catalog::all();
        let shown: Vec<&str> = tools
            .iter()
            .filter(|t| tool_allowed(t, false, false))
            .map(|t| t.name)
            .collect();
        assert_eq!(shown.len(), 6);
        assert!(shown.contains(&"whoami"));
        assert!(!shown.contains(&"log_time"));
        assert!(!shown.contains(&"list_clients"));
    }

    #[test]
    fn the_catalog_has_the_61_tools_of_the_old_mcp_server() {
        let tools = catalog::all();
        assert_eq!(tools.len(), 61);
        let user = tools.iter().filter(|t| t.group == Group::User).count();
        assert_eq!(user, 13);
        assert_eq!(
            tools
                .iter()
                .filter(|t| t.group == Group::User && t.access == Access::Write)
                .count(),
            7
        );
        let mut names: Vec<&str> = tools.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 61);
    }
}
