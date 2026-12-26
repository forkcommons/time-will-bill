//! Rules of webhooks: event names, subscriptions, URL checks, signatures and small text helpers.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use twb_core::{Reader, Result, auth};

/// The event types the old form offered, in the old order (`WebhookService.get_available_events`).
pub const EVENTS: &[&str] = &[
    "project.created",
    "project.updated",
    "project.deleted",
    "project.archived",
    "project.unarchived",
    "task.created",
    "task.updated",
    "task.deleted",
    "task.completed",
    "task.assigned",
    "task.status_changed",
    "time_entry.created",
    "time_entry.updated",
    "time_entry.deleted",
    "time_entry.started",
    "time_entry.stopped",
    "invoice.created",
    "invoice.updated",
    "invoice.deleted",
    "invoice.sent",
    "invoice.paid",
    "invoice.overdue",
    "credit_note.created",
    "payment.created",
    "payment.processed",
    "payment.failed",
    "payment.refunded",
    "client.created",
    "client.updated",
    "client.deleted",
    "user.created",
    "user.updated",
    "user.deleted",
    "comment.created",
    "comment.updated",
    "comment.deleted",
];

pub fn available_events() -> &'static [&'static str] {
    EVENTS
}

/// `Webhook.subscribes_to`: the named event, or `*` for all.
pub fn subscribes_to(events: &[String], event_type: &str) -> bool {
    events.iter().any(|e| e == event_type || e == "*")
}

/// The old form and API took POST, PUT or PATCH only.
pub fn valid_http_method(method: &str) -> bool {
    matches!(method, "POST" | "PUT" | "PATCH")
}

/// A new secret, as `Webhook.generate_secret` (32 random bytes, URL-safe text).
pub fn generate_secret() -> String {
    auth::random_token()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let digit = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    for pair in bytes.chunks(2) {
        out.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    Some(out)
}

/// `Webhook.generate_signature`: `sha256=` and the HMAC-SHA256 hex of the body. `None` without secret.
pub fn generate_signature(secret: &str, payload: &[u8]) -> Option<String> {
    if secret.is_empty() {
        return None;
    }
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes())
        .expect("HMAC takes any key length");
    mac.update(payload);
    Some(format!("sha256={}", hex(&mac.finalize().into_bytes())))
}

/// `Webhook.verify_signature`: accepts `sha256=...` or plain hex.
pub fn verify_signature(secret: &str, payload: &[u8], signature: &str) -> bool {
    if secret.is_empty() {
        return false;
    }
    let text = signature.strip_prefix("sha256=").unwrap_or(signature);
    let Some(given) = decode_hex(text.trim()) else {
        return false;
    };
    let Ok(mut mac) = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(payload);
    mac.verify_slice(&given).is_ok()
}

/// `WebhookDelivery.hash_payload`: sha256 hex of the body text.
pub fn payload_hash(payload: &[u8]) -> String {
    hex(&Sha256::digest(payload))
}

/// The old program kept the first `max` letters of a reply or error text.
pub fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    text.chars().take(max).collect()
}

/// Checks an outbound address with the address guard of core. Returns the address without a fragment.
pub fn validate_url(r: &Reader, text: &str) -> Result<String> {
    let allow_private: bool = r.setting("allow_private_addresses")?;
    let raw = text.trim();
    let parsed = twb_core::http::check_url(raw, allow_private)
        .map_err(|e| e.and_field("url", "Invalid webhook URL."))?;
    let mut clean_url = parsed.clone();
    clean_url.set_fragment(None);
    let mut clean = clean_url.to_string();
    if clean_url.path() == "/"
        && clean_url.query().is_none()
        && !raw.ends_with('/')
        && !raw.ends_with("/?")
    {
        clean = clean.trim_end_matches('/').to_owned();
    }
    Ok(clean)
}

/// Parses `is_active=true|false` as the old list door did: only `true` (any case) is true.
pub fn parse_is_active(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("true")
}
