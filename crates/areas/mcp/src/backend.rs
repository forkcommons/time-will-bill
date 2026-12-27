//! Calls to the program's own `/api/v1` doors.
//!
//! Every tool goes through the real API doors with the caller's API key: same permissions, same
//! token scopes, same hidden prices, same idempotency and the same activity log as a call of the
//! screens or of a REST client. The request never leaves the program.

use rusqlite::OptionalExtension;
use serde_json::Value;
use tower::ServiceExt;
use twb_core::axum::body::{Body, to_bytes};
use twb_core::axum::http::{HeaderMap, Method, Request};
use twb_core::{App, Reader, Result, User};

#[derive(Debug, Clone, Default)]
pub struct Caller {
    pub user_id: Option<i64>,
    pub is_admin: bool,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ApiFailure {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl ApiFailure {
    /// The text the old MCP client put into the error, for example
    /// `API PATCH /api/v1/time-entries/1 failed (403): ...`.
    pub fn show(&self, method: &str, path: &str) -> String {
        format!(
            "API {method} {path} failed ({}): {}",
            self.status, self.message
        )
    }
}

#[derive(Debug, Clone)]
pub struct ApiReply {
    pub status: u16,
    pub json: Value,
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub filename: Option<String>,
}

#[derive(Clone)]
pub struct Backend {
    pub app: App,
    /// The whole `Authorization` header value: `Bearer tt_...`.
    pub auth: String,
    pub caller: Caller,
    /// True for the `/mcp` door of the running program, false for `twb mcp` over stdin/stdout.
    pub http_mode: bool,
    pub toolset_override: Option<String>,
    /// The address of the caller of `/mcp`, so that inner calls see the same address as the
    /// outer call (API keys with an address list).
    pub peer: Option<std::net::IpAddr>,
}

fn failure(status: u16, body: &[u8], json: Option<&Value>) -> ApiFailure {
    let message = json
        .and_then(|v| v.get("message"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            json.and_then(|v| v.get("error"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| String::from_utf8_lossy(body).into_owned());
    let code = json
        .and_then(|v| v.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    ApiFailure {
        status,
        code,
        message,
    }
}

fn filename_of(disposition: &str) -> Option<String> {
    let lower = disposition.to_ascii_lowercase();
    let idx = lower.find("filename")? + "filename".len();
    let rest = &disposition[idx..];
    let rest = rest.strip_prefix('*').unwrap_or(rest);
    let rest = rest.strip_prefix('=')?.trim();
    let value = if let Some(stripped) = rest.strip_prefix('"') {
        stripped.split('"').next().unwrap_or("")
    } else {
        rest.split(';').next().unwrap_or("").trim()
    };
    let value = value
        .strip_prefix("UTF-8''")
        .or_else(|| value.strip_prefix("utf-8''"))
        .unwrap_or(value);
    (!value.is_empty()).then(|| value.to_owned())
}

fn query_string(params: &[(&str, String)]) -> String {
    let mut pairs = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in params {
        pairs.append_pair(name, value);
    }
    pairs.finish()
}

impl Backend {
    #[allow(clippy::too_many_arguments)]
    async fn send(
        &self,
        method: Method,
        path: &str,
        params: &[(&str, String)],
        body: Option<&Value>,
        idem: Option<&str>,
        tool: &str,
        accept: &'static str,
    ) -> std::result::Result<(u16, HeaderMap, Vec<u8>), ApiFailure> {
        let uri = match query_string(params) {
            q if q.is_empty() => path.to_owned(),
            q => format!("{path}?{q}"),
        };
        let mut builder = Request::builder()
            .method(method)
            .uri(&uri)
            .header("host", "localhost")
            .header("authorization", &self.auth)
            .header("x-mcp-tool", tool)
            .header("accept", accept);
        if let Some(ip) = self.peer {
            builder = builder.extension(twb_core::axum::extract::ConnectInfo(
                std::net::SocketAddr::new(ip, 0),
            ));
        }
        if let Some(key) = idem {
            builder = builder.header("idempotency-key", key);
        }
        let body_bytes = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                serde_json::to_vec(value).map_err(|e| ApiFailure {
                    status: 0,
                    code: "transport".into(),
                    message: e.to_string(),
                })?
            }
            None => Vec::new(),
        };
        let request = builder
            .body(Body::from(body_bytes))
            .map_err(|e| ApiFailure {
                status: 0,
                code: "transport".into(),
                message: e.to_string(),
            })?;
        let response = self
            .app
            .router()
            .oneshot(request)
            .await
            .map_err(|_| ApiFailure {
                status: 0,
                code: "transport".into(),
                message: "the router did not reply".into(),
            })?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .map_err(|e| ApiFailure {
                status,
                code: "transport".into(),
                message: e.to_string(),
            })?
            .to_vec();
        Ok((status, headers, bytes))
    }

    async fn json_call(
        &self,
        method: Method,
        path: &str,
        params: &[(&str, String)],
        body: Option<&Value>,
        idem: Option<&str>,
        tool: &str,
    ) -> std::result::Result<Value, ApiFailure> {
        let (status, headers, bytes) = self
            .send(method, path, params, body, idem, tool, "application/json")
            .await?;
        let parsed: Option<Value> = serde_json::from_slice(&bytes).ok();
        if status >= 400 {
            return Err(failure(status, &bytes, parsed.as_ref()));
        }
        let _ = headers;
        Ok(parsed.unwrap_or(Value::Null))
    }

    pub async fn get(
        &self,
        path: &str,
        params: &[(&str, String)],
        tool: &str,
    ) -> std::result::Result<Value, ApiFailure> {
        self.json_call(Method::GET, path, params, None, None, tool)
            .await
    }

    pub async fn post(
        &self,
        path: &str,
        body: &Value,
        idem: Option<&str>,
        tool: &str,
    ) -> std::result::Result<Value, ApiFailure> {
        self.json_call(Method::POST, path, &[], Some(body), idem, tool)
            .await
    }

    pub async fn post_empty(
        &self,
        path: &str,
        tool: &str,
    ) -> std::result::Result<Value, ApiFailure> {
        self.json_call(
            Method::POST,
            path,
            &[],
            Some(&serde_json::json!({})),
            None,
            tool,
        )
        .await
    }

    pub async fn patch(
        &self,
        path: &str,
        body: &Value,
        tool: &str,
    ) -> std::result::Result<Value, ApiFailure> {
        self.json_call(Method::PATCH, path, &[], Some(body), None, tool)
            .await
    }

    pub async fn put(
        &self,
        path: &str,
        body: &Value,
        tool: &str,
    ) -> std::result::Result<Value, ApiFailure> {
        self.json_call(Method::PUT, path, &[], Some(body), None, tool)
            .await
    }

    pub async fn delete(
        &self,
        path: &str,
        body: Option<&Value>,
        tool: &str,
    ) -> std::result::Result<Value, ApiFailure> {
        self.json_call(Method::DELETE, path, &[], body, None, tool)
            .await
    }

    /// A PDF or other binary reply: bytes, type and file name.
    pub async fn get_bytes(
        &self,
        path: &str,
        params: &[(&str, String)],
        tool: &str,
    ) -> std::result::Result<ApiReply, ApiFailure> {
        let (status, headers, bytes) = self
            .send(
                Method::GET,
                path,
                params,
                None,
                None,
                tool,
                "application/pdf,*/*",
            )
            .await?;
        if status >= 400 {
            let parsed: Option<Value> = serde_json::from_slice(&bytes).ok();
            return Err(failure(status, &bytes, parsed.as_ref()));
        }
        let content_type = headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .split(';')
            .next()
            .unwrap_or("application/octet-stream")
            .trim()
            .to_owned();
        let filename = headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .and_then(filename_of);
        Ok(ApiReply {
            status,
            json: Value::Null,
            bytes,
            content_type,
            filename,
        })
    }

    /// `GET /api/v1/users/me` with this key: used by `twb mcp` to find who the key belongs to.
    pub async fn whoami(&self) -> std::result::Result<Value, ApiFailure> {
        self.get("/api/v1/users/me", &[], "whoami").await
    }
}

/// The scopes of the API key of this call. A key made by the program is found by its row;
/// an OAuth access token has no row id and is found by its hash.
pub fn token_scopes(r: &Reader, key_id: Option<i64>, token: &str) -> Result<Vec<String>> {
    let raw: Option<String> = if let Some(id) = key_id {
        r.query_row("SELECT scopes FROM api_tokens WHERE id = ?1", [id], |x| {
            x.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten()
    } else {
        let hash = twb_core::auth::token_hash(r, token);
        let api: Option<String> = r
            .query_row(
                "SELECT scopes FROM api_tokens WHERE token_hash = ?1",
                [&hash],
                |x| x.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        match api {
            Some(scopes) => Some(scopes),
            None => r
                .query_row(
                    "SELECT scopes FROM oauth_access_tokens WHERE token_hash = ?1",
                    [&hash],
                    |x| x.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten(),
        }
    };
    Ok(raw
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The caller of a request of the running program. Roles decide `is_admin` as in the old program.
pub fn caller_from_user(user: &User, scopes: Vec<String>) -> Caller {
    let role_admin = user.role == "admin"
        || user.role == "super_admin"
        || user
            .roles
            .iter()
            .any(|r| r.eq_ignore_ascii_case("admin") || r.eq_ignore_ascii_case("super_admin"));
    Caller {
        user_id: Some(user.id),
        is_admin: user.is_admin || role_admin,
        scopes,
    }
}

/// The caller of `twb mcp`, from the reply of `/api/v1/users/me`.
pub fn caller_from_whoami(me: &Value, scopes: Vec<String>) -> Caller {
    let mut is_admin = me.get("is_admin").and_then(Value::as_bool).unwrap_or(false);
    let user = me.get("user");
    if let Some(role) = user.and_then(|u| u.get("role")).and_then(Value::as_str) {
        let role = role.to_ascii_lowercase();
        if role == "admin" || role == "super_admin" {
            is_admin = true;
        }
    }
    if let Some(names) = me.get("role_names").and_then(Value::as_array) {
        for name in names {
            if let Some(name) = name.as_str() {
                let name = name.to_ascii_lowercase();
                if name == "admin" || name == "super_admin" {
                    is_admin = true;
                }
            }
        }
    }
    let user_id = user.and_then(|u| u.get("id")).and_then(Value::as_i64);
    Caller {
        user_id,
        is_admin,
        scopes,
    }
}
