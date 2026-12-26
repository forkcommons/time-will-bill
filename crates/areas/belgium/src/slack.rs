//! Workspace Slack attendance connector (old `app/integrations/slack_attendance_connector.py` and
//! the Slack attendance routes of `app/routes/integrations_webhooks.py`).
//!
//! People run `/in`, `/brb`, `/back` and `/out` in the attendance channel. The webhook verifies
//! the Slack request signature (`v0=HMAC-SHA256("v0:{timestamp}:{body}")`, five minute window) and
//! records the action through the `workday` area. The two secrets live sealed in the `integrations`
//! table (old `config` JSON).
//!
//! Slack Web API calls (auth.test, users.info, chat.postMessage) follow the public docs in
//! `tools/services/slack/SOURCE.md`. No call is made to a real Slack workspace in the tests.

use std::collections::HashMap;

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use ts_rs::TS;
use twb_core::axum::body::Bytes;
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Map, Value, json};
use twb_core::{App, Change, Ctx, Json, Reader, Result, Tx};

use twb_workday::store as workday;

pub const PROVIDER_KEY: &str = "slack_attendance";
const PROVIDER_NAME: &str = "Slack Attendance";
const SLACK_AUTH_TEST: &str = "https://slack.com/api/auth.test";
const SLACK_USERS_INFO: &str = "https://slack.com/api/users.info";
const SLACK_POST_MESSAGE: &str = "https://slack.com/api/chat.postMessage";
const SLACK_SIGNATURE_VERSION: &str = "v0";
const SLACK_REQUEST_MAX_AGE: i64 = 60 * 5;

/// Old `ATTENDANCE_COMMANDS`.
pub const ATTENDANCE_COMMANDS: &[(&str, &str)] = &[
    ("/in", "clock_in"),
    ("/brb", "start_break"),
    ("/back", "end_break"),
    ("/out", "clock_out"),
];

/// The reply of `GET /api/integrations/slack-attendance/status`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct SlackStatus {
    pub ok: bool,
    pub connected: bool,
    pub attendance_channel_id: Option<String>,
    pub has_signing_secret: bool,
    pub attendance_url: String,
}

#[derive(Debug, Clone, Default)]
pub struct SlackConfig {
    pub bot_token: String,
    pub signing_secret: String,
    pub attendance_channel_id: Option<String>,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct ResolvedUser {
    pub id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub timezone: Option<String>,
}

impl ResolvedUser {
    pub fn display_name(&self) -> String {
        self.full_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.username.clone())
    }
}

fn integration_row(r: &Reader) -> Result<Option<(i64, bool, String)>> {
    Ok(r.query_row(
        "SELECT id, is_active, coalesce(config, '{}') FROM integrations
         WHERE provider = ?1 AND is_global = 1 ORDER BY id LIMIT 1",
        [PROVIDER_KEY],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )
    .optional()?)
}

fn stored_text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Null) | None => None,
        Some(other) => Some(other.to_string()),
    }
}

/// Reads the opened configuration of the global integration.
pub fn load_config(r: &Reader) -> Result<Option<SlackConfig>> {
    let Some((_id, is_active, config_text)) = integration_row(r)? else {
        return Ok(None);
    };
    let stored: Value = serde_json::from_str(&config_text).unwrap_or_else(|_| json!({}));
    let opened = |key: &str| -> String {
        let raw = stored_text(stored.get(key));
        match raw.as_deref() {
            Some(text) if !text.is_empty() => r.unseal(text).unwrap_or_default(),
            _ => String::new(),
        }
    };
    let attendance_channel_id = stored_text(stored.get("attendance_channel_id"))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    Ok(Some(SlackConfig {
        bot_token: opened("bot_token"),
        signing_secret: opened("signing_secret"),
        attendance_channel_id,
        is_active,
    }))
}

