//! OAuth 2.0 authorization server (`app/routes/oauth_server.py`): code + PKCE, refresh, revoke,
//! metadata, limited dynamic client registration, and the admin API for applications.

use std::collections::{BTreeSet, HashMap};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use twb_core::axum::body::{Body, Bytes};
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::{Ctx, Error, Json, Path, Result, User};
use url::Url;

use crate::oidc::request_base;
use crate::store::{self, OAuthApp, OAuthAppRow};

const MCP_USER_SCOPES: &str = "read:users,read:projects,read:tasks,read:time_entries,write:time_entries,read:time_approvals,write:time_approvals";
const MCP_ADMIN_SCOPES: &str = "read:users,read:projects,write:projects,read:tasks,write:tasks,read:time_entries,write:time_entries,read:clients,write:clients,read:invoices,write:invoices,read:quotes,write:quotes,read:expenses,write:expenses,read:reports,read:time_approvals,write:time_approvals";
const MCP_ADMIN_READONLY_SCOPES: &str = "read:users,read:projects,read:tasks,read:time_entries,read:clients,read:invoices,read:quotes,read:expenses,read:reports,read:time_approvals";

const DCR_TOKEN_ENDPOINT_AUTH_METHODS: [&str; 3] =
    ["none", "client_secret_post", "client_secret_basic"];

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// `_pkce_s256_challenge`: SHA-256 of the verifier, base64url without padding.
pub fn pkce_s256_challenge(verifier: &str) -> String {
    crate::oidc::pkce_s256_challenge(verifier)
}

/// `_verify_pkce`: only S256, constant-time compare.
pub fn verify_pkce(verifier: &str, challenge: &str, method: Option<&str>) -> bool {
    let method = method.unwrap_or("S256").trim().to_ascii_uppercase();
    if method != "S256" {
        return false;
    }
    if verifier.is_empty() || challenge.is_empty() {
        return false;
    }
    constant_time_eq(&pkce_s256_challenge(verifier), challenge)
}

/// `_intersect_scopes`: requested scopes that the application may use, comma separated.
pub fn intersect_scopes(requested: &str, allowed: &[String]) -> String {
    let req: Vec<&str> = requested
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .collect();
    if req.is_empty() && !allowed.is_empty() {
        return allowed.join(",");
    }
    if allowed.is_empty() {
        return req.join(",");
    }
    let granted: Vec<&str> = req
        .into_iter()
        .filter(|scope| allowed.iter().any(|a| a == scope))
        .collect();
    granted.join(",")
}

