//! Slack notification connector (`slack_connector`): bot token, signing secret, `/tt` slash
//! commands, timer notifications and daily summaries.
//! Old code: `app/integrations/slack_connector.py`, the Slack routes of
//! `app/routes/integrations_webhooks.py` and `post_slack_daily_summaries`.

use crate::providers;
use std::collections::HashMap;

use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use twb_core::http;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Error, Event, Reader, Result, Tx, User};

use crate::store::{self, Integration};

pub const PROVIDER_KEY: &str = "slack_connector";
pub const SLACK_POST_MESSAGE: &str = "https://slack.com/api/chat.postMessage";
const SIGNATURE_VERSION: &str = "v0";
const MAX_AGE_SECONDS: i64 = 300;

type HmacSha256 = Hmac<Sha256>;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hmac_hex(secret: &str, data: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    mac.update(data);
    hex(&mac.finalize().into_bytes())
}

pub fn constant_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn parse_form(body: &[u8]) -> HashMap<String, String> {
    url::form_urlencoded::parse(body)
        .into_owned()
        .collect::<HashMap<String, String>>()
}

pub fn bot_token(integration: &Integration) -> Result<String> {
    Ok(integration
        .config
        .get("bot_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned())
}

pub fn signing_secret(integration: &Integration) -> String {
    integration
        .config
        .get("signing_secret")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn active_config(r: &Reader) -> Result<Vec<Integration>> {
    let ids: Vec<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM integrations WHERE provider = ?1 AND is_active = 1 ORDER BY id",
        )?;
        let rows = q.query_map([PROVIDER_KEY], |x| x.get::<_, i64>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(found) = store::find_opened(r, id)? {
            out.push(found);
        }
    }
    Ok(out)
}

pub fn verify_signature(
    integration: &Integration,
    signature: Option<&str>,
    timestamp: Option<&str>,
    raw_body: &[u8],
    now_unix: i64,
) -> bool {
    let secret = signing_secret(integration);
    let (Some(signature), Some(timestamp)) = (signature, timestamp) else {
        return false;
    };
    if secret.is_empty() || signature.is_empty() {
        return false;
    }
    let Ok(ts) = timestamp.parse::<i64>() else {
        return false;
    };
    if (now_unix - ts).abs() > MAX_AGE_SECONDS {
        return false;
    }
    let mut base = format!("{SIGNATURE_VERSION}:{timestamp}:").into_bytes();
    base.extend_from_slice(raw_body);
    let expected = format!("{SIGNATURE_VERSION}={}", hmac_hex(&secret, &base));
    constant_eq(&expected, signature.trim())
}

/// Saves the config of the Slack bot connector from a JSON body.
pub fn save_config(tx: &Tx, integration: &Integration, payload: &Value) -> Result<Integration> {
    let mut cfg = integration.config.clone();
    if !cfg.is_object() {
        cfg = json!({});
    }
    let map = cfg.as_object_mut().expect("object");
    let non_empty = |key: &str| -> Option<String> {
        payload
            .get(key)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    };
    if let Some(token) = non_empty("bot_token") {
        map.insert("bot_token".to_owned(), Value::String(token));
    }
    if let Some(secret) = non_empty("signing_secret") {
        map.insert("signing_secret".to_owned(), Value::String(secret));
    }
    for key in ["channel_id", "daily_summary_time", "linked_slack_user_id"] {
        if let Some(value) = payload.get(key) {
            let text = value
                .as_str()
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();
            map.insert(
                key.to_owned(),
                if text.is_empty() {
                    Value::Null
                } else {
                    Value::String(text)
                },
            );
        }
    }
    for key in ["notify_on_start", "notify_on_stop", "daily_summary"] {
        if let Some(value) = payload.get(key) {
            map.insert(
                key.to_owned(),
                Value::Bool(value.as_bool().unwrap_or(false)),
            );
        }
    }
    let time_ok = map
        .get("daily_summary_time")
        .and_then(Value::as_str)
        .map(|t| {
            let mut parts = t.split(':');
            let hh = parts.next().and_then(|p| p.parse::<i64>().ok());
            let mm = parts.next().and_then(|p| p.parse::<i64>().ok());
            parts.next().is_none() && matches!((hh, mm), (Some(h), Some(m)) if (0..=23).contains(&h) && (0..=59).contains(&m))
        })
        .unwrap_or(false);
    if !time_ok {
        map.insert(
            "daily_summary_time".to_owned(),
            Value::String("18:00".to_owned()),
        );
    }
    let active = map
        .get("bot_token")
        .and_then(Value::as_str)
        .map(|t| !t.is_empty())
        .unwrap_or(false);
    store::save_config(tx, integration.id, &cfg)?;
    tx.execute(
        "UPDATE integrations SET is_active = ?2, updated_at = ?3 WHERE id = ?1",
        params![integration.id, active, tx.now()],
    )?;
    let updated = store::find_opened(tx, integration.id)?
        .ok_or_else(|| Error::not_found("Integration not found"))?;
    Ok(updated)
}

pub async fn status(app: &App, integration: &Integration) -> Value {
    let cfg = &integration.config;
    let has_token = cfg
        .get("bot_token")
        .and_then(Value::as_str)
        .map(|t| !t.is_empty())
        .unwrap_or(false);
    let base = crate::providers::app_base(app).await;
    json!({
        "ok": true,
        "connected": has_token && integration.is_active,
        "channel_id": cfg.get("channel_id").cloned().unwrap_or(Value::Null),
        "notify_on_start": cfg.get("notify_on_start").and_then(Value::as_bool).unwrap_or(false),
        "notify_on_stop": cfg.get("notify_on_stop").and_then(Value::as_bool).unwrap_or(false),
        "daily_summary": cfg.get("daily_summary").and_then(Value::as_bool).unwrap_or(false),
        "daily_summary_time": cfg.get("daily_summary_time").and_then(Value::as_str).unwrap_or("18:00"),
        "linked_slack_user_id": cfg.get("linked_slack_user_id").cloned().unwrap_or(Value::Null),
        "has_signing_secret": !signing_secret(integration).is_empty(),
        "events_url": format!("{base}/api/integrations/slack/events"),
    })
}

pub async fn post_message(
    app: &App,
    integration: &Integration,
    channel: &str,
    text: &str,
) -> Result<bool> {
    let token = bot_token(integration)?;
    if token.is_empty() || channel.is_empty() || text.is_empty() {
        return Ok(false);
    }
    let body = json!({"channel": channel, "text": text});
    let req = http::Request::post(SLACK_POST_MESSAGE)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json; charset=utf-8")
        .json(&body)?;
    let reply = providers::send(app, req).await?;
    if reply.status != 200 {
        return Ok(false);
    }
    let data: Value = reply.json().unwrap_or(Value::Null);
    Ok(data.get("ok").and_then(Value::as_bool) == Some(true))
}

pub async fn send_test_message(app: &App, integration: &Integration) -> Value {
    if integration
        .config
        .get("bot_token")
        .and_then(Value::as_str)
        .map(|t| t.is_empty())
        .unwrap_or(true)
        || !integration.is_active
    {
        return json!({"ok": false, "error": "Integration not configured"});
    }
    let channel = integration
        .config
        .get("channel_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let ok = post_message(
        app,
        integration,
        &channel,
        ":wave: Time Will Bill test message.",
    )
    .await
    .unwrap_or(false);
    json!({"ok": ok})
}

fn ephemeral(text: &str) -> (u16, Value) {
    (200, json!({"response_type": "ephemeral", "text": text}))
}

/// The reply of `/tt ...` (old `handle_slash_command`).
pub async fn handle_slash_command(
    app: &App,
    integration: &Integration,
    form: &HashMap<String, String>,
) -> (u16, Value) {
    let slack_user_id = form.get("user_id").map(|s| s.trim()).unwrap_or("");
    let linked = integration
        .config
        .get("linked_slack_user_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !linked.is_empty() && !slack_user_id.is_empty() && slack_user_id != linked {
        return ephemeral("This Slack user is not linked to your Time Will Bill account.");
    }
    let Some(owner_id) = integration.user_id else {
        return ephemeral("No Time Will Bill user is linked to this integration.");
    };
    let owner = match app.read(move |r| User::load(r, owner_id)).await {
        Ok(Some(u)) => u,
        _ => return ephemeral("No Time Will Bill user is linked to this integration."),
    };
    let text = form.get("text").map(String::as_str).unwrap_or("");
    let reply = crate::chatcmd::handle_timer_command(app, &owner, text).await;
    let reply = if reply.starts_with("Timer started") {
        format!(":stopwatch: {reply}")
    } else if reply.starts_with("Timer stopped") {
        format!(":white_check_mark: {reply}")
    } else if reply.starts_with("Active timer") {
        format!(":hourglass_flowing_sand: {reply}")
    } else if reply.starts_with("Today:") {
        format!(":bar_chart: {reply}")
    } else if reply.starts_with("Usage:") {
        "Usage: `/tt start <project name or ID>`".to_owned()
    } else {
        reply
    };
    ephemeral(&reply)
}

/// The route `POST /api/integrations/slack/events` (old `slack_events`).
pub async fn handle_events(
    app: &App,
    raw_body: &[u8],
    content_type: &str,
    signature: Option<&str>,
    timestamp: Option<&str>,
) -> (u16, Value) {
    let now_unix = app.now().unix();
    let integrations = match app.read(active_config).await {
        Ok(v) => v,
        Err(e) => return (500, json!({"ok": false, "error": e.message})),
    };
    let matched = integrations
        .into_iter()
        .find(|i| verify_signature(i, signature, timestamp, raw_body, now_unix));
    let Some(integration) = matched else {
        return (401, json!({"ok": false, "error": "Invalid signature"}));
    };
    let trimmed = raw_body
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| raw_body[i])
        .unwrap_or(0);
    let is_json = content_type.to_ascii_lowercase().contains("json") || trimmed == b'{';
    if is_json {
        let payload: Value = serde_json::from_slice(raw_body).unwrap_or_else(|_| json!({}));
        if payload.get("type").and_then(Value::as_str) == Some("url_verification")
            && let Some(challenge) = payload.get("challenge").and_then(Value::as_str)
        {
            return (200, json!({"challenge": challenge}));
        }
        return (200, json!({"ok": true}));
    }
    let form = parse_form(raw_body);
    let (status, body) = handle_slash_command(app, &integration, &form).await;
    (status, body)
}

/// Timer started/stopped notifications (old `SlackConnector.notify_for_user`), through events.
pub async fn on_event(app: App, event: Event) -> Result<()> {
    let (flag_key, kind) = match event.name.as_str() {
        "time_entry.started" => ("notify_on_start", "start"),
        "time_entry.stopped" => ("notify_on_stop", "stop"),
        _ => return Ok(()),
    };
    let Some(user_id) = event.payload.get("user_id").and_then(Value::as_i64) else {
        return Ok(());
    };
    let integration = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id FROM integrations WHERE provider = ?1 AND user_id = ?2 AND is_active = 1 ORDER BY id LIMIT 1",
            )?;
            let id: Option<i64> = q
                .query_row(params![PROVIDER_KEY, user_id], |x| x.get(0))
                .optional()?;
            match id {
                Some(id) => store::find_opened(r, id),
                None => Ok(None),
            }
        })
        .await?;
    let Some(integration) = integration else {
        return Ok(());
    };
    if !integration
        .config
        .get(flag_key)
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Ok(());
    }
    let channel = integration
        .config
        .get("channel_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if channel.is_empty() {
        return Ok(());
    }
    let user = app.read(move |r| User::load(r, user_id)).await?;
    let name = user
        .as_ref()
        .map(|u| u.display_name().to_owned())
        .unwrap_or_else(|| "Someone".to_owned());
    let text = if kind == "start" {
        let project = event
            .payload
            .get("project_name")
            .and_then(Value::as_str)
            .unwrap_or("—");
        let zone = app.read(|r| r.office_zone()).await?;
        let at = event.at.local(zone).format("%H:%M").to_string();
        format!(":stopwatch: *{name}* started a timer\n*Project:* {project}\n*Started at:* {at}")
    } else {
        let project: String = {
            let id = event.payload.get("project_id").and_then(Value::as_i64);
            app.read(move |r| {
                Ok(match id {
                    Some(pid) => r
                        .query_row("SELECT name FROM projects WHERE id = ?1", [pid], |x| {
                            x.get::<_, String>(0)
                        })
                        .optional()?
                        .unwrap_or_else(|| "—".to_owned()),
                    None => "—".to_owned(),
                })
            })
            .await?
        };
        let duration = event
            .payload
            .get("duration")
            .and_then(Value::as_str)
            .unwrap_or("—");
        format!(
            ":white_check_mark: *{name}* stopped a timer\n*Project:* {project}\n*Duration:* {duration}"
        )
    };
    let _ = post_message(&app, &integration, &channel, &text).await;
    Ok(())
}

