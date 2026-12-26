//! SCIM 2.0 Users API (RFC 7643 / 7644), the old `app/routes/api_scim.py`.
//! Active only when the `scim_enabled` setting is on; the bearer token is the office secret.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use twb_core::axum::body::{Body, Bytes};
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::{Ctx, Error, Json, Path, Query, Result, Tx};

use crate::settings;
use crate::store::{self, ScimUser};

pub const SCIM_LIST_RESPONSE: &str = "urn:ietf:params:scim:api:messages:2.0:ListResponse";
pub const SCIM_ERROR: &str = "urn:ietf:params:scim:api:messages:2.0:Error";
pub const SCIM_USER: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
pub const SCIM_JSON: &str = "application/scim+json";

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

/// `_scim_auth_ok`: Bearer token equals the configured SCIM token (constant-time).
pub fn scim_auth_ok(r: &twb_core::Reader, headers: &HeaderMap) -> Result<bool> {
    let enabled: bool = r.setting(settings::SCIM_ENABLED)?;
    if !enabled {
        return Ok(false);
    }
    let expected = r.secret_setting(settings::SCIM_BEARER_TOKEN)?;
    let expected = expected.trim();
    if expected.is_empty() {
        return Ok(false);
    }
    let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) else {
        return Ok(false);
    };
    if !auth.to_ascii_lowercase().starts_with("bearer ") {
        return Ok(false);
    }
    let token = auth[7..].trim();
    Ok(constant_time_eq(token, expected))
}

pub fn scim_json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        "content-type",
        "application/scim+json"
            .parse()
            .unwrap_or_else(|_| "application/json".parse().expect("static header")),
    );
    response
}

/// `_scim_unauthorized`.
pub fn scim_unauthorized() -> Response {
    scim_json_response(
        StatusCode::UNAUTHORIZED,
        json!({"schemas": [SCIM_ERROR], "detail": "Unauthorized", "status": "401"}),
    )
}

/// `_scim_error`.
pub fn scim_error(detail: &str, status: StatusCode) -> Response {
    scim_json_response(
        status,
        json!({"schemas": [SCIM_ERROR], "detail": detail, "status": status.as_u16().to_string()}),
    )
}

fn empty_ok(status: StatusCode) -> Response {
    Response::builder()
        .status(status)
        .body(Body::empty())
        .unwrap_or_else(|_| status.into_response())
}

/// `_split_name`: full name, given name, family name.
pub fn split_name(full_name: Option<&str>) -> (String, String, String) {
    let full = full_name.unwrap_or("").trim();
    if full.is_empty() {
        return (String::new(), String::new(), String::new());
    }
    let mut parts = full.splitn(2, char::is_whitespace);
    let given = parts.next().unwrap_or("").to_owned();
    let family = parts.next().map(str::trim).unwrap_or("").to_owned();
    (full.to_owned(), given, family)
}

/// `_user_to_scim`.
pub fn user_to_scim(user: &ScimUser) -> Value {
    let (formatted, given, family) = split_name(user.full_name.as_deref());
    let display = if formatted.is_empty() {
        user.username.clone()
    } else {
        formatted.clone()
    };
    let created = user.created_at.to_string();
    let modified = user.last_login.unwrap_or(user.created_at).to_string();
    let emails = match user.email.as_deref().filter(|e| !e.is_empty()) {
        Some(email) => json!([{"value": email, "type": "work", "primary": true}]),
        None => json!([]),
    };
    json!({
        "schemas": [SCIM_USER],
        "id": user.id.to_string(),
        "externalId": user.scim_external_id,
        "userName": user.username,
        "name": {
            "formatted": display,
            "givenName": given,
            "familyName": family,
        },
        "displayName": display,
        "emails": emails,
        "active": user.is_active,
        "meta": {
            "resourceType": "User",
            "created": created,
            "lastModified": modified,
            "location": format!("/scim/v2/Users/{}", user.id),
        },
    })
}