/// `_cap_scopes_for_user`: non-admins never receive admin-tier scopes.
pub fn cap_scopes_for_user(user: &User, scopes: &str) -> String {
    let parts: Vec<&str> = scopes
        .split([',', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    if user.is_admin {
        return parts.join(",");
    }
    let portal = user.portal_only || (user.client_portal_enabled && user.client_id.is_some());
    let capped: Vec<&str> = parts
        .into_iter()
        .filter(|scope| {
            !matches!(*scope, "admin:all" | "admin:*" | "*") && !scope.starts_with("admin:")
        })
        .filter(|scope| !portal || (scope.starts_with("read:") && !scope.starts_with("write:")))
        .collect();
    capped.join(",")
}

/// `_redirect_uri_allowed_for_dcr`: loopback http, exact https hosts, exact custom schemes.
pub fn redirect_uri_allowed_for_dcr(uri: &str) -> bool {
    let candidate = uri.trim();
    if candidate.is_empty() {
        return false;
    }
    let Ok(parts) = Url::parse(candidate) else {
        return false;
    };
    if parts.fragment().is_some() || !parts.username().is_empty() || parts.password().is_some() {
        return false;
    }
    let scheme = parts.scheme().to_ascii_lowercase();
    let host = parts.host_str().unwrap_or("").to_ascii_lowercase();
    if scheme == "http" && matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    if scheme == "https"
        && matches!(
            host.as_str(),
            "claude.ai"
                | "www.claude.ai"
                | "claude.com"
                | "www.claude.com"
                | "cursor.com"
                | "www.cursor.com"
        )
    {
        return true;
    }
    matches!(scheme.as_str(), "cursor" | "vscode" | "vscode-insiders")
}

struct BodyFields {
    map: HashMap<String, Value>,
}

impl BodyFields {
    fn parse(headers: &HeaderMap, bytes: &Bytes) -> Self {
        let content_type = headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let text = String::from_utf8_lossy(bytes);
        let trimmed = text.trim_start();
        let is_json = content_type.contains("json") || trimmed.starts_with('{');
        let mut map = HashMap::new();
        if is_json {
            if let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(bytes) {
                map.extend(object);
            }
        } else {
            for (key, value) in url::form_urlencoded::parse(bytes) {
                map.insert(key.into_owned(), Value::String(value.into_owned()));
            }
        }
        Self { map }
    }

    fn get(&self, key: &str) -> Option<String> {
        match self.map.get(key)? {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            Value::Bool(flag) => Some(flag.to_string()),
            _ => None,
        }
    }
}

fn wants_json(headers: &HeaderMap) -> bool {
    let accept = headers
        .get("accept")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let content_type = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    accept.contains("application/json") || content_type.contains("json")
}

fn wants_html(headers: &HeaderMap) -> bool {
    let accept = headers
        .get("accept")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    accept.contains("text/html") && !accept.contains("application/json")
}

fn json_response(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

fn oauth_error(status: StatusCode, error: &str, description: Option<&str>) -> Response {
    let mut body = json!({"error": error});
    if let Some(description) = description {
        body["error_description"] = json!(description);
    }
    json_response(status, body)
}

fn redirect_found(location: &str) -> Result<Response> {
    Response::builder()
        .status(StatusCode::FOUND)
        .header("location", location)
        .body(Body::empty())
        .map_err(Error::internal)
}

fn redirect_after_consent(location: &str, as_json: bool) -> Result<Response> {
    if as_json {
        Ok(json_response(
            StatusCode::OK,
            json!({"redirect_to": location}),
        ))
    } else {
        redirect_found(location)
    }
}

fn append_query(base: &str, pairs: &[(&str, String)]) -> String {
    let separator = if base.contains('?') { '&' } else { '?' };
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter().map(|(key, value)| (*key, value.as_str())))
        .finish();
    if query.is_empty() {
        base.to_owned()
    } else {
        format!("{base}{separator}{query}")
    }
}

fn mcp_scope_set() -> BTreeSet<String> {
    [MCP_USER_SCOPES, MCP_ADMIN_SCOPES, MCP_ADMIN_READONLY_SCOPES]
        .into_iter()
        .flat_map(|chunk| chunk.split(','))
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
        .map(str::to_owned)
        .collect()
}

// ---------------------------------------------------------------- client authentication

enum ClientAuth {
    Valid(Box<OAuthAppRow>),
    Invalid,
}

fn client_credentials(
    headers: &HeaderMap,
    fields: &BodyFields,
) -> (Option<String>, Option<String>) {
    let mut client_id: Option<String> = None;
    let mut client_secret: Option<String> = None;
    if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok())
        && auth.to_ascii_lowercase().starts_with("basic ")
        && let Ok(decoded) = STANDARD.decode(auth[6..].trim())
        && let Ok(text) = String::from_utf8(decoded)
    {
        let (id, secret) = text.split_once(':').unwrap_or((&text, ""));
        client_id = Some(id.to_owned());
        client_secret = Some(secret.to_owned());
    }
    if client_id.is_none() {
        client_id = fields.get("client_id");
    }
    if client_secret.is_none() {
        client_secret = fields.get("client_secret");
    }
    (client_id, client_secret)
}

fn check_client(
    r: &twb_core::Reader,
    client_id: Option<&str>,
    client_secret: Option<&str>,
) -> Result<ClientAuth> {
    let Some(client_id) = client_id else {
        return Ok(ClientAuth::Invalid);
    };
    let Some(app) = store::find_app_by_client_id(r, client_id)? else {
        return Ok(ClientAuth::Invalid);
    };
    if !app.app.is_active {
        return Ok(ClientAuth::Invalid);
    }
    if app.app.is_confidential {
        let Some(secret) = client_secret else {
            return Ok(ClientAuth::Invalid);
        };
        let Some(hash) = app.client_secret_hash.as_deref() else {
            return Ok(ClientAuth::Invalid);
        };
        if !constant_time_eq(hash, &store::hash_client_secret(secret)) {
            return Ok(ClientAuth::Invalid);
        }
    }
    Ok(ClientAuth::Valid(Box::new(app)))
}

// ---------------------------------------------------------------- /oauth/authorize

pub async fn authorize_get(
    c: Ctx,
    headers: HeaderMap,
    uri: twb_core::axum::http::Uri,
    twb_core::Query(query): twb_core::Query<HashMap<String, String>>,
) -> Result<Response> {
    let Some(user) = c.user().ok() else {
        if wants_html(&headers) {
            // After sign-in the person comes back to this consent address.
            let target = uri
                .path_and_query()
                .map(|p| p.as_str().to_owned())
                .filter(|p| p.starts_with("/oauth/authorize"))
                .unwrap_or_else(|| "/oauth/authorize".to_owned());
            let location = append_query("/sign-in", &[("next", target)]);
            return redirect_found(&location);
        }
        return Err(Error::unauthorized());
    };
    let client_id = query.get("client_id").cloned().unwrap_or_default();
    let redirect_uri = query.get("redirect_uri").cloned().unwrap_or_default();
    let response_type = query.get("response_type").cloned().unwrap_or_default();
    let scope = query.get("scope").cloned().unwrap_or_default();
    let state = query.get("state").cloned().unwrap_or_default();
    let code_challenge = query.get("code_challenge").cloned().unwrap_or_default();
    let code_challenge_method = query
        .get("code_challenge_method")
        .cloned()
        .unwrap_or_else(|| "S256".into());
    let app = c
        .read({
            let client_id = client_id.clone();
            move |r| store::find_app_by_client_id(r, &client_id)
        })
        .await?
        .filter(|row| row.app.is_active)
        .ok_or_else(|| Error::invalid("Unknown or inactive client."))?;
    if response_type != "code" {
        return Err(Error::invalid("Unsupported response_type."));
    }
    if !app.app.redirect_uris.iter().any(|uri| uri == &redirect_uri) {
        return Err(Error::invalid("redirect_uri mismatch."));
    }
    if code_challenge.is_empty() {
        return Err(Error::invalid("PKCE code_challenge is required."));
    }
    if !code_challenge_method.eq_ignore_ascii_case("S256") {
        return Err(Error::invalid("Only S256 PKCE is supported."));
    }
    if wants_html(&headers) {
        let location = append_query(
            "/oauth/consent",
            &[
                ("client_id", client_id),
                ("redirect_uri", redirect_uri),
                ("response_type", response_type),
                ("scope", scope),
                ("state", state),
                ("code_challenge", code_challenge),
                ("code_challenge_method", code_challenge_method),
            ],
        );
        return redirect_found(&location);
    }
    let granted = cap_scopes_for_user(&user, &intersect_scopes(&scope, &app.app.allowed_scopes));
    let scope_list: Vec<&str> = granted
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    Ok(json_response(
        StatusCode::OK,
        json!({
            "application": {
                "id": app.app.id,
                "name": app.app.name,
                "description": app.app.description,
                "client_id": app.app.client_id,
            },
            "client_id": client_id,
            "redirect_uri": redirect_uri,
            "scope": granted,
            "scope_list": scope_list,
            "state": state,
            "code_challenge": code_challenge,
            "code_challenge_method": code_challenge_method,
            "error": Value::Null,
        }),
    ))
}

pub async fn authorize_post(c: Ctx, headers: HeaderMap, bytes: Bytes) -> Result<Response> {
    let user = c.user()?;
    let fields = BodyFields::parse(&headers, &bytes);
    let decision = fields
        .get("decision")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let client_id = fields.get("client_id").unwrap_or_default();
    let redirect_uri = fields.get("redirect_uri").unwrap_or_default();
    let scope = fields.get("scope").unwrap_or_default();
    let state = fields.get("state").unwrap_or_default();
    let code_challenge = fields.get("code_challenge").unwrap_or_default();
    let code_challenge_method = fields
        .get("code_challenge_method")
        .filter(|method| !method.trim().is_empty())
        .unwrap_or_else(|| "S256".into());
    let app = c
        .read({
            let client_id = client_id.clone();
            move |r| store::find_app_by_client_id(r, &client_id)
        })
        .await?
        .filter(|row| row.app.is_active);
    let matched_redirect = app.as_ref().and_then(|row| {
        row.app
            .redirect_uris
            .iter()
            .find(|uri| **uri == redirect_uri)
            .cloned()
    });
    let (Some(app), Some(matched_redirect)) = (app, matched_redirect) else {
        return Err(Error::invalid("Invalid authorization request."));
    };
    let as_json = wants_json(&headers);
    if decision != "approve" {
        let mut params = vec![("error", "access_denied".to_owned())];
        if !state.is_empty() {
            params.push(("state", state));
        }
        let location = append_query(&matched_redirect, &params);
        return redirect_after_consent(&location, as_json);
    }
    let scope_for_intersect = scope.replace(',', " ");
    let mut granted = intersect_scopes(&scope_for_intersect, &app.app.allowed_scopes);
    if granted.is_empty() && !scope.is_empty() {
        granted = scope
            .replace(' ', ",")
            .split(',')
            .map(str::trim)
            .filter(|part| app.app.allowed_scopes.iter().any(|allowed| allowed == part))
            .collect::<Vec<_>>()
            .join(",");
    }
    let granted = cap_scopes_for_user(&user, &granted);
    if granted.is_empty() {
        return Err(Error::invalid("No permitted scopes for this account."));
    }
    let app_id = app.app.id;
    let app_name = app.app.name.clone();
    let user_id = user.id;
    let code = c
        .write({
            let matched_redirect = matched_redirect.clone();
            let granted = granted.clone();
            move |tx| {
                let code = store::create_code(
                    tx,
                    app_id,
                    user_id,
                    &matched_redirect,
                    &granted,
                    &code_challenge,
                    &code_challenge_method,
                )?;
                tx.log(twb_core::Change::new(
                    "oauth_consent_granted",
                    "oauth_application",
                    app_id,
                    &app_name,
                ))?;
                Ok(code)
            }
        })
        .await?;
    let mut params = vec![("code", code)];
    if !state.is_empty() {
        params.push(("state", state));
    }
    let location = append_query(&matched_redirect, &params);
    redirect_after_consent(&location, as_json)
}

// ---------------------------------------------------------------- /oauth/token

enum TokenOutcome {
    Tokens(store::IssuedTokens),
    Error(StatusCode, &'static str, Option<&'static str>),
}

pub async fn token(c: Ctx, headers: HeaderMap, bytes: Bytes) -> Result<Response> {
    let fields = BodyFields::parse(&headers, &bytes);
    let (client_id, client_secret) = client_credentials(&headers, &fields);
    let app = match c
        .read(move |r| check_client(r, client_id.as_deref(), client_secret.as_deref()))
        .await?
    {
        ClientAuth::Valid(app) => app,
        ClientAuth::Invalid => {
            return Ok(oauth_error(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                None,
            ));
        }
    };
    let grant_type = fields
        .get("grant_type")
        .unwrap_or_default()
        .trim()
        .to_owned();
    if grant_type == "authorization_code" {
        let code = fields.get("code").unwrap_or_default().trim().to_owned();
        let redirect_uri = fields
            .get("redirect_uri")
            .unwrap_or_default()
            .trim()
            .to_owned();
        let code_verifier = fields
            .get("code_verifier")
            .unwrap_or_default()
            .trim()
            .to_owned();
        if code.is_empty() || redirect_uri.is_empty() {
            return Ok(oauth_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                None,
            ));
        }
        let app_id = app.app.id;
        let app_name = app.app.name.clone();
        let outcome = c
            .write(move |tx| {
                let Some(row) = store::find_code(tx, &code, app_id)? else {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        None,
                    ));
                };
                if row.redirect_uri != redirect_uri {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        None,
                    ));
                }
                if !verify_pkce(
                    &code_verifier,
                    row.code_challenge.as_deref().unwrap_or(""),
                    row.code_challenge_method.as_deref(),
                ) {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        Some("PKCE verification failed"),
                    ));
                }
                let Some(user) = User::load(tx, row.user_id)? else {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        None,
                    ));
                };
                let capped = cap_scopes_for_user(&user, &row.scope);
                if capped.is_empty() {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_scope",
                        None,
                    ));
                }
                store::mark_code_used(tx, row.id)?;
                let issued = store::issue_tokens(tx, app_id, row.user_id, &capped)?;
                tx.log(twb_core::Change::new(
                    "oauth_token_issued",
                    "oauth_application",
                    app_id,
                    &app_name,
                ))?;
                Ok(TokenOutcome::Tokens(issued))
            })
            .await?;
        return Ok(token_reply(&c, outcome));
    }
    if grant_type == "refresh_token" {
        let refresh = fields
            .get("refresh_token")
            .unwrap_or_default()
            .trim()
            .to_owned();
        if refresh.is_empty() {
            return Ok(oauth_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                None,
            ));
        }
        let app_id = app.app.id;
        let app_name = app.app.name.clone();
        let outcome = c
            .write(move |tx| {
                let Some(existing) = store::find_refresh(tx, &refresh, app_id)? else {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        None,
                    ));
                };
                let Some(user) = User::load(tx, existing.user_id)? else {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        None,
                    ));
                };
                let capped = cap_scopes_for_user(&user, &existing.scopes);
                if capped.is_empty() {
                    return Ok(TokenOutcome::Error(
                        StatusCode::BAD_REQUEST,
                        "invalid_scope",
                        None,
                    ));
                }
                store::revoke_row(tx, existing.id)?;
                let issued = store::issue_tokens(tx, app_id, existing.user_id, &capped)?;
                tx.log(twb_core::Change::new(
                    "oauth_token_refreshed",
                    "oauth_application",
                    app_id,
                    &app_name,
                ))?;
                Ok(TokenOutcome::Tokens(issued))
            })
            .await?;
        return Ok(token_reply(&c, outcome));
    }
    Ok(oauth_error(
        StatusCode::BAD_REQUEST,
        "unsupported_grant_type",
        None,
    ))
}

