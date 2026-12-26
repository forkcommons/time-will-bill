//! Outlook / Microsoft Graph email: the OAuth and message reading part of the old
//! `outlook_email.py` connector. CRM ingestion belongs to the CRM area, which is not built yet.

use std::collections::BTreeMap;

use serde::Serialize;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::Value;
use twb_core::{App, Error, Instant, Reader, Result, http};

use crate::net;
use crate::rules::OUTLOOK_EMAIL_SCOPES;

pub const AUTH_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
pub const TOKEN_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
pub const API_BASE: &str = "https://graph.microsoft.com/v1.0";

fn bad_reply(message: &str, code: &'static str) -> Error {
    Error::new(StatusCode::BAD_GATEWAY, code, message)
}

/// The OAuth app of Outlook email from the office settings.
pub fn creds(r: &Reader) -> Result<(String, String)> {
    let client_id: String = r.setting("outlook_email_client_id")?;
    let client_secret = r.secret_setting("outlook_email_client_secret")?;
    Ok((client_id.trim().to_owned(), client_secret))
}

/// The Microsoft identity platform authorization URL with PKCE (`S256`).
pub fn authorization_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    let query = net::form(&[
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", redirect_uri),
        ("response_mode", "query"),
        ("scope", &OUTLOOK_EMAIL_SCOPES.join(" ")),
        ("state", state),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
    ]);
    format!("{AUTH_URL}?{query}")
}

pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Instant,
}

pub async fn exchange_code(
    app: &App,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<Tokens> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("grant_type", "authorization_code"),
        ("code_verifier", code_verifier),
    ]);
    let request =
        http::Request::post(TOKEN_URL).body("application/x-www-form-urlencoded", body.into_bytes());
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            "Microsoft did not accept the sign-in. Try to connect again.",
            "outlook_email_token_failed",
        ));
    }
    let data: Value = reply.json()?;
    let access = net::json_text(&data, "access_token").ok_or_else(|| {
        bad_reply(
            "Microsoft did not send an access token. Try to connect again.",
            "outlook_email_token_failed",
        )
    })?;
    let seconds = data
        .get("expires_in")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(3600);
    Ok(Tokens {
        access_token: access,
        refresh_token: net::json_text(&data, "refresh_token"),
        expires_at: app.now().add_seconds(seconds.max(0)),
    })
}

pub async fn refresh(
    app: &App,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<(String, Option<String>, Instant)> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
    ]);
    let request =
        http::Request::post(TOKEN_URL).body("application/x-www-form-urlencoded", body.into_bytes());
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            "Microsoft did not renew the connection.",
            "outlook_email_refresh_failed",
        ));
    }
    let data: Value = reply.json()?;
    let access = net::json_text(&data, "access_token").ok_or_else(|| {
        bad_reply(
            "Microsoft did not send an access token.",
            "outlook_email_refresh_failed",
        )
    })?;
    let seconds = data
        .get("expires_in")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(3600);
    Ok((
        access,
        net::json_text(&data, "refresh_token"),
        app.now().add_seconds(seconds.max(0)),
    ))
}

pub async fn test_connection(app: &App, access_token: &str) -> Result<String> {
    let request = http::Request::get(format!("{API_BASE}/me"))
        .header("authorization", format!("Bearer {access_token}"));
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            &format!("Microsoft returned HTTP {}.", reply.status),
            "outlook_email_failed",
        ));
    }
    let data: Value = reply.json()?;
    let name = net::json_text(&data, "mail")
        .or_else(|| net::json_text(&data, "userPrincipalName"))
        .unwrap_or_else(|| "unknown".to_owned());
    Ok(format!("Outlook OK ({name})"))
}

#[derive(Debug, Clone, Serialize)]
pub struct Message {
    pub id: String,
    pub from: String,
    pub to: Vec<String>,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub body_text: Option<String>,
    pub sent_at: Option<Instant>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Thread {
    pub id: String,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub participants: Vec<String>,
    pub messages: Vec<Message>,
}

/// The recent mails grouped by conversation, as the old `list_recent_threads` did.
pub async fn list_recent_threads(
    app: &App,
    access_token: &str,
    max_results: usize,
) -> Result<Vec<Thread>> {
    let query = net::form(&[
        ("$top", &max_results.max(1).to_string()),
        ("$orderby", "receivedDateTime desc"),
        (
            "$select",
            "id,conversationId,subject,bodyPreview,from,toRecipients,receivedDateTime,body",
        ),
    ]);
    let request = http::Request::get(format!("{API_BASE}/me/messages?{query}"))
        .header("authorization", format!("Bearer {access_token}"));
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            &format!("Microsoft returned HTTP {}.", reply.status),
            "outlook_email_failed",
        ));
    }
    let data: Value = reply.json()?;
    let messages = data
        .get("value")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut by_conversation: BTreeMap<String, Thread> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for msg in messages {
        let id = net::json_text(&msg, "id").unwrap_or_default();
        let conversation = net::json_text(&msg, "conversationId").unwrap_or_else(|| id.clone());
        let from = msg
            .get("from")
            .and_then(|f| f.get("emailAddress"))
            .and_then(|a| net::json_text(a, "address"))
            .unwrap_or_default();
        let to: Vec<String> = msg
            .get("toRecipients")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|r| {
                        r.get("emailAddress")
                            .and_then(|a| net::json_text(a, "address"))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let body = msg.get("body").cloned().unwrap_or(Value::Null);
        let body_text = (body.get("contentType").and_then(Value::as_str) == Some("text"))
            .then(|| net::json_text(&body, "content"))
            .flatten();
        let sent_at = net::json_text(&msg, "receivedDateTime")
            .and_then(|t| crate::rules::parse_instant(&t, None));
        let entry = Message {
            id,
            from: from.clone(),
            to: to.clone(),
            subject: net::json_text(&msg, "subject"),
            snippet: net::json_text(&msg, "bodyPreview"),
            body_text,
            sent_at,
        };
        if !by_conversation.contains_key(&conversation) {
            order.push(conversation.clone());
            by_conversation.insert(
                conversation.clone(),
                Thread {
                    id: conversation.clone(),
                    subject: entry.subject.clone(),
                    snippet: entry.snippet.clone(),
                    participants: Vec::new(),
                    messages: Vec::new(),
                },
            );
        }
        if let Some(thread) = by_conversation.get_mut(&conversation) {
            if !from.is_empty() && !thread.participants.contains(&from) {
                thread.participants.push(from);
            }
            for addr in to {
                if !addr.is_empty() && !thread.participants.contains(&addr) {
                    thread.participants.push(addr);
                }
            }
            thread.messages.push(entry);
        }
    }
    Ok(order
        .into_iter()
        .filter_map(|id| by_conversation.remove(&id))
        .collect())
}