/// `_parse_name_from_scim`.
pub fn parse_name_from_scim(data: &Value) -> Option<String> {
    let name = data.get("name")?;
    let object = name.as_object()?;
    let formatted = object
        .get("formatted")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !formatted.is_empty() {
        return Some(formatted.to_owned());
    }
    let given = object
        .get("givenName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let family = object
        .get("familyName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let joined = [given, family]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}

/// `_parse_email_from_scim`: primary, else work, else the first one; lowercased.
pub fn parse_email_from_scim(data: &Value) -> Option<String> {
    let emails = data.get("emails")?.as_array()?;
    let mut primary = None;
    let mut work = None;
    let mut first = None;
    for entry in emails {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let value = object
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if value.is_empty() {
            continue;
        }
        if first.is_none() {
            first = Some(value.clone());
        }
        if object.get("primary").and_then(Value::as_bool) == Some(true) {
            primary = Some(value.clone());
        }
        if object
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind.eq_ignore_ascii_case("work"))
        {
            work = Some(value.clone());
        }
    }
    primary.or(work).or(first)
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(list)) => !list.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn value_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn json_body(bytes: &Bytes) -> Map<String, Value> {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

async fn require_enabled(c: &Ctx) -> Result<bool> {
    c.read(|r| r.setting::<bool>(settings::SCIM_ENABLED)).await
}

// ---------------------------------------------------------------- discovery

pub async fn service_provider_config(c: Ctx, headers: HeaderMap) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    Ok(scim_json_response(
        StatusCode::OK,
        json!({
            "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig"],
            "documentationUri": "https://github.com/",
            "patch": {"supported": true},
            "bulk": {"supported": false, "maxOperations": 0, "maxPayloadSize": 0},
            "filter": {"supported": true, "maxResults": 200},
            "changePassword": {"supported": false},
            "sort": {"supported": false},
            "etag": {"supported": false},
            "authenticationSchemes": [{
                "type": "oauthbearertoken",
                "name": "OAuth Bearer Token",
                "description": "Authentication via SCIM_BEARER_TOKEN",
                "specUri": "https://tools.ietf.org/html/rfc6750",
                "primary": true
            }],
        }),
    ))
}

pub async fn resource_types(c: Ctx, headers: HeaderMap) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    Ok(scim_json_response(
        StatusCode::OK,
        json!({
            "schemas": [SCIM_LIST_RESPONSE],
            "totalResults": 1,
            "Resources": [{
                "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ResourceType"],
                "id": "User",
                "name": "User",
                "endpoint": "/scim/v2/Users",
                "description": "User Account",
                "schema": SCIM_USER,
                "schemaExtensions": [],
            }],
        }),
    ))
}

pub async fn schemas(c: Ctx, headers: HeaderMap) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    Ok(scim_json_response(
        StatusCode::OK,
        json!({
            "schemas": [SCIM_LIST_RESPONSE],
            "totalResults": 1,
            "Resources": [{
                "id": SCIM_USER,
                "name": "User",
                "description": "User Account",
                "attributes": [
                    {"name": "userName", "type": "string", "required": true, "uniqueness": "server"},
                    {"name": "externalId", "type": "string", "required": false},
                    {"name": "active", "type": "boolean", "required": false},
                    {"name": "name", "type": "complex", "subAttributes": [
                        {"name": "formatted", "type": "string"},
                        {"name": "givenName", "type": "string"},
                        {"name": "familyName", "type": "string"}
                    ]},
                    {"name": "emails", "type": "complex", "multiValued": true, "subAttributes": [
                        {"name": "value", "type": "string"},
                        {"name": "type", "type": "string"},
                        {"name": "primary", "type": "boolean"}
                    ]}
                ],
            }],
        }),
    ))
}

// ---------------------------------------------------------------- users