fn token_reply(c: &Ctx, outcome: TokenOutcome) -> Response {
    match outcome {
        TokenOutcome::Tokens(issued) => {
            let now = c.app.now();
            let expires_in = (issued.expires_at.unix() - now.unix()).max(0);
            json_response(
                StatusCode::OK,
                json!({
                    "access_token": issued.access,
                    "token_type": "Bearer",
                    "expires_in": expires_in,
                    "scope": issued.scopes.replace(',', " "),
                    "refresh_token": issued.refresh,
                }),
            )
        }
        TokenOutcome::Error(status, error, description) => oauth_error(status, error, description),
    }
}

// ---------------------------------------------------------------- /oauth/revoke

pub async fn revoke(c: Ctx, headers: HeaderMap, bytes: Bytes) -> Result<Response> {
    let fields = BodyFields::parse(&headers, &bytes);
    let token_value = fields.get("token").unwrap_or_default().trim().to_owned();
    if token_value.is_empty() {
        return Ok(oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            None,
        ));
    }
    // RFC 7009: a bad client proof does not stop the revocation.
    let (client_id, client_secret) = client_credentials(&headers, &fields);
    let app_id = c
        .read(move |r| {
            Ok(
                match check_client(r, client_id.as_deref(), client_secret.as_deref())? {
                    ClientAuth::Valid(row) => Some(row.app.id),
                    ClientAuth::Invalid => None,
                },
            )
        })
        .await?;
    c.write(move |tx| {
        if store::revoke_token(tx, &token_value, app_id)? {
            tx.log(twb_core::Change::new(
                "oauth_token_revoked",
                "oauth_application",
                app_id.unwrap_or(0),
                "OAuth token",
            ))?;
        }
        Ok(())
    })
    .await?;
    Response::builder()
        .status(StatusCode::OK)
        .body(Body::empty())
        .map_err(Error::internal)
}

