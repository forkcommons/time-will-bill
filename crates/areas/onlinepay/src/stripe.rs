//! Stripe online checkout: Checkout Sessions and webhook signature checks. Old:
//! `app/utils/stripe_integration.py` (`create_checkout_session`, `verify_webhook`) and
//! `app/payments/stripe_provider.py`.
//!
//! The calls follow the official API reference read on 2026-12-26 (see
//! `tools/services/stripe/SOURCE.md`): form-encoded `POST /v1/checkout/sessions` at
//! `https://api.stripe.com`, and the `Stripe-Signature` header checked on the raw body.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::Value;
use twb_core::{App, Dec4, Error, Result, http};

use crate::rules::{CheckoutResult, WebhookResult, id_field, text_field};
use twb_payments::rules::{from_stripe_amount, to_stripe_amount};

const STRIPE_BASE: &str = "https://api.stripe.com";
const STRIPE_VERSION: &str = "2026-12-16.endive";
/// The docs' default tolerance between the signature time and our clock: 5 minutes.
pub const TOLERANCE_SECONDS: i64 = 300;

fn form(pairs: &[(String, String)]) -> String {
    let encode = |text: &str| -> String {
        let mut out = String::new();
        for byte in text.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(byte as char)
                }
                b' ' => out.push_str("%20"),
                other => out.push_str(&format!("%{other:02X}")),
            }
        }
        out
    };
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn request(
    method: http::Method,
    url: String,
    api_key: &str,
    body: Option<String>,
) -> http::Request {
    let auth = STANDARD.encode(format!("{api_key}:"));
    let mut request = http::Request::new(method, url)
        .header("authorization", format!("Basic {auth}"))
        .header("stripe-version", STRIPE_VERSION);
    if let Some(body) = body {
        request = request.body("application/x-www-form-urlencoded", body.into_bytes());
    }
    request
}

async fn reply(app: &App, request: http::Request) -> Result<Value> {
    let reply = app.send(request).await?;
    let value: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
    if reply.ok() {
        return Ok(value);
    }
    if reply.status == 429 {
        let wait = reply
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
            .and_then(|(_, value)| value.trim().parse::<u64>().ok())
            .unwrap_or(1);
        return Err(Error::too_many(wait.max(1)));
    }
    let error = value.get("error").cloned().unwrap_or(Value::Null);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("The payment service refused the request.");
    let code = error
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("stripe_error");
    Err(Error::new(StatusCode::BAD_GATEWAY, "stripe_error", message)
        .with("error_code", code.to_owned()))
}

/// Old `StripeIntegration.create_checkout_session`: a hosted Checkout Session for the bill.
#[allow(clippy::too_many_arguments)]
pub async fn create_checkout_session(
    app: &App,
    api_key: &str,
    invoice_id: i64,
    amount: Dec4,
    currency: &str,
    success_url: &str,
    cancel_url: &str,
    description: &str,
) -> Result<CheckoutResult> {
    let currency = if currency.trim().is_empty() {
        "EUR"
    } else {
        currency.trim()
    };
    let minor = to_stripe_amount(amount, currency)?;
    let name = if description.trim().is_empty() {
        format!("Invoice #{invoice_id}")
    } else {
        description.trim().to_owned()
    };
    let pairs = vec![
        ("mode".to_owned(), "payment".to_owned()),
        (
            "allowed_payment_method_types[0]".to_owned(),
            "card".to_owned(),
        ),
        ("success_url".to_owned(), success_url.to_owned()),
        ("cancel_url".to_owned(), cancel_url.to_owned()),
        (
            "line_items[0][price_data][currency]".to_owned(),
            currency.to_lowercase(),
        ),
        (
            "line_items[0][price_data][product_data][name]".to_owned(),
            name,
        ),
        (
            "line_items[0][price_data][unit_amount]".to_owned(),
            minor.to_string(),
        ),
        ("line_items[0][quantity]".to_owned(), "1".to_owned()),
        ("metadata[invoice_id]".to_owned(), invoice_id.to_string()),
        (
            "payment_intent_data[metadata][invoice_id]".to_owned(),
            invoice_id.to_string(),
        ),
    ];
    let url = format!("{STRIPE_BASE}/v1/checkout/sessions");
    let request = request(http::Method::POST, url, api_key, Some(form(&pairs)));
    let session = reply(app, request).await?;
    let session_id = session.get("id").and_then(Value::as_str).map(str::to_owned);
    let checkout_url = session
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_owned);
    match checkout_url {
        Some(url) => Ok(CheckoutResult {
            success: true,
            url: Some(url),
            session_id,
            message: None,
        }),
        None => Ok(CheckoutResult {
            success: false,
            session_id,
            message: Some("Stripe did not return a checkout URL".to_owned()),
            ..CheckoutResult::default()
        }),
    }
}