fn filter_value(filter: &str, attr: &str) -> Option<String> {
    let lower = filter.to_ascii_lowercase();
    let needle = format!("{} eq", attr.to_ascii_lowercase());
    let start = lower.find(&needle)?;
    let after = &filter[start + needle.len()..];
    let quote = after.find('"')?;
    let rest = &after[quote + 1..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

pub async fn list_users(
    c: Ctx,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    let start_index = query
        .get("startIndex")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let count = query
        .get("count")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(100)
        .clamp(0, 200);
    let filter = query
        .get("filter")
        .map(|v| v.trim().to_owned())
        .unwrap_or_default();
    let username_filter = filter_value(&filter, "userName");
    let external_filter = filter_value(&filter, "externalId");
    let (total, users) = c
        .read(move |r| {
            let mut sql = String::from(
                "SELECT id, username, email, full_name, is_active, scim_external_id, created_at, last_login
                 FROM users WHERE 1=1",
            );
            let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();
            if let Some(username) = &username_filter {
                sql.push_str(" AND username = ?");
                params_vec.push(rusqlite::types::Value::Text(username.clone()));
            }
            if let Some(external) = &external_filter {
                sql.push_str(&format!(
                    " AND scim_external_id = ?{}",
                    if username_filter.is_some() { 2 } else { 1 }
                ));
                params_vec.push(rusqlite::types::Value::Text(external.clone()));
            }
            let total: i64 = r.query_row(
                &format!("SELECT count(*) FROM ({sql})"),
                rusqlite::params_from_iter(params_vec.iter()),
                |x| x.get(0),
            )?;
            let mut rows = Vec::new();
            if count > 0 {
                sql.push_str(&format!(" ORDER BY id ASC LIMIT {count} OFFSET {}", start_index - 1));
                let mut q = r.prepare(&sql)?;
                let mapped = q.query_map(rusqlite::params_from_iter(params_vec.iter()), |row| {
                    Ok(ScimUser {
                        id: row.get(0)?,
                        username: row.get(1)?,
                        email: row.get(2)?,
                        full_name: row.get(3)?,
                        is_active: row.get(4)?,
                        scim_external_id: row.get(5)?,
                        created_at: row.get(6)?,
                        last_login: row.get(7)?,
                    })
                })?;
                rows = mapped.collect::<rusqlite::Result<Vec<_>>>()?;
            }
            Ok((total, rows))
        })
        .await?;
    Ok(scim_json_response(
        StatusCode::OK,
        json!({
            "schemas": [SCIM_LIST_RESPONSE],
            "totalResults": total,
            "startIndex": start_index,
            "itemsPerPage": users.len(),
            "Resources": users.iter().map(user_to_scim).collect::<Vec<_>>(),
        }),
    ))
}

fn parse_user_id(text: &str) -> Option<i64> {
    text.trim().parse::<i64>().ok()
}

pub async fn get_user(c: Ctx, Path(id): Path<String>, headers: HeaderMap) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    let Some(uid) = parse_user_id(&id) else {
        return Ok(scim_error("User not found", StatusCode::NOT_FOUND));
    };
    let user = c.read(move |r| store::load_scim_user(r, uid)).await?;
    match user {
        Some(user) => Ok(scim_json_response(StatusCode::OK, user_to_scim(&user))),
        None => Ok(scim_error("User not found", StatusCode::NOT_FOUND)),
    }
}

pub async fn create_user(c: Ctx, headers: HeaderMap, bytes: Bytes) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    let data = Value::Object(json_body(&bytes));
    let username = value_text(data.get("userName")).trim().to_lowercase();
    if username.is_empty() {
        return Ok(scim_error("userName is required", StatusCode::BAD_REQUEST));
    }
    let email = parse_email_from_scim(&data);
    let full_name = parse_name_from_scim(&data);
    let external_id = {
        let text = value_text(data.get("externalId")).trim().to_owned();
        (!text.is_empty()).then_some(text)
    };
    let active = match data.get("active") {
        None | Some(Value::Null) => true,
        other => truthy(other),
    };
    let reserved = c
        .read({
            let username = username.clone();
            move |r| Ok(store::is_configured_admin_username(r, &username))
        })
        .await?;
    if reserved {
        return Ok(scim_error("userName is reserved", StatusCode::BAD_REQUEST));
    }
    let taken = c
        .read({
            let username = username.clone();
            move |r| {
                Ok(r.query_row(
                    "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)",
                    [&username],
                    |x| x.get::<_, bool>(0),
                )?)
            }
        })
        .await?;
    if taken {
        return Ok(scim_error("userName already exists", StatusCode::CONFLICT));
    }
    let result = c
        .write({
            let username = username.clone();
            move |tx| {
                let now = tx.now();
                let hours = settings::default_hours(tx);
                tx.execute(
                    "INSERT INTO users (username, email, full_name, role, created_at, is_active,
                         auth_provider, scim_external_id, standard_hours_per_day)
                     VALUES (?1, ?2, ?3, 'user', ?4, ?5, 'scim', ?6, ?7)",
                    rusqlite::params![&username, email, full_name, now, active, external_id, hours],
                )?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT OR IGNORE INTO user_roles (user_id, role_id, assigned_at)
                     SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
                    rusqlite::params![id, now],
                )?;
                let user = store::load_scim_user(tx, id)?
                    .ok_or_else(|| Error::internal("new SCIM user is missing"))?;
                store::log_user_change(tx, true, &user, "SCIM user created")?;
                Ok(user)
            }
        })
        .await;
    match result {
        Ok(user) => Ok(scim_json_response(StatusCode::CREATED, user_to_scim(&user))),
        Err(error) => {
            tracing::warn!("SCIM create user failed: {error}");
            Ok(scim_error(
                "Failed to create user",
                StatusCode::INTERNAL_SERVER_ERROR,
            ))
        }
    }
}