// ---------------------------------------------------------------- well-known metadata

fn issuer_base(c: &Ctx, headers: &HeaderMap, app_base: &str) -> String {
    request_base(c, headers, app_base.trim().trim_end_matches('/'))
}

pub async fn well_known(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    let app_base: String = c.read(|r| r.setting("app_base_url")).await?;
    let issuer = issuer_base(&c, &headers, &app_base);
    Ok(Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth/authorize"),
        "token_endpoint": format!("{issuer}/oauth/token"),
        "revocation_endpoint": format!("{issuer}/oauth/revoke"),
        "registration_endpoint": format!("{issuer}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post", "none"],
        "scopes_supported": mcp_scope_set().into_iter().collect::<Vec<_>>(),
    })))
}

pub async fn well_known_protected_resource(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    let app_base: String = c.read(|r| r.setting("app_base_url")).await?;
    let issuer = issuer_base(&c, &headers, &app_base);
    let resource = format!("{issuer}/mcp");
    Ok(Json(json!({
        "resource": resource,
        "authorization_servers": [issuer],
        "bearer_methods_supported": ["header"],
        "scopes_supported": mcp_scope_set().into_iter().collect::<Vec<_>>(),
        "resource_documentation": format!("{issuer}/docs/integrations/MCP.md"),
    })))
}

