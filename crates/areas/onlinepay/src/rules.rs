//! The rules of online payment: the providers, the events that count as paid, the shapes that
//! the checkout service and the providers hand to each other. Old: `app/payments/base.py`,
//! `app/services/checkout_service.py`, `app/payments/registry.py`.

use twb_core::serde_json::Value;
use twb_core::{Dec4, Error, Result};

/// The providers a gateway may use (old `create_gateway: provider`).
pub const PROVIDERS: [&str; 3] = ["stripe", "paypal", "mollie"];

/// The webhook event names that mean the money arrived (old `complete_webhook`).
pub const COMPLETED_EVENTS: [&str; 4] = [
    "payment_intent.succeeded",
    "checkout.session.completed",
    "PAYMENT.CAPTURE.COMPLETED",
    "paid",
];

/// Old `CheckoutResult` (app/payments/base.py).
#[derive(Debug, Clone, Default)]
pub struct CheckoutResult {
    pub success: bool,
    pub url: Option<String>,
    pub session_id: Option<String>,
    pub message: Option<String>,
}

impl CheckoutResult {
    pub fn failed(message: impl Into<String>) -> CheckoutResult {
        CheckoutResult {
            success: false,
            message: Some(message.into()),
            ..CheckoutResult::default()
        }
    }
}

/// Old `WebhookResult` (app/payments/base.py).
#[derive(Debug, Clone, Default)]
pub struct WebhookResult {
    pub valid: bool,
    /// The key kept in `onlinepay_webhook_events`, so a repeated event counts once.
    pub event_key: String,
    pub event_type: Option<String>,
    pub transaction_id: Option<String>,
    pub invoice_id: Option<i64>,
    pub amount: Option<Dec4>,
    pub currency: Option<String>,
    pub raw: Value,
    pub message: Option<String>,
}

impl WebhookResult {
    pub fn invalid(message: impl Into<String>) -> WebhookResult {
        WebhookResult {
            valid: false,
            message: Some(message.into()),
            ..WebhookResult::default()
        }
    }
}

/// Old `refund` return shape: success, message, refund_id, raw.
#[derive(Debug, Clone, Default)]
pub struct RefundOutcome {
    pub success: bool,
    pub message: Option<String>,
    pub refund_id: Option<String>,
    pub raw: Value,
}

impl RefundOutcome {
    pub fn failed(message: impl Into<String>) -> RefundOutcome {
        RefundOutcome {
            success: false,
            message: Some(message.into()),
            ..RefundOutcome::default()
        }
    }
}

/// An amount in the major-unit text that PayPal and Mollie expect, with the decimals of the
/// currency: `19.99` for EUR, `1000` for JPY. A currency with three decimals (or an amount with
/// more decimals than the provider can send) is refused before anything is charged.
pub fn major_units(amount: Dec4, currency: &str) -> Result<String> {
    let currency = currency.trim();
    let currency = if currency.is_empty() { "EUR" } else { currency };
    let decimals = twb_core::currency_decimals(currency);
    if decimals > 2 {
        return Err(Error::invalid(format!(
            "This payment service cannot charge an amount in {currency} exactly: the currency has {decimals} decimals."
        )));
    }
    if amount.round_to(decimals)? != amount {
        return Err(Error::invalid(format!(
            "This payment service cannot charge an amount in {currency} with more than {decimals} decimals exactly."
        )));
    }
    amount.format(decimals)
}

/// The amount of a provider reply like `{"amount": {"value": "19.99"}}`.
pub fn parse_major_units(text: &str) -> Dec4 {
    Dec4::parse(text.trim()).unwrap_or(Dec4::ZERO)
}

/// A provider name from input, one of stripe, paypal or mollie.
pub fn parse_provider(text: &str) -> Result<String> {
    let provider = text.trim().to_lowercase();
    if PROVIDERS.contains(&provider.as_str()) {
        Ok(provider)
    } else {
        Err(Error::field("provider", "Choose stripe, paypal or mollie."))
    }
}

/// Text of a JSON value that may be a string or a number, trimmed. Empty is `None`.
pub fn text_field(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) => {
            let s = s.trim();
            (!s.is_empty()).then(|| s.to_owned())
        }
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// An integer from a metadata value that may be a number or a numeric string (`invoice_id`).
pub fn id_field(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// The provider name from the gateway row, checked against the list.
pub fn provider_of(name: &str) -> Result<String> {
    parse_provider(name)
        .map_err(|_| Error::invalid(format!("Unsupported payment provider: {name}")))
}