pub struct AppliedFields {
    pub username: String,
    pub email: Option<String>,
    pub full_name: Option<String>,
    pub external_id: Option<String>,
    pub is_active: bool,
}

impl AppliedFields {
    fn from_user(user: &ScimUser) -> Self {
        Self {
            username: user.username.clone(),
            email: user.email.clone(),
            full_name: user.full_name.clone(),
            external_id: user.scim_external_id.clone(),
            is_active: user.is_active,
        }
    }
}

enum FieldError {
    Reserved,
    UsernameTaken,
    Invalid,
}

/// `_apply_user_fields` on the data of a PUT (all fields sent replace the stored ones).
fn apply_user_fields(
    tx: &Tx,
    user_id: i64,
    fields: &mut AppliedFields,
    data: &Map<String, Value>,
) -> std::result::Result<(), FieldError> {
    let current_username = fields.username.clone();
    if let Some(value) = data.get("userName")
        && truthy(Some(value))
    {
        let new_username = value_text(Some(value)).trim().to_lowercase();
        if store::is_configured_admin_username(tx, &new_username)
            && new_username != current_username
        {
            return Err(FieldError::Reserved);
        }
        if new_username != current_username {
            let taken: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1 AND id <> ?2)",
                    rusqlite::params![&new_username, user_id],
                    |x| x.get(0),
                )
                .map_err(|_| FieldError::Invalid)?;
            if taken {
                return Err(FieldError::UsernameTaken);
            }
        }
        fields.username = new_username;
    }
    if data.contains_key("externalId") {
        let text = value_text(data.get("externalId")).trim().to_owned();
        fields.external_id = (!text.is_empty()).then_some(text);
    }
    if let Some(value) = data.get("active")
        && !value.is_null()
    {
        fields.is_active = truthy(Some(value));
    }
    if data.contains_key("name")
        && let Some(name) = parse_name_from_scim(&Value::Object(data.clone()))
    {
        fields.full_name = Some(name);
    }
    if data.contains_key("emails") {
        fields.email = parse_email_from_scim(&Value::Object(data.clone()));
    }
    Ok(())
}

fn save_fields(
    tx: &Tx,
    user_id: i64,
    fields: &AppliedFields,
    description: &str,
) -> Result<ScimUser> {
    tx.execute(
        "UPDATE users SET username = ?1, email = ?2, full_name = ?3, scim_external_id = ?4, is_active = ?5
         WHERE id = ?6",
        rusqlite::params![
            &fields.username,
            &fields.email,
            &fields.full_name,
            &fields.external_id,
            fields.is_active,
            user_id
        ],
    )?;
    if !fields.is_active {
        tx.execute("DELETE FROM core_sessions WHERE user_id = ?1", [user_id])?;
    }
    let user =
        store::load_scim_user(tx, user_id)?.ok_or_else(|| Error::not_found("User not found"))?;
    store::log_user_change(tx, false, &user, description)?;
    Ok(user)
}

