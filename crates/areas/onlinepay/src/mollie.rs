//! Mollie online payment. Old: `app/payments/mollie_provider.py`.
//!
//! The calls follow the official docs read on 2026-12-26 (see `tools/services/mollie/SOURCE.md`):
//! `POST /v2/payments`, `GET /v2/payments/{id}` for the webhook, and
//! `POST /v2/payments/{id}/refunds`.

use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{App, Dec4, Error, Result, http};

use crate::rules::{
    CheckoutResult, RefundOutcome, WebhookResult, id_field, major_units, parse_major_units,
    text_field,
};

const BASE: &str = "https://api.mollie.com/v2";

fn config_key(config: &Value) -> String {
    config
        .get("api_key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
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

/// Old `MollieProvider.create_checkout_session`.
#[allow(clippy::too_many_arguments)]
pub async fn create_checkout_session(
    app: &App,
    config: &Value,
    invoice_id: i64,
    amount: Dec4,
    currency: &str,
    success_url: &str,
    cancel_url: &str,
    description: &str,
) -> Result<CheckoutResult> {
    let api_key = config_key(config);
    if api_key.is_empty() {
        return Ok(CheckoutResult::failed("Mollie API key not configured"));
    }
    let currency = if currency.trim().is_empty() {
        "EUR"
    } else {
        currency.trim()
    };
    let value = match major_units(amount, currency) {
        Ok(value) => value,
        Err(error) => return Ok(CheckoutResult::failed(error.message)),
    };
    let description = if description.trim().is_empty() {
        format!("Invoice #{invoice_id}")
    } else {
        description.trim().to_owned()
    };
    let payload = json!({
        "amount": {
            "currency": currency.to_uppercase(),
            "value": value
        },
        "description": description,
        "redirectUrl": success_url,
        "cancelUrl": cancel_url,
        "metadata": {"invoice_id": invoice_id.to_string()}
    });
    let request = http::Request::post(format!("{BASE}/payments"))
        .header("authorization", format!("Bearer {api_key}"))
        .json(&payload)?;
    let reply = match app.send(request).await {
        Ok(reply) => reply,
        Err(error) => {
            return Ok(CheckoutResult::failed(format!(
                "Mollie request failed: {error}"
            )));
        }
    };
    if reply.status != 200 && reply.status != 201 {
        let body = take_chars(&reply.text(), 200);
        return Ok(CheckoutResult::failed(format!(
            "Mollie error ({}): {body}",
            reply.status
        )));
    }
    let data: Value = reply.json()?;
    let checkout_url = data
        .get("_links")
        .and_then(|links| links.get("checkout"))
        .and_then(|checkout| checkout.get("href"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    match checkout_url {
        Some(url) => Ok(CheckoutResult {
            success: true,
            url: Some(url),
            session_id: text_field(data.get("id")),
            message: None,
        }),
        None => Ok(CheckoutResult::failed(
            "Mollie did not return a checkout URL",
        )),
    }
}

/// `DELETE /v2/payments/{id}` (docs read 2026-12-27, `https://docs.mollie.com/reference/cancel-payment`):
/// cancels an open payment when it is cancelable (`isCancelable`). True when the payment is
/// canceled now; false when Mollie says it cannot be canceled any more.
pub async fn cancel_payment(app: &App, config: &Value, payment_id: &str) -> Result<bool> {
    let api_key = config_key(config);
    let payment_id = payment_id.trim();
    if api_key.is_empty() || !safe_id(payment_id) {
        return Ok(false);
    }
    let request = http::Request::new(
        http::Method::DELETE,
        format!("{BASE}/payments/{payment_id}"),
    )
    .header("authorization", format!("Bearer {api_key}"));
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
    if matches!(reply.status, 400 | 404 | 409 | 422) {
        return Ok(false);
    }
    Err(Error::new(
        StatusCode::BAD_GATEWAY,
        "mollie_error",
        take_chars(&reply.text(), 200),
    ))
}

/// Old `MollieProvider.verify_webhook`: reads the `id` field, asks Mollie for the payment and
/// uses its status as the event type.
pub async fn verify_webhook(app: &App, config: &Value, payload: &[u8]) -> Result<WebhookResult> {
    let api_key = config_key(config);
    if api_key.is_empty() {
        return Ok(WebhookResult::invalid("Mollie API key not configured"));
    }
    let mut payment_id = None;
    for (key, value) in url::form_urlencoded::parse(payload) {
        if key == "id" {
            let value = value.trim().to_owned();
            if !value.is_empty() {
                payment_id = Some(value);
                break;
            }
        }
    }
    let Some(payment_id) = payment_id else {
        return Ok(WebhookResult::invalid(
            "Missing Mollie payment id in webhook body",
        ));
    };
    if !safe_id(&payment_id) {
        return Ok(WebhookResult::invalid("Invalid Mollie payment id"));
    }
    let request = http::Request::get(format!("{BASE}/payments/{payment_id}"))
        .header("authorization", format!("Bearer {api_key}"));
    let reply = match app.send(request).await {
        Ok(reply) => reply,
        Err(error) => {
            return Ok(WebhookResult::invalid(format!(
                "Mollie webhook verify failed: {error}"
            )));
        }
    };
    if reply.status != 200 {
        return Ok(WebhookResult::invalid(format!(
            "Mollie payment lookup failed ({})",
            reply.status
        )));
    }
    let data: Value = reply.json()?;
    let metadata = data.get("metadata").cloned().unwrap_or_else(|| json!({}));
    let invoice_id = id_field(metadata.get("invoice_id"));
    let amount_obj = data.get("amount").cloned().unwrap_or_else(|| json!({}));
    let amount = amount_obj
        .get("value")
        .and_then(Value::as_str)
        .map(parse_major_units)
        .unwrap_or(Dec4::ZERO);
    let currency = text_field(amount_obj.get("currency"))
        .unwrap_or_else(|| "EUR".to_owned())
        .to_uppercase();
    let event_type = text_field(data.get("status"));
    let transaction_id = text_field(data.get("id"));
    let event_key = match (&transaction_id, &event_type) {
        (Some(id), Some(status)) => format!("mollie:{id}:{status}"),
        _ => format!(
            "mollie:{}:{}:{}",
            transaction_id.as_deref().unwrap_or(""),
            event_type.as_deref().unwrap_or("event"),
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
        raw: data,
        message: None,
    })
}

/// Old `MollieProvider.refund`.
pub async fn refund(
    app: &App,
    config: &Value,
    payment_id: &str,
    amount: Dec4,
    currency: &str,
    reason: Option<&str>,
) -> Result<RefundOutcome> {
    let api_key = config_key(config);
    if api_key.is_empty() {
        return Ok(RefundOutcome::failed("Mollie API key not configured"));
    }
    let payment_id = payment_id.trim();
    if !safe_id(payment_id) {
        return Ok(RefundOutcome::failed("Invalid Mollie payment id"));
    }
    let currency = if currency.trim().is_empty() {
        "EUR"
    } else {
        currency.trim()
    };
    let value = match major_units(amount, currency) {
        Ok(value) => value,
        Err(error) => return Ok(RefundOutcome::failed(error.message)),
    };
    let mut payload = json!({
        "amount": {
            "value": value,
            "currency": currency.to_uppercase()
        }
    });
    if let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) {
        payload["description"] = json!(take_chars(reason, 255));
    }
    let request = http::Request::post(format!("{BASE}/payments/{payment_id}/refunds"))
        .header("authorization", format!("Bearer {api_key}"))
        .json(&payload)?;
    let reply = match app.send(request).await {
        Ok(reply) => reply,
        Err(error) => {
            return Ok(RefundOutcome::failed(format!(
                "Mollie refund request error: {error}"
            )));
        }
    };
    if reply.status != 200 && reply.status != 201 {
        let body = take_chars(&reply.text(), 200);
        return Ok(RefundOutcome::failed(format!(
            "Mollie refund failed ({}): {body}",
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
