//! The doors of the MCP area: `POST /mcp` (streamable HTTP with an API key), and the two doors of
//! the screen.

use rusqlite::OptionalExtension;
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::agent_access::{AgentAuditEntry, MAX_MCP_BODY_BYTES};
use twb_core::axum::body::{Body, Bytes};
use twb_core::axum::http::{HeaderMap, StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::{Ctx, Json, ListQuery, Page, Query, Result};

use crate::backend::{self, Backend};
use crate::catalog;
use crate::protocol;

#[derive(Debug, Clone, Serialize, TS)]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
    /// True for a tool only administrators get.
    pub admin: bool,
    /// True for a tool that changes data.
    pub write: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct McpInfo {
    pub endpoint: String,
    pub server_name: String,
    pub instructions: String,
    pub protocol_versions: Vec<String>,
}

fn tool_info(tool: &catalog::ToolDef) -> ToolInfo {
    ToolInfo {
        name: tool.name.to_owned(),
        description: tool.description.to_owned(),
        admin: tool.group == catalog::Group::Admin,
        write: tool.access == catalog::Access::Write,
        read_only: tool.read_only,
    }
}

/// `GET /api/v1/mcp/info`: what the screen shows.
pub async fn info(_c: Ctx) -> Result<Json<McpInfo>> {
    Ok(Json(McpInfo {
        endpoint: "/mcp".to_owned(),
        server_name: protocol::SERVER_NAME.to_owned(),
        instructions: protocol::INSTRUCTIONS.to_owned(),
        protocol_versions: protocol::PROTOCOL_VERSIONS
            .iter()
            .map(|v| (*v).to_owned())
            .collect(),
    }))
}

/// `GET /api/v1/mcp/tools`: the 61 tools, searched, sorted and paged for the screen.
pub async fn tools(_c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Page<ToolInfo>>> {
    let mut list: Vec<ToolInfo> = catalog::all().iter().map(tool_info).collect();
    if let Some(q) = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_lowercase)
    {
        list.retain(|tool| {
            tool.name.to_lowercase().contains(&q) || tool.description.to_lowercase().contains(&q)
        });
    }
    let sort = query.sort.as_deref().unwrap_or("name");
    let descending = sort.starts_with('-');
    let key = sort.trim_start_matches('-');
    if key == "description" {
        list.sort_by_key(|tool| tool.description.to_lowercase());
    } else if key == "admin" {
        list.sort_by_key(|tool| tool.admin);
    } else if key == "write" {
        list.sort_by_key(|tool| tool.write);
    } else {
        list.sort_by(|a, b| a.name.cmp(&b.name));
    }
    if descending {
        list.reverse();
    }
    let per_page = query.per_page.unwrap_or(25).clamp(1, 100);
    let page = query.page.unwrap_or(1).max(1);
    let total = list.len() as i64;
    let start = ((page - 1) as usize).saturating_mul(per_page as usize);
    let items: Vec<ToolInfo> = list
        .into_iter()
        .skip(start)
        .take(per_page as usize)
        .collect();
    Ok(Json(Page {
        items,
        total,
        page,
        per_page,
    }))
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// The token of `Authorization: Bearer ...`; `None` when the header is missing or another scheme.
fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = header_text(headers, "authorization")?;
    let idx = value.find(char::is_whitespace)?;
    let (scheme, rest) = value.split_at(idx);
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = rest.trim();
    (!token.is_empty()).then(|| token.to_owned())
}

fn host_of(url_text: &str) -> Option<String> {
    url::Url::parse(url_text.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
}

fn host_without_port(text: &str) -> String {
    let text = text.trim().to_ascii_lowercase();
    if let Some(rest) = text.strip_prefix('[')
        && let Some((inside, _)) = rest.split_once(']')
    {
        return inside.to_owned();
    }
    match text.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            host.to_owned()
        }
        _ => text,
    }
}