pub async fn replace_user(
    c: Ctx,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    let Some(uid) = parse_user_id(&id) else {
        return Ok(scim_error("User not found", StatusCode::NOT_FOUND));
    };
    let data = json_body(&bytes);
    let current = c.read(move |r| store::load_scim_user(r, uid)).await?;
    let Some(current) = current else {
        return Ok(scim_error("User not found", StatusCode::NOT_FOUND));
    };
    let result = c
        .write(move |tx| {
            let mut fields = AppliedFields::from_user(&current);
            match apply_user_fields(tx, uid, &mut fields, &data) {
                Ok(()) => {}
                Err(FieldError::Reserved) => {
                    return Ok(Err((StatusCode::BAD_REQUEST, "userName is reserved")));
                }
                Err(FieldError::UsernameTaken) => {
                    return Ok(Err((StatusCode::CONFLICT, "userName already exists")));
                }
                Err(FieldError::Invalid) => {
                    return Ok(Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update user",
                    )));
                }
            }
            if store::would_lock_out_last_admin(tx, uid, fields.is_active, true)? {
                return Ok(Err((
                    StatusCode::CONFLICT,
                    "Cannot deactivate the last administrator",
                )));
            }
            match save_fields(tx, uid, &fields, "SCIM user replaced") {
                Ok(user) => Ok(Ok(user)),
                Err(error) => {
                    tracing::warn!("SCIM replace user failed: {error}");
                    Ok(Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update user",
                    )))
                }
            }
        })
        .await?;
    if let Ok(user) = &result
        && !user.is_active
    {
        c.app.recheck_live();
    }
    match result {
        Ok(user) => Ok(scim_json_response(StatusCode::OK, user_to_scim(&user))),
        Err((status, detail)) => Ok(scim_error(detail, status)),
    }
}

fn patch_name_path(fields: &mut AppliedFields, path: &str, value: &Value) {
    let lowered = path.to_ascii_lowercase();
    let text = value_text(Some(value)).trim().to_owned();
    if lowered == "name.formatted" {
        if !text.is_empty() {
            fields.full_name = Some(text);
        }
    } else if lowered == "name.givenname" {
        let (_, _, family) = split_name(fields.full_name.as_deref());
        fields.full_name = Some(
            [text, family]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        );
    } else if lowered == "name.familyname" {
        let (_, given, _) = split_name(fields.full_name.as_deref());
        fields.full_name = Some(
            [given, text]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        );
    } else {
        let data = if value.is_object() {
            value.clone()
        } else {
            json!({"name": value})
        };
        if let Some(name) = parse_name_from_scim(&data) {
            fields.full_name = Some(name);
        }
    }
}

