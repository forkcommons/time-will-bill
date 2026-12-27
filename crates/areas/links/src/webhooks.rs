//! Incoming webhooks that are not the GitHub PAT or Slack bot routes: the generic
//! `/api/v1/integrations/{provider}/webhook` door, Jira deliveries and the Microsoft Teams bot.
//! Old code: `app/routes/integrations.py` (`integration_webhook`), `app/integrations/jira.py`,
//! `app/integrations/github.py`, `app/integrations/microsoft_teams.py`, `app/routes/integrations_webhooks.py`
//! (`teams_bot_messages`).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use regex::Regex;
use serde_json::{Value, json};
use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Result, User};

use crate::github::axum_headers::Headers;
use crate::store::{self, Integration};

fn jira_issue_key_ok(key: &str) -> bool {
    let mut parts = key.splitn(2, '-');
    let (Some(project), Some(number)) = (parts.next(), parts.next()) else {
        return false;
    };
    !project.is_empty()
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
        && project
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn active_integrations(r: &twb_core::Reader, provider: &str) -> Result<Vec<Integration>> {
    let ids: Vec<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM integrations WHERE provider = ?1 AND is_active = 1 ORDER BY id",
        )?;
        let rows = q.query_map([provider], |x| x.get::<_, i64>(0))?;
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

async fn handle_one(
    app: &App,
    integration: &Integration,
    provider: &str,
    payload: &Value,
    headers: &Headers,
    raw_body: &[u8],
) -> (bool, String) {
    match provider {
        "github" => {
            let secret = integration
                .config
                .get("webhook_secret")
                .and_then(Value::as_str)
                .unwrap_or("");
            let signature = headers.get("x-hub-signature-256").unwrap_or("");
            if signature.is_empty() {
                return (
                    false,
                    "Webhook signature required; configure webhook_secret on GitHub and in Time Will Bill."
                        .to_owned(),
                );
            }
            if secret.is_empty() {
                return (false, "Webhook secret not configured".to_owned());
            }
            if !signature.starts_with("sha256=") {
                return (false, "Invalid webhook signature format".to_owned());
            }
            let expected = crate::slack::hmac_hex(secret, raw_body);
            if !crate::slack::constant_eq(&expected, signature[7..].trim()) {
                return (false, "Webhook signature verification failed".to_owned());
            }
            let event = headers.get("x-github-event").unwrap_or("");
            let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
            let message = if event == "issues" {
                let number = payload
                    .pointer("/issue/number")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let repo = payload
                    .pointer("/repository/full_name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                format!("Webhook received for issue #{number} in {repo}")
            } else if event == "pull_request" {
                let number = payload
                    .pointer("/pull_request/number")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let repo = payload
                    .pointer("/repository/full_name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                format!("Webhook received for PR #{number} in {repo}")
            } else {
                format!("Webhook processed: {event}")
            };
            let _ = action;
            (true, message)
        }
        "jira" => {
            if !payload.is_object() {
                return (false, "Invalid webhook payload".to_owned());
            }
            // An unsigned webhook is never trusted, also when no secret was configured yet.
            let secret = integration
                .config
                .get("webhook_secret")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if secret.is_empty() {
                return (false, "Webhook secret not configured".to_owned());
            }
            let signature = headers
                .get("x-hub-signature-256")
                .or_else(|| headers.get("x-atlassian-webhook-signature"))
                .or_else(|| headers.get("x-hub-signature"))
                .unwrap_or("")
                .trim();
            if signature.is_empty() {
                return (false, "Webhook signature required".to_owned());
            }
            let hash = if let Some(rest) = signature.strip_prefix("sha256=") {
                rest
            } else if let Some((_, rest)) = signature.split_once('=') {
                rest.trim()
            } else {
                signature
            };
            let expected = crate::slack::hmac_hex(secret, raw_body);
            if !crate::slack::constant_eq(&expected, hash) {
                return (false, "Webhook signature verification failed".to_owned());
            }
            let event = payload
                .get("webhookEvent")
                .and_then(Value::as_str)
                .unwrap_or("");
            let issue_key = payload
                .pointer("/issue/key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            if issue_key.is_empty() {
                return (false, "No issue key in webhook payload".to_owned());
            }
            if !jira_issue_key_ok(&issue_key) {
                return (
                    false,
                    "Invalid issue key format in webhook payload".to_owned(),
                );
            }
            if event != "jira:issue_updated" && event != "jira:issue_created" {
                return (
                    true,
                    format!(
                        "Event ignored: {}",
                        if event.is_empty() { "unknown" } else { event }
                    ),
                );
            }
            let auto = integration
                .config
                .get("auto_sync")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !auto {
                return (true, format!("Webhook received for issue {issue_key}"));
            }
            match crate::sync::jira_sync_issue(app, integration, &issue_key).await {
                Ok(()) => (true, format!("Synced issue {issue_key}")),
                Err(e) => (false, e.message),
            }
        }
        "slack" => {
            if payload.get("type").and_then(Value::as_str) == Some("url_verification") {
                return (
                    true,
                    payload
                        .get("challenge")
                        .and_then(Value::as_str)
                        .unwrap_or("URL verification")
                        .to_owned(),
                );
            }
            (true, "Webhook processed".to_owned())
        }
        _ => (
            false,
            "Webhook handling not implemented for this connector".to_owned(),
        ),
    }
}

/// `POST /api/v1/integrations/{provider}/webhook` (old `integration_webhook`).
pub async fn generic_webhook(
    app: &App,
    provider: &str,
    payload: &Value,
    headers: &Headers,
    raw_body: &[u8],
) -> (u16, Value) {
    if crate::providers::summary(provider).is_none()
        && !matches!(provider, "google_calendar" | "outlook_calendar")
    {
        return (404, json!({"error": "Unknown provider"}));
    }
    let integrations = match app
        .read({
            let provider = provider.to_owned();
            move |r| active_integrations(r, &provider)
        })
        .await
    {
        Ok(v) => v,
        Err(e) => return (500, json!({"error": e.message})),
    };
    if integrations.is_empty() {
        return (404, json!({"error": "No active integration found"}));
    }
    let mut results = Vec::new();
    for integration in &integrations {
        let (success, message) =
            handle_one(app, integration, provider, payload, headers, raw_body).await;
        let event_type = payload
            .get("event_type")
            .or_else(|| payload.get("webhookEvent"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        if success {
            let id = integration.id;
            let provider_c = provider.to_owned();
            let message_c = message.clone();
            let _ = app
                .write(move |tx| {
                    store::log_event(
                        tx,
                        id,
                        "webhook_received",
                        true,
                        Some(&message_c),
                        json!({"provider": provider_c, "event_type": event_type}),
                    )?;
                    Ok(())
                })
                .await;
        }
        results.push(
            json!({"integration_id": integration.id, "success": success, "message": message}),
        );
    }
    let any = results
        .iter()
        .any(|r| r.get("success").and_then(Value::as_bool) == Some(true));
    (
        if any { 200 } else { 500 },
        json!({"success": any, "results": results}),
    )
}

// ---------------------------------------------------------------------------- Microsoft Teams bot

fn bot_hits() -> &'static Mutex<HashMap<String, Vec<i64>>> {
    static HITS: OnceLock<Mutex<HashMap<String, Vec<i64>>>> = OnceLock::new();
    HITS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn rate_limited(conversation_id: &str, now: i64) -> bool {
    let mut map = bot_hits().lock().unwrap_or_else(|e| e.into_inner());
    let bucket = map.entry(conversation_id.to_owned()).or_default();
    bucket.retain(|t| now - *t <= 60);
    if bucket.len() >= 20 {
        return true;
    }
    bucket.push(now);
    false
}

async fn resolve_teams_user(app: &App, activity: &Value) -> Option<User> {
    let from = activity
        .get("from")
        .or_else(|| activity.get("from_property"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut email = from
        .get("email")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            from.get("userPrincipalName")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| {
            from.pointer("/properties/email")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    if email.is_none() {
        for key in ["recipient", "conversation"] {
            if let Some(found) = activity
                .pointer(&format!("/{key}/email"))
                .and_then(Value::as_str)
            {
                email = Some(found.to_owned());
                break;
            }
        }
    }
    if let Some(email) = email.map(|e| e.trim().to_ascii_lowercase()) {
        let found: Option<Option<User>> = app
            .read(move |r| {
                let mut q = r.prepare("SELECT id, email FROM users WHERE email IS NOT NULL AND email <> '' ORDER BY id")?;
                let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
                for row in rows {
                    let (id, mail) = row?;
                    if mail.trim().to_ascii_lowercase() == email {
                        return Ok(Some(User::load(r, id)?));
                    }
                }
                Ok(None)
            })
            .await
            .ok()
            .flatten();
        if let Some(Some(user)) = found {
            return Some(user);
        }
    }
    let aad = from
        .get("aadObjectId")
        .and_then(Value::as_str)
        .or_else(|| from.get("id").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_owned();
    if !aad.is_empty() {
        let integration = app
            .read(active_integrations_for("microsoft_teams"))
            .await
            .ok()
            .flatten();
        if let Some(integration) = integration {
            let linked = integration
                .config
                .get("linked_teams_user_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if linked == aad
                && let Some(owner_id) = integration.user_id
            {
                return app
                    .read(move |r| User::load(r, owner_id))
                    .await
                    .ok()
                    .flatten();
            }
        }
    }
    None
}

fn active_integrations_for(
    provider: &str,
) -> impl FnOnce(&twb_core::Reader) -> Result<Option<Integration>> + Send + 'static {
    let provider = provider.to_owned();
    move |r| {
        let id: Option<i64> = r
            .query_row(
                "SELECT id FROM integrations WHERE provider = ?1 AND is_active = 1 ORDER BY id LIMIT 1",
                [&provider],
                |x| x.get(0),
            )
            .optional()?;
        match id {
            Some(id) => store::find_opened(r, id),
            None => Ok(None),
        }
    }
}

fn adaptive_card(text: &str) -> Value {
    json!([{
        "contentType": "application/vnd.microsoft.card.adaptive",
        "content": {
            "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
            "type": "AdaptiveCard",
            "version": "1.4",
            "body": [{"type": "TextBlock", "text": text, "wrap": true}]
        }
    }])
}

/// `POST /api/integrations/teams/bot/messages` (old `teams_bot_messages` / `handle_bot_command`).
pub async fn teams_bot(app: &App, activity: &Value, auth_header: Option<&str>) -> (u16, Value) {
    let audience: String = app
        .read(|r| r.setting::<String>("microsoft_teams_client_id"))
        .await
        .unwrap_or_default();
    if let Err(reason) = crate::teams_auth::verify(app, auth_header, activity, &audience).await {
        tracing::warn!("Microsoft Teams bot request refused: {reason}");
        return (401, json!({"type": "message", "text": "Unauthorized"}));
    }
    if !activity.is_object() {
        return (400, json!({"type": "message", "text": "Invalid activity"}));
    }
    let activity_type = activity
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("message")
        .to_ascii_lowercase();
    if activity_type != "message" {
        return (200, json!({}));
    }
    let conversation_id = activity
        .pointer("/conversation/id")
        .and_then(Value::as_str)
        .or_else(|| activity.get("id").and_then(Value::as_str))
        .unwrap_or("unknown")
        .to_owned();
    if rate_limited(&conversation_id, app.now().unix()) {
        return (
            429,
            json!({"type": "message", "text": "Too many commands. Please wait a minute and try again."}),
        );
    }
    let mut text = activity
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if let Ok(at) = Regex::new(r"(?i)<at>[^<]*</at>") {
        text = at.replace_all(&text, "").trim().to_owned();
    }
    if text.to_ascii_lowercase().starts_with("/tt") {
        text = text[3..].trim().to_owned();
    }
    let Some(user) = resolve_teams_user(app, activity).await else {
        return (
            200,
            json!({
                "type": "message",
                "text": "No Time Will Bill user matched your Teams identity. Link your email in Time Will Bill settings."
            }),
        );
    };
    let reply = crate::chatcmd::handle_timer_command(app, &user, &text).await;
    (
        200,
        json!({
            "type": "message",
            "text": reply,
            "attachments": adaptive_card(&reply),
        }),
    )
}
