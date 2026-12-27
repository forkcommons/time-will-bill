//! PayPal Orders v2 online payment. Old: `app/payments/paypal_provider.py`.
//!
//! The calls follow the official docs read on 2026-12-26 (see `tools/services/paypal/SOURCE.md`):
//! OAuth2 client-credentials token, `POST /v2/checkout/orders`, capture, webhook verification
//! through `POST /v1/notifications/verify-webhook-signature`, and capture refunds.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use twb_core::axum::http::HeaderMap;
use twb_core::serde_json::{Value, json};
use twb_core::{App, Dec4, Result, http};

use crate::rules::{
    CheckoutResult, RefundOutcome, WebhookResult, id_field, major_units, parse_major_units,
    text_field,
};

const SANDBOX: &str = "https://api-m.sandbox.paypal.com";
const LIVE: &str = "https://api-m.paypal.com";
/// The brand the old program showed on the PayPal page.
const BRAND: &str = "Time Will Bill";

/// Old `PayPalProvider._api_base`: sandbox when in test mode or `config.sandbox` (default true).
pub fn api_base(config: &Value, is_test_mode: bool) -> &'static str {
    let sandbox = config
        .get("sandbox")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if is_test_mode || sandbox {
        SANDBOX
    } else {
        LIVE
    }
}

fn config_text(config: &Value, key: &str) -> String {
    config
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn take_chars(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

fn safe_id(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Old `PayPalProvider._get_access_token`.
pub async fn access_token(app: &App, config: &Value, is_test_mode: bool) -> Result<Option<String>> {
    let client_id = config_text(config, "client_id");
    let client_secret = config_text(config, "client_secret");
    if client_id.is_empty() || client_secret.is_empty() {
        return Ok(None);
    }
    let auth = STANDARD.encode(format!("{client_id}:{client_secret}"));
    let url = format!("{}/v1/oauth2/token", api_base(config, is_test_mode));
    let request = http::Request::post(url)
        .header("authorization", format!("Basic {auth}"))
        .body(
            "application/x-www-form-urlencoded",
            b"grant_type=client_credentials".to_vec(),
        );
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Ok(None);
    }
    let data: Value = reply.json()?;
    Ok(text_field(data.get("access_token")))
}

/// Old `PayPalProvider.create_checkout_session`.
#[allow(clippy::too_many_arguments)]
pub async fn create_checkout_session(
    app: &App,
    config: &Value,
    is_test_mode: bool,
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
    let value = match major_units(amount, currency) {
        Ok(value) => value,
        Err(error) => return Ok(CheckoutResult::failed(error.message)),
    };
    let Some(token) = access_token(app, config, is_test_mode).await? else {
        return Ok(CheckoutResult::failed("PayPal credentials not configured"));
    };
    let description = if description.trim().is_empty() {
        format!("Invoice #{invoice_id}")
    } else {
        description.trim().to_owned()
    };
    let payload = json!({
        "intent": "CAPTURE",
        "purchase_units": [{
            "reference_id": invoice_id.to_string(),
            "description": description,
            "custom_id": invoice_id.to_string(),
            "amount": {
                "currency_code": currency.to_uppercase(),
                "value": value,
            }
        }],
        "payment_source": {
            "paypal": {
                "experience_context": {
                    "return_url": success_url,
                    "cancel_url": cancel_url,
                    "brand_name": BRAND,
                    "user_action": "PAY_NOW"
                }
            }
        }
    });
    let url = format!("{}/v2/checkout/orders", api_base(config, is_test_mode));
    let request = http::Request::post(url)
        .header("authorization", format!("Bearer {token}"))
        .json(&payload)?;
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Ok(CheckoutResult::failed("Failed to create PayPal order"));
    }
    let data: Value = reply.json()?;
    let approve_url = data
        .get("links")
        .and_then(Value::as_array)
        .and_then(|links| {
            links.iter().find_map(|link| {
                let rel = link.get("rel").and_then(Value::as_str).unwrap_or("");
                if rel == "approve" || rel == "payer-action" {
                    text_field(link.get("href"))
                } else {
                    None
                }
            })
        });
    let Some(approve_url) = approve_url else {
        return Ok(CheckoutResult::failed("PayPal approval URL missing"));
    };
    Ok(CheckoutResult {
        success: true,
        url: Some(approve_url),
        session_id: text_field(data.get("id")),
        message: None,
    })
}

/// What `capture_order` gives back: old `{"success", "message", "data"}`.
#[derive(Debug, Clone, Default)]
pub struct CaptureOutcome {
    pub ok: bool,
    pub message: Option<String>,
    pub data: Value,
}

/// `GET /v2/checkout/orders/{id}`: the order as PayPal knows it, before any money is taken.
pub async fn show_order(
    app: &App,
    config: &Value,
    is_test_mode: bool,
    order_id: &str,
) -> Result<CaptureOutcome> {
    order_call(app, config, is_test_mode, order_id, false).await
}

/// Old `PayPalProvider.capture_order`.
pub async fn capture_order(
    app: &App,
    config: &Value,
    is_test_mode: bool,
    order_id: &str,
) -> Result<CaptureOutcome> {
    order_call(app, config, is_test_mode, order_id, true).await
}

/// The bill an order was made for. `create_order` sets both numbers; PayPal gives back
/// `custom_id` in the purchase unit or in its capture, and `reference_id` in the purchase unit.
pub fn order_invoice(order: &Value) -> Option<i64> {
    let unit = order.get("purchase_units")?.as_array()?.first()?;
    id_field(unit.get("custom_id"))
        .or_else(|| id_field(unit.pointer("/payments/captures/0/custom_id")))
        .or_else(|| id_field(unit.get("reference_id")))
}

async fn order_call(
    app: &App,
    config: &Value,
    is_test_mode: bool,
    order_id: &str,
    capture: bool,
) -> Result<CaptureOutcome> {
    let refused = |message: String| CaptureOutcome {
        ok: false,
        message: Some(message),
        data: Value::Null,
    };
    let Some(token) = access_token(app, config, is_test_mode).await? else {
        return Ok(refused("PayPal credentials not configured".to_owned()));
    };
    let order_id = order_id.trim();
    if !safe_id(order_id) {
        return Ok(refused("Invalid PayPal order id".to_owned()));
    }
    let url = format!(
        "{}/v2/checkout/orders/{order_id}",
        api_base(config, is_test_mode)
    );
    let bearer = format!("Bearer {token}");
    let request = if capture {
        http::Request::post(format!("{url}/capture"))
            .header("authorization", bearer)
            .header("prefer", "return=representation")
            .json(&json!({}))?
    } else {
        http::Request::get(url)
            .header("authorization", bearer)
            .header("prefer", "return=representation")
    };
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Ok(refused(reply.text()));
    }
    Ok(CaptureOutcome {
        ok: true,
        message: None,
        data: reply.json()?,
    })
}