/// `POST /v1/checkout/sessions/{id}/expire` (docs read 2026-12-27): a Checkout Session that is
/// `open` can be expired so it can no longer be paid. True when the session is expired now;
/// false when Stripe says it was already expired or not in an expireable state (it can no
/// longer be paid either).
pub async fn expire_checkout_session(app: &App, api_key: &str, session_id: &str) -> Result<bool> {
    let id: String = session_id
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if id.is_empty() || id != session_id.trim() {
        return Ok(false);
    }
    let url = format!("{STRIPE_BASE}/v1/checkout/sessions/{id}/expire");
    let request = request(http::Method::POST, url, api_key, None);
    let reply = app.send(request).await?;
    if reply.ok() {
        return Ok(true);
    }
    if reply.status == 429 {
        let wait = reply
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
            .and_then(|(_, value)| value.trim().parse::<u64>().ok())
            .unwrap_or(1);
        return Err(Error::too_many(wait.max(1)));
    }
    if matches!(reply.status, 400 | 404 | 409) {
        // Already expired, complete or unknown: no open checkout can be paid there any more.
        return Ok(false);
    }
    let value: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
    let error = value.get("error").cloned().unwrap_or(Value::Null);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("The payment service refused the request.");
    let code = error
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("stripe_error");
    Err(Error::new(StatusCode::BAD_GATEWAY, "stripe_error", message)
        .with("error_code", code.to_owned()))
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let digits = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in bytes.chunks(2) {
        out.push((digits(pair[0])? << 4) | digits(pair[1])?);
    }
    Some(out)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks the `Stripe-Signature` header on the raw body: `t` and any `v1` entries, HMAC-SHA256
/// of `"{t}.{raw body}"` with the webhook secret, constant-time compare, and the 5-minute
/// tolerance. Other entries (`v0`, `secret`, `destination`, `payload`) are ignored.
pub fn check_signature(secret: &str, header: Option<&str>, payload: &[u8], now_unix: i64) -> bool {
    if secret.is_empty() {
        return false;
    }
    let Some(header) = header else {
        return false;
    };
    let mut timestamp: Option<i64> = None;
    let mut signatures: Vec<Vec<u8>> = Vec::new();
    for entry in header.split(',') {
        let Some((key, value)) = entry.trim().split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "t" => timestamp = value.parse::<i64>().ok(),
            "v1" => {
                if let Some(bytes) = hex_decode(value) {
                    signatures.push(bytes);
                }
            }
            _ => {}
        }
    }
    let Some(timestamp) = timestamp else {
        return false;
    };
    let difference = (i128::from(now_unix) - i128::from(timestamp)).abs();
    if signatures.is_empty() || difference > i128::from(TOLERANCE_SECONDS) {
        return false;
    }
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    let expected = mac.finalize().into_bytes();
    let mut matched = false;
    for given in signatures {
        if given.len() != expected.len() {
            continue;
        }
        let mut diff = 0u8;
        for (a, b) in expected.iter().zip(given.iter()) {
            diff |= a ^ b;
        }
        if diff == 0 {
            matched = true;
        }
    }
    matched
}

/// Old `StripeIntegration.verify_webhook` and `StripeProvider.verify_webhook`.
pub fn verify_webhook(
    config: &Value,
    payload: &[u8],
    signature_header: Option<&str>,
    now_unix: i64,
) -> WebhookResult {
    let api_key = config
        .get("api_key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let secret = config
        .get("webhook_secret")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if api_key.is_empty() || secret.is_empty() {
        return WebhookResult::invalid("Stripe webhook not configured");
    }
    if !check_signature(secret, signature_header, payload, now_unix) {
        return WebhookResult::invalid("Invalid Stripe webhook signature");
    }
    let Ok(event) = serde_json::from_slice::<Value>(payload) else {
        return WebhookResult::invalid("Invalid Stripe webhook payload");
    };
    let event_type = event.get("type").and_then(Value::as_str).map(str::to_owned);
    let data = event
        .get("data")
        .and_then(|d| d.get("object"))
        .cloned()
        .unwrap_or(Value::Null);
    let invoice_id = id_field(data.get("metadata").and_then(|m| m.get("invoice_id")));
    let transaction_id = if event_type.as_deref() == Some("checkout.session.completed") {
        text_field(data.get("payment_intent"))
    } else {
        text_field(data.get("id"))
    }
    .unwrap_or_default();
    let currency = text_field(data.get("currency"))
        .unwrap_or_else(|| "EUR".to_owned())
        .to_uppercase();
    let amount_cents = data
        .get("amount_received")
        .or_else(|| data.get("amount_total"))
        .or_else(|| data.get("amount"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let amount = if amount_cents != 0 {
        from_stripe_amount(amount_cents, &currency).unwrap_or(Dec4::ZERO)
    } else {
        Dec4::ZERO
    };
    let event_id = text_field(event.get("id"));
    let event_key = match event_id {
        Some(id) => format!("stripe:{id}"),
        None => format!(
            "stripe:{}:{}:{}",
            event_type.as_deref().unwrap_or("event"),
            transaction_id,
            invoice_id.unwrap_or(0)
        ),
    };
    WebhookResult {
        valid: true,
        event_key,
        event_type,
        transaction_id: (!transaction_id.is_empty()).then_some(transaction_id),
        invoice_id,
        amount: Some(amount),
        currency: Some(currency),
        raw: data,
        message: None,
    }
}

/// Exposed for tests: the hex of an HMAC the same way Stripe sends it.
pub fn sign_for_test(secret: &str, timestamp: i64, payload: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    hex_encode(&mac.finalize().into_bytes())
}