fn apply_patch_ops(
    tx: &Tx,
    user_id: i64,
    fields: &mut AppliedFields,
    data: &Map<String, Value>,
) -> std::result::Result<(), FieldError> {
    let ops = data
        .get("Operations")
        .or_else(|| data.get("operations"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for op in ops {
        let Some(op) = op.as_object() else {
            continue;
        };
        let kind = op
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if kind != "replace" && kind != "add" {
            continue;
        }
        let path = op
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let value = op.get("value").cloned().unwrap_or(Value::Null);
        let lower_path = path.to_ascii_lowercase();
        let value_object = value.as_object();
        if lower_path == "active"
            || (path.is_empty() && value_object.is_some_and(|o| o.contains_key("active")))
        {
            let active_value = if lower_path == "active" {
                &value
            } else {
                value_object
                    .and_then(|o| o.get("active"))
                    .unwrap_or(&Value::Null)
            };
            fields.is_active = truthy(Some(active_value));
        } else if matches!(
            lower_path.as_str(),
            "name.formatted" | "name.givenname" | "name.familyname"
        ) || (path.is_empty() && value_object.is_some_and(|o| o.contains_key("name")))
        {
            if lower_path.starts_with("name.") {
                patch_name_path(fields, &path, &value);
            } else {
                let name_value = value_object
                    .and_then(|o| o.get("name"))
                    .cloned()
                    .unwrap_or_else(|| value.clone());
                let data = json!({"name": name_value});
                if let Some(name) = parse_name_from_scim(&data) {
                    fields.full_name = Some(name);
                }
            }
        } else if lower_path.starts_with("emails")
            || (path.is_empty() && value_object.is_some_and(|o| o.contains_key("emails")))
        {
            if lower_path == "emails" && value.is_array() {
                fields.email = parse_email_from_scim(&json!({"emails": value}));
            } else if let Some(object) = value_object {
                if object.contains_key("emails") {
                    fields.email = parse_email_from_scim(&Value::Object(object.clone()));
                }
            } else if let Value::String(text) = &value {
                let cleaned = text.trim().to_lowercase();
                fields.email = (!cleaned.is_empty()).then_some(cleaned);
            }
        } else if path.is_empty()
            && let Some(object) = value_object
        {
            apply_user_fields(tx, user_id, fields, object)?;
        }
    }
    Ok(())
}

pub async fn patch_user(
    c: Ctx,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    let Some(uid) = parse_user_id(&id) else {
        return Ok(scim_error("User not found", StatusCode::NOT_FOUND));
    };
    let data = json_body(&bytes);
    let current = c.read(move |r| store::load_scim_user(r, uid)).await?;
    let Some(current) = current else {
        return Ok(scim_error("User not found", StatusCode::NOT_FOUND));
    };
    let result = c
        .write(move |tx| {
            let mut fields = AppliedFields::from_user(&current);
            match apply_patch_ops(tx, uid, &mut fields, &data) {
                Ok(()) => {}
                Err(FieldError::Reserved) => {
                    return Ok(Err((StatusCode::BAD_REQUEST, "userName is reserved")));
                }
                Err(FieldError::UsernameTaken) => {
                    return Ok(Err((StatusCode::CONFLICT, "userName already exists")));
                }
                Err(FieldError::Invalid) => {
                    return Ok(Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to patch user",
                    )));
                }
            }
            if store::would_lock_out_last_admin(tx, uid, fields.is_active, true)? {
                return Ok(Err((
                    StatusCode::CONFLICT,
                    "Cannot deactivate the last administrator",
                )));
            }
            let description = if !fields.is_active {
                "SCIM user patched (deactivated)"
            } else {
                "SCIM user patched"
            };
            match save_fields(tx, uid, &fields, description) {
                Ok(user) => Ok(Ok(user)),
                Err(error) => {
                    tracing::warn!("SCIM patch user failed: {error}");
                    Ok(Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to patch user",
                    )))
                }
            }
        })
        .await?;
    if let Ok(user) = &result
        && !user.is_active
    {
        c.app.recheck_live();
    }
    match result {
        Ok(user) => Ok(scim_json_response(StatusCode::OK, user_to_scim(&user))),
        Err((status, detail)) => Ok(scim_error(detail, status)),
    }
}

pub async fn delete_user(c: Ctx, Path(id): Path<String>, headers: HeaderMap) -> Result<Response> {
    if !require_enabled(&c).await? {
        return Err(Error::not_found("Not found."));
    }
    if !c.read(move |r| scim_auth_ok(r, &headers)).await? {
        return Ok(scim_unauthorized());
    }
    let Some(uid) = parse_user_id(&id) else {
        return Ok(scim_error("User not found", StatusCode::NOT_FOUND));
    };
    let result = c
        .write(move |tx| {
            let Some(current) = store::load_scim_user(tx, uid)? else {
                return Ok(Err(StatusCode::NOT_FOUND));
            };
            if store::would_lock_out_last_admin(tx, uid, false, true)? {
                return Ok(Err(StatusCode::CONFLICT));
            }
            let mut fields = AppliedFields::from_user(&current);
            fields.is_active = false;
            save_fields(tx, uid, &fields, "SCIM user deactivated (DELETE)")?;
            Ok(Ok(()))
        })
        .await?;
    if result.is_ok() {
        c.app.recheck_live();
    }
    match result {
        Ok(()) => Ok(empty_ok(StatusCode::NO_CONTENT)),
        Err(StatusCode::NOT_FOUND) => Ok(scim_error("User not found", StatusCode::NOT_FOUND)),
        Err(_) => Ok(scim_error(
            "Cannot deactivate the last administrator",
            StatusCode::CONFLICT,
        )),
    }
}