/// The `Origin` check the MCP transport asks for: our own address, the loopback addresses, the
/// configured web address, and the addresses the office allows for the API (`cors_allowed_origins`).
fn origin_allowed(origin: &str, host: &str, base: &str, cors: &str) -> bool {
    let Some(origin_host) = host_of(origin) else {
        return false;
    };
    if matches!(origin_host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    if !host.is_empty() && origin_host == host_without_port(host) {
        return true;
    }
    if let Some(base_host) = host_of(base)
        && origin_host == base_host
    {
        return true;
    }
    cors.split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .any(|item| {
            host_of(item).as_deref() == Some(origin_host.as_str())
                || item
                    .trim_end_matches('/')
                    .eq_ignore_ascii_case(origin.trim_end_matches('/'))
        })
}

async fn public_base(c: &Ctx, headers: &HeaderMap) -> String {
    let configured: String = c
        .read(|r| r.setting("app_base_url"))
        .await
        .unwrap_or_default();
    let configured = configured.trim().trim_end_matches('/');
    if !configured.is_empty() {
        return configured.to_owned();
    }
    let scheme = header_text(headers, "x-forwarded-proto")
        .and_then(|v| v.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("http");
    let host = header_text(headers, "host")
        .filter(|s| !s.is_empty())
        .unwrap_or("localhost");
    format!("{scheme}://{host}")
}

fn json_response(status: StatusCode, body: &Value) -> Response {
    let bytes = serde_json::to_vec(body).unwrap_or_default();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| status.into_response())
}

async fn unauthorized(c: &Ctx, headers: &HeaderMap, had_token: bool) -> Response {
    let (message, challenge) = if had_token {
        ("Invalid or expired token".to_owned(), "Bearer".to_owned())
    } else {
        let base = public_base(c, headers).await;
        (
            "Bearer token required".to_owned(),
            format!(
                "Bearer realm=\"TimeTracker MCP\", resource_metadata=\"{base}/.well-known/oauth-protected-resource\""
            ),
        )
    };
    let body = json!({"error": "unauthorized", "message": message});
    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    let mut response = Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::UNAUTHORIZED.into_response());
    if let Ok(value) = header::HeaderValue::from_str(&challenge) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

const MAX_AUDIT_METHOD_CHARS: usize = 128;

fn sanitize_audit_label(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_AUDIT_METHOD_CHARS)
        .collect()
}

pub(crate) fn path_or_tool_for(message: &Value) -> (String, bool) {
    if let Some(method) = message.get("method").and_then(Value::as_str) {
        if method == "ping" {
            return ("ping".to_owned(), true);
        }
        if method == "tools/call" {
            let name = message
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if catalog::all().iter().any(|t| t.name == name) {
                return (format!("tools/call:{name}"), false);
            }
            return ("tools/call:<unknown>".to_owned(), false);
        }
        let clean = sanitize_audit_label(method);
        return (
            if clean.is_empty() {
                "unknown".to_owned()
            } else {
                clean
            },
            false,
        );
    }
    ("unknown".to_owned(), false)
}

