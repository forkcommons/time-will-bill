//! Small helpers for the calls to calendar servers: form and query encoding, basic auth, one found event
//! and one event to write.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use twb_core::{Date, Instant};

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
