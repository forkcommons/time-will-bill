//! Small helpers for the calls to calendar servers: form and query encoding, basic auth, one found event
//! and one event to write.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use twb_core::{App, Date, Instant, Result, http};

/// One meeting as a provider found it.
#[derive(Debug, Clone)]
pub struct FetchedEvent {
    pub external_id: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: Instant,
    pub end: Instant,
    pub all_day: bool,
}

/// What one fetch found: events to propose, events that were removed or cancelled, and the cursor
/// for the next fetch (`nextSyncToken` of Google, `@odata.deltaLink` of Graph).
#[derive(Debug, Clone, Default)]
pub struct FetchResult {
    pub events: Vec<FetchedEvent>,
    pub deleted_ids: Vec<String>,
    pub next_token: Option<String>,
    /// The answer covers the whole time window, so a pending proposal that is not here is gone.
    pub full: bool,
}

impl FetchResult {
    pub fn full(events: Vec<FetchedEvent>) -> FetchResult {
        FetchResult {
            events,
            deleted_ids: Vec::new(),
            next_token: None,
            full: true,
        }
    }
}

/// The PKCE `code_challenge` of a verifier: base64url(sha256(verifier)) without padding (`S256`).
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Sends a request and tries again on 429 and 5xx, as the Google and Microsoft docs ask. The wait
/// comes from `Retry-After` when the server sends it, at most 2 seconds in this program.
pub async fn send_with_retry<F>(app: &App, mut build: F) -> Result<http::Reply>
where
    F: FnMut() -> http::Request,
{
    let mut tries = 0u32;
    loop {
        let reply = app.send(build()).await?;
        let retry = reply.status == 429 || (500..600).contains(&reply.status);
        if !retry || tries >= 2 {
            return Ok(reply);
        }
        let wait = reply
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
            .and_then(|(_, v)| v.trim().parse::<u64>().ok())
            .unwrap_or(1)
            .min(2);
        if wait > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        }
        tries += 1;
    }
}

/// Whether an OAuth error reply means the user took the permission back (the refresh token is dead).
pub fn is_revoked_body(text: &str) -> bool {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    let error = data
        .get("error")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if error == "invalid_grant" {
        return true;
    }
    // Microsoft puts the detailed code inside error_description or error_codes.
    let codes = data
        .get("error_codes")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    if let Some(list) = codes.as_array() {
        for code in list {
            if matches!(
                code.as_i64(),
                Some(70000 | 70008 | 700082 | 50173 | 50199 | 50133)
            ) {
                return true;
            }
        }
    }
    let text = data
        .get("error_description")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    text.contains("AADSTS70000")
        || text.contains("AADSTS70008")
        || text.contains("AADSTS700082")
        || text.contains("AADSTS50173")
        || text.contains("AADSTS50199")
        || text.contains("AADSTS50133")
        || text.contains("invalid_grant")
}

/// One event the program writes to a calendar.
#[derive(Debug, Clone)]
pub struct OutboundEvent {
    pub kind: &'static str,
    pub local_id: i64,
    /// The iCalendar UID (CalDAV).
    pub uid: String,
    pub title: String,
    pub description: String,
    pub start: Instant,
    pub end: Instant,
    /// First day and the day after the last for an all-day event.
    pub all_day: Option<(Date, Date)>,
    pub billable: Option<bool>,
    pub created: Instant,
    pub updated: Instant,
}

/// `application/x-www-form-urlencoded` body or query.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Percent-encoding for one query value or path part (spaces become `%20`).
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        let b = *byte;
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn path_part(text: &str) -> String {
    encode(text).replace("%40", "@")
}

pub fn basic_auth(username: &str, password: &str) -> String {
    format!(
        "Basic {}",
        STANDARD.encode(format!("{username}:{password}").as_bytes())
    )
}

pub fn json_text(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn json_i64(value: &serde_json::Value, key: &str) -> Option<i64> {
    value.get(key).and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
    })
}

/// The moment at 00:00 UTC of a date (used for all-day events in providers that only know instants).
pub fn date_start_utc(date: Date) -> Option<Instant> {
    let zone = twb_core::time::zone("UTC").ok()?;
    Instant::from_local(date, chrono::NaiveTime::MIN, zone).ok()
}

/// A `Date` from the first ten letters of `YYYY-MM-DD...`.
pub fn date_of_text(text: &str) -> Option<Date> {
    let head = text.get(0..10)?;
    Date::parse(head).ok()
}