fn rate_limited_response(retry_after: u64) -> Response {
    let body = json!({
        "error": "rate_limited",
        "message": "Too many MCP requests. Please slow down.",
    });
    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    let mut response = Response::builder()
        .status(StatusCode::TOO_MANY_REQUESTS)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::TOO_MANY_REQUESTS.into_response());
    if let Ok(value) = header::HeaderValue::from_str(&retry_after.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// The MCP endpoint, streamable HTTP: one JSON-RPC message object per POST, with the API key as Bearer.
pub async fn mcp_post(c: Ctx, headers: HeaderMap, body: Bytes) -> Result<Response> {
    let store = c.app.agent_access();
    if !store.effective_policy().delegated_agents_enabled {
        store.record_rejected("disabled");
        return Ok(json_response(
            StatusCode::FORBIDDEN,
            &json!({
                "error": "delegated_agents_disabled",
                "message": "Delegated MCP agent access is disabled by the operator."
            }),
        ));
    }
    if body.len() > MAX_MCP_BODY_BYTES {
        store.record_rejected("payload_too_large");
        return Ok(json_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            &json!({"error": "payload_too_large", "message": "MCP request body exceeds 64 KiB."}),
        ));
    }
    let Some(token) = bearer(&headers) else {
        store.record_rejected("unauthorized");
        return Ok(unauthorized(&c, &headers, false).await);
    };
    let user = match c.user() {
        Ok(user) => user,
        Err(_) => {
            store.record_rejected("unauthorized");
            return Ok(unauthorized(&c, &headers, true).await);
        }
    };
    let key_id = c.key_id;
    let rate_key = key_id
        .map(|id| format!("key:{id}"))
        .unwrap_or_else(|| format!("user:{}", user.id));
    if let Err(retry_after) = store.check_rate_limit(&rate_key) {
        store.record_rejected("rate_limited");
        return Ok(rate_limited_response(retry_after));
    }
    if let Some(origin) = header_text(&headers, "origin") {
        let base: String = c
            .read(|r| r.setting("app_base_url"))
            .await
            .unwrap_or_default();
        let cors: String = c
            .read(|r| {
                Ok(r.setting::<String>("cors_allowed_origins")
                    .unwrap_or_default())
            })
            .await
            .unwrap_or_default();
        let host = header_text(&headers, "host").unwrap_or("");
        if !origin_allowed(origin, host, &base, &cors) {
            store.record_rejected("forbidden");
            return Ok(json_response(
                StatusCode::FORBIDDEN,
                &json!({"error": "forbidden", "message": "This origin is not allowed."}),
            ));
        }
    }
    if let Some(version) = header_text(&headers, "mcp-protocol-version") {
        let version = version.trim();
        if !protocol::PROTOCOL_VERSIONS.contains(&version) {
            store.record_rejected("bad_request");
            return Ok(json_response(
                StatusCode::BAD_REQUEST,
                &json!({
                    "error": "unsupported_protocol_version",
                    "message": format!("Unsupported protocol version: {version}"),
                }),
            ));
        }
    }
    let message: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(_) => {
            store.record_rejected("bad_request");
            return Ok(json_response(
                StatusCode::BAD_REQUEST,
                &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}),
            ));
        }
    };
    if !message.is_object() {
        store.record_rejected("bad_request");
        let msg = if message.is_array() {
            "Batch requests are not supported; send one JSON-RPC object per POST."
        } else {
            "Invalid Request"
        };
        return Ok(json_response(
            StatusCode::BAD_REQUEST,
            &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": msg}}),
        ));
    }
    let token_for_scopes = token.clone();
    let scopes = c
        .read(move |r| backend::token_scopes(r, key_id, &token_for_scopes))
        .await
        .unwrap_or_default();
    let token_name: String = if let Some(id) = key_id {
        c.read(move |r| {
            Ok(
                r.query_row("SELECT name FROM api_tokens WHERE id = ?1", [id], |row| {
                    row.get::<_, String>(0)
                })
                .optional()?
                .unwrap_or_else(|| "api_key".to_owned()),
            )
        })
        .await
        .unwrap_or_else(|_| "api_key".to_owned())
    } else {
        "oauth_token".to_owned()
    };
    let backend = Backend {
        app: c.app.clone(),
        auth: format!("Bearer {token}"),
        caller: backend::caller_from_user(&user, scopes),
        http_mode: true,
        toolset_override: std::env::var("MCP_TOOLSET")
            .ok()
            .filter(|s| !s.trim().is_empty()),
        peer: c.ip,
    };
    let reply = protocol::handle_http(&backend, &message).await;
    let status_code = if reply.is_some() { 200 } else { 202 };
    let (path_or_tool, is_ping) = path_or_tool_for(&message);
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
        store
            .record_audit(AgentAuditEntry {
                timestamp: c.app.now().to_string(),
                token_id: key_id
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "oauth".to_owned()),
                token_name,
                method: "POST".to_owned(),
                path_or_tool,
                outcome: outcome.to_owned(),
                status_code,
            })
            .await;
    }
    match reply {
        None => Ok(StatusCode::ACCEPTED.into_response()),
        Some(reply) => Ok(json_response(StatusCode::OK, &reply)),
    }
}