fn ensure_global(tx: &Tx) -> Result<i64> {
    if let Some((id, _, _)) = integration_row(tx)? {
        return Ok(id);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO integrations (name, provider, user_id, is_global, is_active, config,
             created_at, updated_at)
         VALUES (?1, ?2, NULL, 1, 0, '{}', ?3, ?3)",
        params![PROVIDER_NAME, PROVIDER_KEY, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("integration", id, PROVIDER_NAME)
            .after(&json!({"provider": PROVIDER_KEY, "is_active": false})),
    )?;
    Ok(id)
}

/// Old `SlackAttendanceConnector.save_config`.
pub fn save_config(tx: &Tx, payload: &Value) -> Result<bool> {
    let id = ensure_global(tx)?;
    let (_, _, config_text) = integration_row(tx)?.unwrap_or((id, false, "{}".to_owned()));
    let mut map: Map<String, Value> = match serde_json::from_str::<Value>(&config_text) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let body = payload.as_object();
    let bot_token = body
        .and_then(|m| m.get("bot_token"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !bot_token.is_empty() {
        map.insert("bot_token".to_owned(), Value::String(tx.seal(bot_token)?));
    }
    let signing = body
        .and_then(|m| m.get("signing_secret"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !signing.is_empty() {
        map.insert(
            "signing_secret".to_owned(),
            Value::String(tx.seal(signing)?),
        );
    }
    if let Some(m) = body
        && m.contains_key("attendance_channel_id")
    {
        let channel = m
            .get("attendance_channel_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if channel.is_empty() {
            map.insert("attendance_channel_id".to_owned(), Value::Null);
        } else {
            map.insert(
                "attendance_channel_id".to_owned(),
                Value::String(channel),
            );
        }
    }
    let has_token = map
        .get("bot_token")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    let has_secret = map
        .get("signing_secret")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    let active = has_token && has_secret;
    let config = Value::Object(map);
    tx.execute(
        "UPDATE integrations SET config = ?1, is_active = ?2, updated_at = ?3 WHERE id = ?4",
        params![config.to_string(), active, tx.now(), id],
    )?;
    tx.log(
        Change::updated("integration", id, PROVIDER_NAME)
            .before(&json!({"is_active": false}))
            .after(&json!({"is_active": active})),
    )?;
    Ok(active)
}

/// Old `verify_signature`: `v0=` + hex HMAC-SHA256 of `v0:{timestamp}:{raw body}`.
/// Refuses a missing header or secret and a timestamp more than five minutes from now.
pub fn verify_signature(
    secret: &str,
    signature: Option<&str>,
    timestamp: Option<&str>,
    raw_body: &[u8],
    now_unix: i64,
) -> bool {
    if secret.is_empty() {
        return false;
    }
    let (Some(signature), Some(timestamp)) = (signature, timestamp) else {
        return false;
    };
    let Ok(ts) = timestamp.trim().parse::<i64>() else {
        return false;
    };
    if (now_unix - ts).abs() > SLACK_REQUEST_MAX_AGE {
        return false;
    }
    let Some(given) = signature.trim().strip_prefix("v0=") else {
        return false;
    };
    let Some(bytes) = hex_decode(given) else {
        return false;
    };
    let mut mac = match Hmac::<Sha256>::new_from_slice(secret.as_bytes()) {
        Ok(m) => m,
        Err(_) => return false,
    };
    mac.update(format!("{SLACK_SIGNATURE_VERSION}:{}:", timestamp.trim()).as_bytes());
    mac.update(raw_body);
    let expected = mac.finalize().into_bytes();
    if bytes.len() != expected.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in expected.iter().zip(bytes.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let bytes = text.as_bytes();
    let value = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in bytes.chunks(2) {
        out.push((value(pair[0])? << 4) | value(pair[1])?);
    }
    Some(out)
}

fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

fn parse_form(bytes: &[u8]) -> HashMap<String, String> {
    let mut form = HashMap::new();
    for (key, value) in url::form_urlencoded::parse(bytes).into_owned() {
        form.entry(key).or_insert(value);
    }
    form
}

fn parse_payload(headers: &HeaderMap, bytes: &[u8]) -> Value {
    let is_json = header_text(headers, "content-type")
        .is_some_and(|t| t.to_ascii_lowercase().contains("json"));
    if is_json {
        if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
            return value;
        }
    }
    let form = parse_form(bytes);
    let mut map = Map::new();
    for (k, v) in form {
        map.insert(k, Value::String(v));
    }
    Value::Object(map)
}

fn ephemeral(text: impl Into<String>) -> Value {
    json!({"response_type": "ephemeral", "text": text.into()})
}

fn in_channel(text: impl Into<String>) -> Value {
    json!({"response_type": "in_channel", "text": text.into()})
}

fn format_time(at: twb_core::Instant, tz: twb_core::Tz) -> String {
    at.local(tz).format("%H:%M").to_string()
}

fn slack_url(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        "/api/integrations/slack/attendance".to_owned()
    } else {
        format!("{base}/api/integrations/slack/attendance")
    }
}

async fn fetch_slack_email(
    app: &App,
    bot_token: &str,
    slack_user_id: &str,
) -> Option<String> {
    if bot_token.is_empty() {
        return None;
    }
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("user", slack_user_id)
        .finish();
    let request = twb_core::http::Request::get(format!("{SLACK_USERS_INFO}?{query}"))
        .header("authorization", format!("Bearer {bot_token}"));
    let reply = app.send(request).await.ok()?;
    if reply.status != 200 {
        return None;
    }
    let data: Value = reply.json().ok()?;
    if data.get("ok").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let email = data
        .get("user")
        .and_then(|u| u.get("profile"))
        .and_then(|p| p.get("email"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|e| !e.is_empty())?;
    Some(email.to_owned())
}

/// Old `resolve_user`: by the saved Slack user id, else by the e-mail of the Slack profile.
pub async fn resolve_user(
    app: &App,
    bot_token: &str,
    slack_user_id: &str,
) -> Option<ResolvedUser> {
    let slack = slack_user_id.to_owned();
    if let Some(user) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id, username, full_name, timezone FROM users WHERE slack_user_id = ?1",
                [&slack],
                |x| {
                    Ok(ResolvedUser {
                        id: x.get(0)?,
                        username: x.get(1)?,
                        full_name: x.get(2)?,
                        timezone: x.get(3)?,
                    })
                },
            )
            .optional()?)
        })
        .await
        .ok()
        .flatten()
    {
        return Some(user);
    }
    let email = fetch_slack_email(app, bot_token, slack_user_id).await?;
    let slack_for_write = slack_user_id.to_owned();
    app.write(move |tx| {
        let found: Option<(i64, String, Option<String>, Option<String>)> = tx
            .query_row(
                "SELECT id, username, full_name, timezone FROM users
                 WHERE twb_lower(email) = twb_lower(?1) ORDER BY id LIMIT 1",
                [&email],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )
            .optional()?;
        let Some((id, username, full_name, timezone)) = found else {
            return Ok(None);
        };
        let taken: Option<i64> = tx
            .query_row(
                "SELECT id FROM users WHERE slack_user_id = ?1 AND id <> ?2",
                params![&slack_for_write, id],
                |x| x.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return Ok(None);
        }
        tx.execute(
            "UPDATE users SET slack_user_id = ?1 WHERE id = ?2",
            params![&slack_for_write, id],
        )?;
        Ok(Some(ResolvedUser {
            id,
            username,
            full_name,
            timezone,
        }))
    })
    .await
    .ok()
    .flatten()
}

async fn dispatch(app: &App, action: &str, user: ResolvedUser) -> Value {
    let uid = user.id;
    let display = user.display_name();
    let result: Result<String> = match action {
        "clock_in" => app
            .write(move |tx| {
                let (session, _period) = workday::start_workday(tx, uid, None, "slack", None)?;
                let tz = workday::user_zone(tx, uid)?;
                Ok(format_time(session.start_time, tz))
            })
            .await,
        "clock_out" => app
            .write(move |tx| {
                let session = workday::end_workday(tx, uid, None, None)?;
                let at = session.end_time.unwrap_or_else(|| tx.now());
                let tz = workday::user_zone(tx, uid)?;
                Ok(format_time(at, tz))
            })
            .await,
        "start_break" => app
            .write(move |tx| {
                let brk = workday::start_break(tx, uid, "rest", None)?;
                let tz = workday::user_zone(tx, uid)?;
                Ok(format_time(brk.start_time, tz))
            })
            .await,
        "end_break" => app
            .write(move |tx| {
                let brk = workday::end_break(tx, uid, None)?;
                let at = brk.end_time.unwrap_or_else(|| tx.now());
                let tz = workday::user_zone(tx, uid)?;
                Ok(format_time(at, tz))
            })
            .await,
        _ => return ephemeral("Unknown action."),
    };
    match result {
        Ok(time) => match action {
            "clock_in" => in_channel(format!(":white_check_mark: *{display}* clocked in at {time}")),
            "clock_out" => in_channel(format!(":door: *{display}* clocked out at {time}")),
            "start_break" => in_channel(format!(":coffee: *{display}* started a break at {time}")),
            "end_break" => in_channel(format!(":arrow_forward: *{display}* is back at {time}")),
            _ => ephemeral("Unknown action."),
        },
        Err(e) => ephemeral(e.message),
    }
}

/// Old `handle_slash_command`.
async fn handle_command(
    app: &App,
    cfg: &SlackConfig,
    form: &HashMap<String, String>,
) -> Value {
    if !cfg.is_active || cfg.bot_token.is_empty() {
        return ephemeral("Slack attendance integration is not configured.");
    }
    let channel_id = form.get("channel_id").map(|s| s.trim()).unwrap_or("");
    if let Some(allowed) = cfg.attendance_channel_id.as_deref()
        && !allowed.trim().is_empty()
        && !channel_id.is_empty()
        && channel_id != allowed.trim()
    {
        return ephemeral("This command can only be used in the configured attendance channel.");
    }
    let command = form
        .get("command")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let Some((_, action)) = ATTENDANCE_COMMANDS
        .iter()
        .find(|(name, _)| *name == command)
    else {
        return ephemeral("Unknown command. Available: `/in`, `/brb`, `/back`, `/out`.");
    };
    let slack_user_id = form.get("user_id").map(|s| s.trim()).unwrap_or("");
    if slack_user_id.is_empty() {
        return ephemeral("Missing Slack user ID.");
    }
    let Some(user) = resolve_user(app, &cfg.bot_token, slack_user_id).await else {
        return ephemeral(
            "Your Slack account is not linked to Time Will Bill. Add your Slack user ID in User Settings, or ensure your Slack profile email matches your Time Will Bill email.",
        );
    };
    dispatch(app, action, user).await
}

/// `POST /api/integrations/slack/attendance` (old `integrations_webhooks.slack_attendance`).
pub async fn webhook(
    c: Ctx,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    let signature = header_text(&headers, "x-slack-signature");
    let timestamp = header_text(&headers, "x-slack-request-timestamp");
    let now = c.read(|r| Ok(r.now().unix())).await?;
    let cfg = c.read(|r| load_config(r)).await?;
    let valid = match &cfg {
        Some(cfg) => verify_signature(
            &cfg.signing_secret,
            signature.as_deref(),
            timestamp.as_deref(),
            &body,
            now,
        ),
        None => false,
    };
    if !valid {
        return Ok((
            StatusCode::UNAUTHORIZED,
            Json(json!({"ok": false, "error": "Invalid signature"})),
        )
            .into_response());
    }
    let Some(cfg) = cfg else {
        return Ok((
            StatusCode::UNAUTHORIZED,
            Json(json!({"ok": false, "error": "Invalid signature"})),
        )
            .into_response());
    };
    let form = parse_form(&body);
    let reply = handle_command(&c.app, &cfg, &form).await;
    Ok(Json(reply).into_response())
}

/// `POST /api/integrations/slack-attendance/config` (old `slack_attendance_save_config`).
pub async fn save_config_route(c: Ctx, headers: HeaderMap, body: Bytes) -> Result<Json<Value>> {
    let _ = c.user()?;
    let payload = parse_payload(&headers, &body);
    let active = c.write(move |tx| save_config(tx, &payload)).await?;
    Ok(Json(json!({"ok": true, "is_active": active})))
}

async fn post_message(app: &App, bot_token: &str, channel: &str, text: &str) -> bool {
    if bot_token.is_empty() || channel.trim().is_empty() || text.trim().is_empty() {
        return false;
    }
    let request = twb_core::http::Request::post(SLACK_POST_MESSAGE)
        .header("authorization", format!("Bearer {bot_token}"));
    let request = match request.json(&json!({"channel": channel, "text": text})) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let Ok(reply) = app.send(request).await else {
        return false;
    };
    if reply.status != 200 {
        return false;
    }
    reply
        .json::<Value>()
        .ok()
        .and_then(|data| data.get("ok").and_then(Value::as_bool))
        .unwrap_or(false)
}

/// `POST /api/integrations/slack-attendance/test` (old `slack_attendance_test`).
pub async fn test_message(c: Ctx) -> Result<Response> {
    let _ = c.user()?;
    let cfg = c.read(|r| load_config(r)).await?;
    let Some(cfg) = cfg else {
        return Ok((
            StatusCode::NOT_FOUND,
            Json(json!({"ok": false, "error": "Integration not configured"})),
        )
            .into_response());
    };
    if !cfg.is_active || cfg.bot_token.is_empty() {
        return Ok(Json(json!({"ok": false, "error": "Integration not configured"})).into_response());
    }
    let Some(channel) = cfg.attendance_channel_id.as_deref() else {
        return Ok(
            Json(json!({"ok": false, "error": "Attendance channel ID is required for test messages"}))
                .into_response(),
        );
    };
    let ok = post_message(
        &c.app,
        &cfg.bot_token,
        channel,
        ":wave: Time Will Bill Slack attendance test message.",
    )
    .await;
    Ok(Json(json!({"ok": ok})).into_response())
}

/// `GET /api/integrations/slack-attendance/status` (old `slack_attendance_status`).
pub async fn status(c: Ctx) -> Result<Response> {
    let _ = c.user()?;
    let (cfg, base) = c
        .read(|r| {
            let cfg = load_config(r)?;
            let base: String = r.setting("app_base_url").unwrap_or_default();
            Ok((cfg, base))
        })
        .await?;
    let Some(cfg) = cfg else {
        return Ok(Json(json!({"ok": true, "connected": false})).into_response());
    };
    let connected =
        cfg.is_active && !cfg.bot_token.is_empty() && !cfg.signing_secret.is_empty();
    Ok(Json(SlackStatus {
        ok: true,
        connected,
        attendance_channel_id: cfg.attendance_channel_id,
        has_signing_secret: !cfg.signing_secret.is_empty(),
        attendance_url: slack_url(&base),
    })
    .into_response())
}

/// Slack `auth.test` as the old `test_connection` checked the token. Kept for the connector's
/// documented call; the old test button used `chat.postMessage`.
pub async fn auth_test(app: &App, bot_token: &str) -> Option<String> {
    if bot_token.is_empty() {
        return None;
    }
    let request = twb_core::http::Request::post(SLACK_AUTH_TEST)
        .header("authorization", format!("Bearer {bot_token}"));
    let reply = app.send(request).await.ok()?;
    let data: Value = reply.json().ok()?;
    if data.get("ok").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    Some(
        data.get("user")
            .and_then(Value::as_str)
            .unwrap_or("Unknown")
            .to_owned(),
    )
}

/// The old connector's `provider_name`.
pub fn provider_name() -> &'static str {
    PROVIDER_KEY
}

/// The old connector's e-mail lookup step, public for the tests.
pub async fn lookup_email(app: &App, bot_token: &str, slack_user_id: &str) -> Option<String> {
    fetch_slack_email(app, bot_token, slack_user_id).await
}

/// Deserialisation helper for the tests and the connector.
#[derive(Debug, Deserialize)]
pub struct SlashForm {
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub channel_id: Option<String>,
}