/// The summary for the SCIM admin screen.
pub async fn summary(c: Ctx, headers: HeaderMap) -> Result<Json<Value>> {
    let (enabled, token_set, app_base) = c
        .read(|r| {
            Ok((
                r.setting::<bool>(settings::SCIM_ENABLED)?,
                !r.secret_setting(settings::SCIM_BEARER_TOKEN)?
                    .trim()
                    .is_empty(),
                r.setting::<String>("app_base_url")?,
            ))
        })
        .await?;
    let base = crate::oidc::request_base(&c, &headers, app_base.trim().trim_end_matches('/'));
    Ok(Json(json!({
        "enabled": enabled,
        "token_set": token_set,
        "base_url": format!("{base}/scim/v2"),
        "users_url": format!("{base}/scim/v2/Users"),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_name_and_parsers_follow_the_old_rules() {
        assert_eq!(
            split_name(Some("Alice Example")),
            ("Alice Example".into(), "Alice".into(), "Example".into())
        );
        assert_eq!(split_name(Some("")), ("".into(), "".into(), "".into()));
        assert_eq!(
            split_name(Some("Alice")),
            ("Alice".into(), "Alice".into(), "".into())
        );
        assert_eq!(
            parse_name_from_scim(&json!({"name": {"formatted": " Dr Who "}})),
            Some("Dr Who".into())
        );
        assert_eq!(
            parse_name_from_scim(&json!({"name": {"givenName": "A", "familyName": "B"}})),
            Some("A B".into())
        );
        assert_eq!(parse_name_from_scim(&json!({})), None);
        assert_eq!(
            parse_email_from_scim(&json!({"emails": [
                {"value": "First@Example.test", "type": "home"},
                {"value": "Work@Example.test", "type": "work"},
                {"value": "Primary@Example.test", "primary": true}
            ]})),
            Some("primary@example.test".into())
        );
        assert_eq!(
            parse_email_from_scim(&json!({"emails": [{"value": "A@B.test"}]})),
            Some("a@b.test".into())
        );
        assert_eq!(parse_email_from_scim(&json!({"emails": []})), None);
    }

    #[test]
    fn scim_user_json_has_the_old_shape() {
        let user = ScimUser {
            id: 7,
            username: "scimuser".into(),
            email: Some("scim@example.test".into()),
            full_name: Some("SCIM User".into()),
            is_active: true,
            scim_external_id: Some("ext-1".into()),
            created_at: twb_core::Instant::parse("2026-03-04T10:00:00Z").unwrap(),
            last_login: None,
        };
        let value = user_to_scim(&user);
        assert_eq!(value["id"], "7");
        assert_eq!(value["userName"], "scimuser");
        assert_eq!(value["externalId"], "ext-1");
        assert_eq!(value["name"]["givenName"], "SCIM");
        assert_eq!(value["name"]["familyName"], "User");
        assert_eq!(value["emails"][0]["value"], "scim@example.test");
        assert_eq!(value["emails"][0]["primary"], true);
        assert_eq!(value["meta"]["location"], "/scim/v2/Users/7");
        assert_eq!(value["active"], true);
    }

    #[test]
    fn filter_parser_reads_user_name_and_external_id() {
        assert_eq!(
            filter_value(r#"userName eq "ann""#, "userName"),
            Some("ann".into())
        );
        assert_eq!(
            filter_value(r#"externalId eq "ext-9""#, "externalId"),
            Some("ext-9".into())
        );
        assert_eq!(filter_value(r#"userName eq "ann""#, "externalId"), None);
    }
}