// ---------------------------------------------------------------- /oauth/register

fn dcr_owner_user_id(r: &twb_core::Reader) -> Result<Option<i64>> {
    if let Some(admin) = twb_users::external::first_active_admin_id(r).ok().flatten() {
        return Ok(Some(admin));
    }
    Ok(twb_users::external::first_active_user_id(r).ok().flatten())
}

pub async fn register(c: Ctx, Json(data): Json<Value>) -> Result<Response> {
    let redirect_uris: Vec<String> = match data.get("redirect_uris") {
        Some(Value::Array(list)) if !list.is_empty() => {
            let mut out = Vec::new();
            for item in list {
                let Some(text) = item.as_str() else {
                    return Ok(oauth_error(
                        StatusCode::BAD_REQUEST,
                        "invalid_client_metadata",
                        Some("redirect_uris required"),
                    ));
                };
                if !redirect_uri_allowed_for_dcr(text) {
                    return Ok(oauth_error(
                        StatusCode::BAD_REQUEST,
                        "invalid_redirect_uri",
                        Some("One or more redirect_uris are not allowed for dynamic registration"),
                    ));
                }
                out.push(text.to_owned());
            }
            out
        }
        _ => {
            return Ok(oauth_error(
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                Some("redirect_uris required"),
            ));
        }
    };
    let auth_method_name = data
        .get("token_endpoint_auth_method")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("none")
        .to_owned();
    if !DCR_TOKEN_ENDPOINT_AUTH_METHODS.contains(&auth_method_name.as_str()) {
        return Ok(oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            Some(
                "token_endpoint_auth_method must be one of: none, client_secret_post, client_secret_basic",
            ),
        ));
    }
    let is_confidential = auth_method_name != "none";
    let Some(owner_id) = c.read(dcr_owner_user_id).await? else {
        return Ok(oauth_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            Some("No user available to own the client"),
        ));
    };
    let allowed = MCP_USER_SCOPES;
    let allowed_set: BTreeSet<&str> = allowed
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let requested_scope = data
        .get("scope")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace(',', " ");
    let allowed_scopes = if requested_scope.trim().is_empty() {
        allowed.to_owned()
    } else {
        let granted: Vec<&str> = requested_scope
            .split_whitespace()
            .filter(|scope| allowed_set.contains(scope))
            .collect();
        if granted.is_empty() {
            allowed.to_owned()
        } else {
            granted.join(",")
        }
    };
    let client_name = data
        .get("client_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("MCP Client")
        .chars()
        .take(200)
        .collect::<String>();
    let description = data
        .get("client_uri")
        .and_then(Value::as_str)
        .or_else(|| data.get("software_id").and_then(Value::as_str))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("Dynamically registered MCP client")
        .chars()
        .take(500)
        .collect::<String>();
    let grant_types = vec!["authorization_code".to_owned(), "refresh_token".to_owned()];
    let outcome = c
        .write(move |tx| {
            let (app, plain) = store::create_app(
                tx,
                owner_id,
                &client_name,
                &description,
                &redirect_uris,
                &allowed_scopes,
                is_confidential,
                &grant_types,
            )?;
            Ok((app, plain))
        })
        .await;
    let (app, plain) = match outcome {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!("OAuth client registration failed: {error}");
            return Ok(oauth_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                Some("Could not register client"),
            ));
        }
    };
    let mut body = json!({
        "client_id": app.client_id,
        "client_id_issued_at": app.created_at.unix(),
        "client_name": app.name,
        "redirect_uris": app.redirect_uris,
        "grant_types": app.grant_types,
        "response_types": ["code"],
        "token_endpoint_auth_method": auth_method_name,
        "scope": app.allowed_scopes.join(" "),
    });
    if let Some(plain) = plain {
        body["client_secret"] = json!(plain);
        body["client_secret_expires_at"] = json!(0);
    }
    Ok(json_response(StatusCode::CREATED, body))
}