/// The job `post_slack_daily_summaries` (old interval 30 minutes).
pub async fn post_daily_summaries(app: App) -> Result<()> {
    let integrations = app.read(active_config).await?;
    for integration in integrations {
        if !integration
            .config
            .get("daily_summary")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let target = integration
            .config
            .get("daily_summary_time")
            .and_then(Value::as_str)
            .unwrap_or("18:00");
        let (target_hour, target_minute) = target
            .split_once(':')
            .and_then(|(h, m)| Some((h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)))
            .unwrap_or((18, 0));
        let Some(user_id) = integration.user_id else {
            continue;
        };
        let user = match app.read(move |r| User::load(r, user_id)).await? {
            Some(u) => u,
            None => continue,
        };
        let local_now = app.app_zone_local(&user).await;
        let slot = (local_now.hour() as i64 - target_hour) * 60
            + (local_now.minute() as i64 - target_minute);
        if !(0..30).contains(&slot) {
            continue;
        }
        let today = app
            .read({
                let user = user.clone();
                move |r| r.today_for(&user)
            })
            .await?;
        let (seconds, projects): (i64, i64) = app
            .read({
                let user_id = user.id;
                move |r| {
                    let mut q = r.prepare(
                        "SELECT coalesce(sum(duration_seconds), 0), count(DISTINCT project_id)
                         FROM time_entries WHERE user_id = ?1 AND work_date = ?2 AND end_time IS NOT NULL",
                    )?;
                    Ok(q.query_row(params![user_id, today], |x| {
                        Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
                    })
                    .optional()?
                    .unwrap_or((0, 0)))
                }
            })
            .await?;
        let hours = twb_core::Dec4::hours_from_seconds(seconds)
            .map(|h| h.round_to(2).unwrap_or(h).to_string())
            .unwrap_or_else(|_| "0".to_owned());
        let today_text = today.to_string();
        if integration
            .config
            .get("last_daily_summary_date")
            .and_then(Value::as_str)
            == Some(today_text.as_str())
        {
            continue;
        }
        let text = format!(
            ":bar_chart: *Daily summary for {}*\n*Hours logged:* {}h across {} projects\nHave a great evening!",
            user.display_name(),
            hours,
            projects
        );
        let channel = integration
            .config
            .get("channel_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if post_message(&app, &integration, &channel, &text)
            .await
            .unwrap_or(false)
        {
            let id = integration.id;
            let _ = app
                .write(move |tx| {
                    let Some(current) = store::find_opened(tx, id)? else {
                        return Ok(());
                    };
                    let mut cfg = current.config.clone();
                    if let Some(map) = cfg.as_object_mut() {
                        map.insert(
                            "last_daily_summary_date".to_owned(),
                            Value::String(today_text.clone()),
                        );
                    }
                    store::save_config(tx, id, &cfg)
                })
                .await;
        }
    }
    Ok(())
}

trait LocalNow {
    async fn app_zone_local(&self, user: &User) -> chrono::NaiveDateTime;
}

impl LocalNow for App {
    async fn app_zone_local(&self, user: &User) -> chrono::NaiveDateTime {
        let now = self.now();
        let tz = self
            .read({
                let user = user.clone();
                move |r| r.zone_of(&user)
            })
            .await
            .unwrap_or(chrono_tz::UTC);
        now.local(tz)
    }
}

use chrono::Timelike;