/// Old `PayPalProvider.verify_webhook`: asks PayPal to verify the transmission headers and event.
pub async fn verify_webhook(
    app: &App,
    config: &Value,
    is_test_mode: bool,
    payload: &[u8],
    headers: &HeaderMap,
) -> Result<WebhookResult> {
    let Ok(event) = serde_json::from_slice::<Value>(payload) else {
        return Ok(WebhookResult::invalid("Invalid PayPal webhook payload"));
    };
    let webhook_id = config_text(config, "webhook_id");
    let client_id = config_text(config, "client_id");
    let client_secret = config_text(config, "client_secret");
    if webhook_id.is_empty() || client_id.is_empty() || client_secret.is_empty() {
        return Ok(WebhookResult::invalid("PayPal webhook not configured"));
    }
    let Some(token) = access_token(app, config, is_test_mode).await? else {
        return Ok(WebhookResult::invalid(
            "PayPal credentials invalid; cannot verify webhook",
        ));
    };
    let auth_algo = header_text(headers, "paypal-auth-algo");
    let cert_url = header_text(headers, "paypal-cert-url");
    let transmission_id = header_text(headers, "paypal-transmission-id");
    let transmission_sig = header_text(headers, "paypal-transmission-sig");
    let transmission_time = header_text(headers, "paypal-transmission-time");
    let (
        Some(auth_algo),
        Some(cert_url),
        Some(transmission_id),
        Some(transmission_sig),
        Some(transmission_time),
    ) = (
        auth_algo,
        cert_url,
        transmission_id,
        transmission_sig,
        transmission_time,
    )
    else {
        return Ok(WebhookResult::invalid(
            "PayPal webhook signature headers are missing",
        ));
    };
    let verify_payload = json!({
        "auth_algo": auth_algo,
        "cert_url": cert_url,
        "transmission_id": transmission_id,
        "transmission_sig": transmission_sig,
        "transmission_time": transmission_time,
        "webhook_id": webhook_id,
        "webhook_event": event
    });
    let url = format!(
        "{}/v1/notifications/verify-webhook-signature",
        api_base(config, is_test_mode)
    );
    let request = http::Request::post(url)
        .header("authorization", format!("Bearer {token}"))
        .json(&verify_payload)?;
    let reply = match app.send(request).await {
        Ok(reply) => reply,
        Err(error) => {
            return Ok(WebhookResult::invalid(format!(
                "PayPal verify request error: {error}"
            )));
        }
    };
    if !reply.ok() {
        return Ok(WebhookResult::invalid(format!(
            "PayPal verify call failed ({})",
            reply.status
        )));
    }
    let verification: Value = reply.json()?;
    let status =
        text_field(verification.get("verification_status")).unwrap_or_else(|| "FAILURE".to_owned());
    if status != "SUCCESS" {
        return Ok(WebhookResult::invalid(format!(
            "PayPal signature invalid: {status}"
        )));
    }
    let event_type = event
        .get("event_type")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let resource = event.get("resource").cloned().unwrap_or_else(|| json!({}));
    let mut transaction_id = text_field(resource.get("id"));
    let mut invoice_id = None;
    let mut amount = Dec4::ZERO;
    let mut currency = "EUR".to_owned();
    match event_type.as_deref() {
        Some("CHECKOUT.ORDER.APPROVED") => {
            let custom_id = resource
                .get("purchase_units")
                .and_then(Value::as_array)
                .and_then(|units| units.first())
                .and_then(|unit| unit.get("custom_id"));
            invoice_id = id_field(custom_id);
        }
        Some("PAYMENT.CAPTURE.COMPLETED") => {
            let custom_id = resource
                .get("custom_id")
                .or_else(|| resource.get("invoice_id"));
            invoice_id = id_field(custom_id);
            if let Some(value) = resource
                .get("amount")
                .and_then(|a| a.get("value"))
                .and_then(Value::as_str)
            {
                amount = parse_major_units(value);
            }
            currency = text_field(resource.get("amount").and_then(|a| a.get("currency_code")))
                .unwrap_or_else(|| "EUR".to_owned())
                .to_uppercase();
            if let Some(id) = text_field(resource.get("id")) {
                transaction_id = Some(id);
            }
        }
        _ => {}
    }
    let event_key = match text_field(event.get("id")) {
        Some(id) => format!("paypal:{id}"),
        None => format!(
            "paypal:{}:{}:{}",
            event_type.as_deref().unwrap_or("event"),
            transaction_id.as_deref().unwrap_or(""),
            invoice_id.unwrap_or(0)
        ),
    };
    Ok(WebhookResult {
        valid: true,
        event_key,
        event_type,
        transaction_id,
        invoice_id,
        amount: Some(amount),
        currency: Some(currency),
        raw: event,
        message: None,
    })
}