// ---------------------------------------------------------------- /api/v1/oauth/applications

fn require_admin_or_bearer(c: &Ctx, headers: &HeaderMap) -> Result<()> {
    let user = c.user()?;
    let has_bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            let lower = v.to_ascii_lowercase();
            lower.starts_with("bearer ") || lower.starts_with("token ")
        });
    if has_bearer || user.is_admin || user.can("manage_settings") {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

fn app_json(app: &OAuthApp) -> Value {
    json!({
        "id": app.id,
        "client_id": app.client_id,
        "name": app.name,
        "description": app.description,
        "redirect_uris": app.redirect_uris,
        "allowed_scopes": app.allowed_scopes,
        "grant_types": app.grant_types,
        "is_confidential": app.is_confidential,
        "is_active": app.is_active,
        "owner_user_id": app.owner_user_id,
        "created_at": app.created_at,
        "updated_at": app.updated_at,
    })
}

pub async fn api_list_applications(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    require_admin_or_bearer(&c, &headers)?;
    let apps = c.read(store::list_apps).await?;
    Ok(Json(json!({
        "applications": apps.iter().map(app_json).collect::<Vec<_>>(),
    })))
}

pub async fn api_create_application(
    c: Ctx,
    headers: HeaderMap,
    Json(data): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    require_admin_or_bearer(&c, &headers)?;
    let user = c.user()?;
    let name = data
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    if name.is_empty() {
        return Err(Error::invalid("name is required"));
    }
    let redirect_uris: Vec<String> = match data.get("redirect_uris") {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(|u| u.trim().to_owned())
            .filter(|u| !u.is_empty())
            .collect(),
        Some(Value::String(text)) => text
            .split(',')
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    let scopes = match data.get("allowed_scopes") {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::String(text)) if !text.trim().is_empty() => text.trim().to_owned(),
        _ => "read:projects,read:time_entries,write:time_entries".to_owned(),
    };
    let description = data
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let is_confidential = data
        .get("is_confidential")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let owner = user.id;
    let grants = vec!["authorization_code".to_owned()];
    let (app, plain) = c
        .write(move |tx| {
            store::create_app(
                tx,
                owner,
                &name,
                &description,
                &redirect_uris,
                &scopes,
                is_confidential,
                &grants,
            )
        })
        .await?;
    let mut payload = app_json(&app);
    payload["client_secret"] = json!(plain);
    Ok((StatusCode::CREATED, Json(payload)))
}

pub async fn api_rotate_application(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let (app, plain) = c.write(move |tx| store::rotate_app_secret(tx, id)).await?;
    Ok(Json(json!({
        "application": app_json(&app),
        "client_secret": plain,
    })))
}

pub async fn api_delete_application(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    c.write(move |tx| store::delete_app(tx, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_helpers_follow_the_old_rules() {
        let allowed = vec!["read:projects".to_owned(), "write:time_entries".to_owned()];
        assert_eq!(
            intersect_scopes("", &allowed),
            "read:projects,write:time_entries"
        );
        assert_eq!(
            intersect_scopes("read:projects read:other", &allowed),
            "read:projects"
        );
        assert_eq!(intersect_scopes("read:projects", &[]), "read:projects");
        assert!(verify_pkce(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            Some("S256")
        ));
        assert!(!verify_pkce(
            "wrong",
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            Some("S256")
        ));
        assert!(!verify_pkce(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            Some("plain")
        ));
        assert_eq!(
            pkce_s256_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn dcr_redirect_allow_list_matches_the_old_one() {
        assert!(redirect_uri_allowed_for_dcr("http://localhost:3118/cb"));
        assert!(redirect_uri_allowed_for_dcr("http://127.0.0.1:9000/cb"));
        assert!(redirect_uri_allowed_for_dcr(
            "https://claude.ai/api/mcp/auth_callback"
        ));
        assert!(redirect_uri_allowed_for_dcr(
            "https://www.cursor.com/agents/mcp/oauth/callback"
        ));
        assert!(redirect_uri_allowed_for_dcr(
            "cursor://anysphere.cursor-retrieval"
        ));
        assert!(redirect_uri_allowed_for_dcr("vscode://publisher.extension"));
        assert!(!redirect_uri_allowed_for_dcr("https://evil.example/cb"));
        assert!(!redirect_uri_allowed_for_dcr(
            "http://localhost.attacker.example/cb"
        ));
        assert!(!redirect_uri_allowed_for_dcr("http://evil.example/cb"));
        assert!(!redirect_uri_allowed_for_dcr("https://claude.ai/cb#frag"));
        assert!(!redirect_uri_allowed_for_dcr("https://user@claude.ai/cb"));
        assert!(!redirect_uri_allowed_for_dcr(""));
    }
}