/// Old `PayPalProvider.refund`: a refund of a capture through the Payments v2 API.
pub async fn refund(
    app: &App,
    config: &Value,
    is_test_mode: bool,
    capture_id: &str,
    amount: Dec4,
    currency: &str,
    reason: Option<&str>,
) -> Result<RefundOutcome> {
    let currency = if currency.trim().is_empty() {
        "EUR"
    } else {
        currency.trim()
    };
    let value = match major_units(amount, currency) {
        Ok(value) => value,
        Err(error) => return Ok(RefundOutcome::failed(error.message)),
    };
    let Some(token) = access_token(app, config, is_test_mode).await? else {
        return Ok(RefundOutcome::failed("PayPal credentials not configured"));
    };
    let capture_id = capture_id.trim();
    if !safe_id(capture_id) {
        return Ok(RefundOutcome::failed("Invalid PayPal capture id"));
    }
    let mut payload = json!({
        "amount": {
            "value": value,
            "currency_code": currency.to_uppercase()
        }
    });
    if let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) {
        payload["note_to_payer"] = json!(take_chars(reason, 255));
    }
    let url = format!(
        "{}/v2/payments/captures/{capture_id}/refund",
        api_base(config, is_test_mode)
    );
    let request = http::Request::post(url)
        .header("authorization", format!("Bearer {token}"))
        .json(&payload)?;
    let reply = match app.send(request).await {
        Ok(reply) => reply,
        Err(error) => {
            return Ok(RefundOutcome::failed(format!(
                "PayPal refund request error: {error}"
            )));
        }
    };
    if !reply.ok() {
        let body = take_chars(&reply.text(), 200);
        return Ok(RefundOutcome::failed(format!(
            "PayPal refund failed ({}): {body}",
            reply.status
        )));
    }
    let data: Value = reply.json()?;
    Ok(RefundOutcome {
        success: true,
        message: None,
        refund_id: text_field(data.get("id")),
        raw: data,
    })
}
