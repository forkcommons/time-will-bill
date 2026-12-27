//! The shared invoice checkout service (old `app/services/checkout_service.py`): start a
//! provider checkout for a bill, apply a verified webhook, and finish a PayPal return.

use twb_bills::store::Invoice;
use twb_core::axum::http::HeaderMap;
use twb_core::serde_json::Value;
use twb_core::{App, Dec4, Error, Reader, Result, Tx, User};
use twb_payments::gateway::PaymentGateway;

use crate::rules::{COMPLETED_EVENTS, CheckoutResult, WebhookResult, provider_of};
use crate::{mollie, paypal, store, stripe};

/// Old `CheckoutService.get_checkout_gateway`: the first active gateway, of one provider when given.
pub fn get_checkout_gateway(r: &Reader, provider: Option<&str>) -> Result<Option<PaymentGateway>> {
    twb_payments::gateway::get_active_gateway(r, provider)
}

/// What `start_checkout` gives back: old `{"success", "url", "gateway", "session_id", "message"}`.
#[derive(Debug, Clone, Default)]
pub struct StartResult {
    pub success: bool,
    pub url: Option<String>,
    pub gateway: Option<PaymentGateway>,
    pub session_id: Option<String>,
    pub message: Option<String>,
}

/// How long an open checkout session may be reused: Stripe's default lifetime of a Checkout Session.
const SESSION_TTL_SECONDS: i64 = 24 * 3600;
/// A reservation whose gateway call never answered blocks the bill for at most two minutes.
const START_TTL_SECONDS: i64 = 120;
/// Wait for a request that is starting the one open session for a bill (about 6 seconds).
const START_WAIT_STEPS: u32 = 240;

enum ReserveStep {
    Reserved {
        row_id: i64,
        invoice_id: i64,
        invoice_number: String,
        outstanding: Dec4,
        gateway: PaymentGateway,
        config: Value,
        provider_name: String,
        currency: String,
    },
    Reuse(StartResult),
    Wait,
    /// The older open checkout has a documented cancel call (Stripe expire; Mollie cancel).
    Close {
        row_id: i64,
        provider_name: String,
        session_id: String,
        config: Value,
    },
    Done(StartResult),
}

/// One transaction that checks the bill, finds the one open checkout session or reserves the slot
/// before any call to the gateway goes out. Two requests at once cannot both call the gateway.
/// A new checkout replaces an older open one (same provider and no higher amount reuses it); a
/// reservation that died half way is free again after two minutes.
async fn reserve(
    app: &App,
    invoice_id: i64,
    provider_filter: Option<String>,
    success_url: String,
    cancel_url: String,
) -> Result<ReserveStep> {
    app.write(move |tx| {
        let invoice = twb_bills::store::get(tx, invoice_id)?;
        let open = twb_bills::calc::open_amount(tx, &invoice)?;
        let outstanding = twb_bills::math::owed(invoice.status(), open, invoice.amount_paid);
        let gateway = get_checkout_gateway(tx, provider_filter.as_deref())?;
        let Some(gateway) = gateway else {
            return Ok(ReserveStep::Done(StartResult {
                success: false,
                message: Some("No payment gateway configured".to_owned()),
                ..StartResult::default()
            }));
        };
        let problem = crate::api::gateway_problem(tx, &gateway)?;
        if let Some(problem) = problem {
            return Ok(ReserveStep::Done(StartResult {
                success: false,
                gateway: Some(gateway),
                message: Some(problem),
                ..StartResult::default()
            }));
        }
        if outstanding <= Dec4::ZERO {
            return Ok(ReserveStep::Done(StartResult {
                success: false,
                message: Some("Invoice has no outstanding balance".to_owned()),
                ..StartResult::default()
            }));
        }
        let provider_name = provider_of(&gateway.provider)?;
        let currency = if invoice.currency_code.trim().is_empty() {
            "EUR".to_owned()
        } else {
            invoice.currency_code.clone()
        };
        let now = tx.now();
        if let Some(existing) = store::open_session(tx, invoice_id)? {
            if existing.status == "starting" {
                let died = existing.expires_at <= now
                    || existing.created_at.add_seconds(START_TTL_SECONDS) <= now;
                if !died {
                    return Ok(ReserveStep::Wait);
                }
                store::mark_session_failed(tx, existing.id, now)?;
            } else {
                let same_checkout = existing.gateway_id == gateway.id
                    && existing.provider == provider_name
                    && existing.currency == currency
                    && existing.url.is_some();
                // The same checkout for an amount that is still open (a part payment is always
                // allowed) is reused from every entry point; an amount above the open amount is
                // never left open at the gateway.
                if same_checkout && existing.expires_at > now && existing.amount <= outstanding {
                    return Ok(ReserveStep::Reuse(StartResult {
                        success: true,
                        url: existing.url,
                        gateway: Some(gateway),
                        session_id: existing.session_id,
                        message: None,
                    }));
                }
                let old_config = twb_payments::gateway::gateway_config(tx, existing.gateway_id)?;
                if matches!(existing.provider.as_str(), "stripe" | "mollie") {
                    let api_key = old_config
                        .get("api_key")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    if let Some(session_id) = existing
                        .session_id
                        .clone()
                        .filter(|id| !id.trim().is_empty())
                        && !api_key.is_empty()
                    {
                        return Ok(ReserveStep::Close {
                            row_id: existing.id,
                            provider_name: existing.provider.clone(),
                            session_id,
                            config: old_config,
                        });
                    }
                }
                // PayPal has no documented cancel call: the old row is no longer the current
                // checkout, and a PayPal order that is not the current one is not captured when
                // its return comes back.
                store::expire_session(tx, existing.id, now)?;
            }
        }
        let config = twb_payments::gateway::gateway_config(tx, gateway.id)?;
        let row_id = store::reserve_session(
            tx,
            invoice_id,
            gateway.id,
            &provider_name,
            outstanding,
            &currency,
            &success_url,
            &cancel_url,
            now,
            now.add_seconds(START_TTL_SECONDS),
        )?;
        Ok(ReserveStep::Reserved {
            row_id,
            invoice_id,
            invoice_number: invoice.invoice_number.clone(),
            outstanding,
            gateway,
            config,
            provider_name,
            currency,
        })
    })
    .await
}

/// Old `CheckoutService.start_checkout`: the outstanding amount of the bill, a Checkout Session
/// at the active provider, and the URL to send the payer to. One bill has at most one open
/// session: the same provider for an amount that is still open reuses it; a new checkout for
/// another provider or a lower open amount replaces it, closing the old one at the gateway first.
pub async fn start_checkout(
    app: &App,
    invoice_id: i64,
    provider: Option<&str>,
    success_url: &str,
    cancel_url: &str,
) -> Result<StartResult> {
    let requested = provider
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_owned);
    let success = success_url.to_owned();
    let cancel = cancel_url.to_owned();
    let mut waits = 0;
    loop {
        match reserve(
            app,
            invoice_id,
            requested.clone(),
            success.clone(),
            cancel.clone(),
        )
        .await?
        {
            ReserveStep::Done(result) | ReserveStep::Reuse(result) => return Ok(result),
            ReserveStep::Close {
                row_id,
                provider_name,
                session_id,
                config,
            } => {
                // Close the older checkout at the gateway first, then free the slot locally. A
                // gateway error must not block the payer: money confirmed for either checkout is
                // booked in full (an overpayment is shown, never lost).
                if provider_name == "mollie" {
                    let _ = mollie::cancel_payment(app, &config, &session_id).await;
                } else {
                    let api_key = config
                        .get("api_key")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let _ = stripe::expire_checkout_session(app, api_key, &session_id).await;
                }
                app.write(move |tx| store::expire_session(tx, row_id, tx.now()))
                    .await?;
            }
            ReserveStep::Wait => {
                waits += 1;
                if waits > START_WAIT_STEPS {
                    return Ok(StartResult {
                        success: false,
                        message: Some(
                            "The payment is taking too long to start. Try again in a moment."
                                .to_owned(),
                        ),
                        ..StartResult::default()
                    });
                }
                twb_core::tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            ReserveStep::Reserved {
                row_id,
                invoice_id,
                invoice_number,
                outstanding,
                gateway,
                config,
                provider_name,
                currency,
            } => {
                let description = format!("Invoice {invoice_number}");
                let result: Result<CheckoutResult> = match provider_name.as_str() {
                    "stripe" => {
                        let api_key = config
                            .get("api_key")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        if api_key.is_empty() {
                            Ok(CheckoutResult::failed("Stripe API key not configured"))
                        } else {
                            stripe::create_checkout_session(
                                app,
                                api_key,
                                invoice_id,
                                outstanding,
                                &currency,
                                &success,
                                &cancel,
                                &description,
                            )
                            .await
                        }
                    }
                    "paypal" => {
                        paypal::create_checkout_session(
                            app,
                            &config,
                            gateway.is_test_mode,
                            invoice_id,
                            outstanding,
                            &currency,
                            &success,
                            &cancel,
                            &description,
                        )
                        .await
                    }
                    "mollie" => {
                        mollie::create_checkout_session(
                            app,
                            &config,
                            invoice_id,
                            outstanding,
                            &currency,
                            &success,
                            &cancel,
                            &description,
                        )
                        .await
                    }
                    other => Err(Error::invalid(format!(
                        "Unsupported payment provider: {other}"
                    ))),
                };
                match result {
                    Ok(res) if res.success && res.url.is_some() => {
                        let url = res.url.clone().unwrap_or_default();
                        let session_id = res.session_id.clone();
                        let saved_url = url.clone();
                        let opened = app
                            .write(move |tx| {
                                let now = tx.now();
                                store::mark_session_open(
                                    tx,
                                    row_id,
                                    session_id.as_deref(),
                                    &saved_url,
                                    now,
                                    now.add_seconds(SESSION_TTL_SECONDS),
                                )
                            })
                            .await?;
                        if !opened {
                            // A payment (or another checkout) won while the gateway call was out:
                            // close what was just opened, so the payer is not sent to a paid bill.
                            close_new_session(
                                app,
                                &provider_name,
                                &config,
                                res.session_id.as_deref(),
                            )
                            .await;
                            return Ok(StartResult {
                                success: false,
                                gateway: Some(gateway),
                                message: Some(
                                    "The payment was already completed or replaced. Please try again."
                                        .to_owned(),
                                ),
                                ..StartResult::default()
                            });
                        }
                        return Ok(StartResult {
                            success: true,
                            url: res.url,
                            gateway: Some(gateway),
                            session_id: res.session_id,
                            message: None,
                        });
                    }
                    Ok(res) => {
                        app.write(move |tx| store::mark_session_failed(tx, row_id, tx.now()))
                            .await?;
                        return Ok(StartResult {
                            success: false,
                            gateway: Some(gateway),
                            message: Some(
                                res.message.unwrap_or_else(|| "Checkout failed".to_owned()),
                            ),
                            ..StartResult::default()
                        });
                    }
                    Err(error) => {
                        app.write(move |tx| store::mark_session_failed(tx, row_id, tx.now()))
                            .await?;
                        return Err(error);
                    }
                }
            }
        }
    }
}

/// Best effort to close a checkout that was opened just as the row stopped being `starting`:
/// Stripe has an expire call; PayPal and Mollie have none, and a PayPal order is only captured
/// when it is the current order.
async fn close_new_session(app: &App, provider: &str, config: &Value, session_id: Option<&str>) {
    if provider != "stripe" {
        return;
    }
    let Some(session_id) = session_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return;
    };
    let api_key = config
        .get("api_key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if api_key.is_empty() {
        return;
    }
    let _ = stripe::expire_checkout_session(app, api_key, session_id).await;
}

/// What `complete_webhook` and `capture_paypal_return` give back: old `success`, `message`,
/// `status`. `waiting` is a capture the gateway has not confirmed yet.
#[derive(Debug, Clone)]
pub struct WebhookOutcome {
    pub success: bool,
    pub message: Option<String>,
    pub status: u16,
    pub waiting: bool,
}

impl WebhookOutcome {
    fn ok() -> WebhookOutcome {
        WebhookOutcome {
            success: true,
            message: None,
            status: 200,
            waiting: false,
        }
    }

    fn ignored() -> WebhookOutcome {
        WebhookOutcome {
            success: true,
            message: Some("ignored".to_owned()),
            status: 200,
            waiting: false,
        }
    }

    fn waiting(message: impl Into<String>) -> WebhookOutcome {
        WebhookOutcome {
            success: false,
            message: Some(message.into()),
            status: 202,
            waiting: true,
        }
    }

    fn failed(status: u16, message: impl Into<String>) -> WebhookOutcome {
        WebhookOutcome {
            success: false,
            waiting: false,
            message: Some(message.into()),
            status,
        }
    }
}

/// Old `CheckoutService.complete_webhook`: verify the webhook, then count a completed payment
/// once. A wrong signature or body is a 400 failure; an event that is not a completed payment or
/// has no invoice and transaction is ignored with 200.
pub async fn complete_webhook(
    app: &App,
    gateway: &PaymentGateway,
    config: &Value,
    payload: &[u8],
    headers: &HeaderMap,
    now_unix: i64,
) -> Result<WebhookOutcome> {
    let provider = provider_of(&gateway.provider)?;
    let webhook = match provider.as_str() {
        "stripe" => {
            let header = headers
                .get("stripe-signature")
                .and_then(|value| value.to_str().ok());
            stripe::verify_webhook(config, payload, header, now_unix)
        }
        "paypal" => {
            paypal::verify_webhook(app, config, gateway.is_test_mode, payload, headers).await?
        }
        "mollie" => mollie::verify_webhook(app, config, payload).await?,
        other => {
            return Err(Error::invalid(format!(
                "Unsupported payment provider: {other}"
            )));
        }
    };
    if !webhook.valid {
        return Ok(WebhookOutcome::failed(
            400,
            webhook
                .message
                .unwrap_or_else(|| "Invalid webhook".to_owned()),
        ));
    }
    let completed = webhook
        .event_type
        .as_deref()
        .is_some_and(|event| COMPLETED_EVENTS.contains(&event));
    if !completed {
        return Ok(WebhookOutcome::ignored());
    }
    let has_transaction = webhook
        .transaction_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty());
    if !has_transaction || webhook.invoice_id.is_none() {
        return Ok(WebhookOutcome::ignored());
    }
    let gateway = gateway.clone();
    let provider_for_tx = provider.clone();
    match app
        .write(move |tx| apply_completed_webhook(tx, &gateway, &provider_for_tx, &webhook))
        .await
    {
        Ok(()) => Ok(WebhookOutcome::ok()),
        // A refusal of the payment checks is a webhook failure (400), not a server error.
        Err(error) if matches!(error.code, "validation_error" | "conflict" | "not_found") => {
            Ok(WebhookOutcome::failed(400, error.message))
        }
        Err(error) => Err(error),
    }
}

/// Applies a completed payment: checks the invoice, currency and a positive amount (another
/// currency or a zero amount is refused), makes the transaction row when it is missing, marks it
/// completed and writes the payment ledger row. Confirmed money is booked in full also when it
/// is more than the open amount (the bill then shows the excess as paid more than the bill).
/// The event key and the ledger row keep a repeated delivery to one payment.
pub fn apply_completed_webhook(
    tx: &Tx,
    gateway: &PaymentGateway,
    provider: &str,
    webhook: &WebhookResult,
) -> Result<()> {
    if store::event_seen(tx, &webhook.event_key)? {
        return Ok(());
    }
    let invoice_id = webhook
        .invoice_id
        .ok_or_else(|| Error::invalid("The webhook has no invoice id."))?;
    let invoice: Invoice = twb_bills::store::get(tx, invoice_id)?;
    let transaction_id = webhook.transaction_id.clone().unwrap_or_default();
    let transaction_id = transaction_id.trim();
    if transaction_id.is_empty() {
        return Err(Error::invalid("The webhook has no transaction id."));
    }
    // A capture that is already recorded (a webhook after a PayPal return, or an event with
    // another id for the same charge) counts once: the money is in already.
    if let Some(existing) = twb_payments::gateway::transaction_by_ref(tx, transaction_id)?
        && existing.status == "completed"
    {
        store::remember_event(
            tx,
            &webhook.event_key,
            gateway.id,
            provider,
            webhook.event_type.as_deref(),
        )?;
        return Ok(());
    }
    let currency = webhook
        .currency
        .clone()
        .unwrap_or_else(|| invoice.currency_code.clone());
    if !currency.eq_ignore_ascii_case(&invoice.currency_code) {
        return Err(Error::invalid(
            "The payment currency does not match the invoice currency.",
        ));
    }
    let amount = webhook.amount.unwrap_or(Dec4::ZERO);
    if amount <= Dec4::ZERO {
        return Err(Error::invalid("The payment amount is not valid."));
    }
    // Confirmed money is never refused and never lost: also when it is more than the open
    // amount it is booked in full, and the bill shows the excess as paid more than the bill.
    twb_payments::gateway::ensure_transaction(
        tx,
        gateway.id,
        provider,
        invoice.id,
        transaction_id,
        amount,
        &currency,
        &webhook.raw,
    )?;
    twb_payments::gateway::update_transaction_status(
        tx,
        transaction_id,
        "completed",
        Some(&webhook.raw),
        None,
        None,
    )?;
    let user = User::load(tx, invoice.created_by)?
        .ok_or_else(|| Error::internal("the owner of the invoice is missing"))?;
    twb_payments::gateway::ensure_payment_ledger(
        tx,
        &user,
        transaction_id,
        invoice.id,
        amount,
        &currency,
        provider,
    )?;
    store::remember_event(
        tx,
        &webhook.event_key,
        gateway.id,
        provider,
        webhook.event_type.as_deref(),
    )?;
    let now = tx.now();
    let session_ref: Option<&str> = match provider {
        "stripe" if webhook.event_type.as_deref() == Some("checkout.session.completed") => webhook
            .raw
            .pointer("/data/object/id")
            .and_then(Value::as_str),
        "mollie" => webhook.raw.get("id").and_then(Value::as_str),
        "paypal" => webhook
            .raw
            .pointer("/resource/supplementary_data/related_ids/order_id")
            .and_then(Value::as_str)
            .or_else(|| {
                webhook
                    .raw
                    .get("purchase_units")
                    .and_then(|_| webhook.raw.get("id"))
                    .and_then(Value::as_str)
            }),
        _ => None,
    }
    .map(str::trim)
    .filter(|id| !id.is_empty());
    let matched = match session_ref {
        Some(session_id) => store::mark_session_paid_by_ref(tx, invoice.id, session_id, now)?,
        None => 0,
    };
    let updated_invoice = twb_bills::store::get(tx, invoice.id)?;
    let open_after = twb_bills::calc::open_amount(tx, &updated_invoice)?;
    let owed_after = twb_bills::math::owed(
        updated_invoice.status(),
        open_after,
        updated_invoice.amount_paid,
    );
    if matched > 0 {
        if owed_after <= Dec4::ZERO {
            store::expire_open_sessions(tx, invoice.id, now)?;
        }
    } else if owed_after <= Dec4::ZERO {
        store::close_open_sessions(tx, invoice.id, now)?;
    } else {
        store::close_open_sessions_for_provider(tx, invoice.id, provider, now)?;
    }
    Ok(())
}

/// The capture row of a PayPal order: the completed capture when there is one, else the first.
fn order_capture_row(data: &Value) -> Option<Value> {
    let captures = data
        .pointer("/purchase_units/0/payments/captures")
        .and_then(Value::as_array)?;
    let status = |capture: &Value| {
        capture
            .get("status")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_uppercase())
            .unwrap_or_default()
    };
    captures
        .iter()
        .find(|capture| status(capture) == "COMPLETED")
        .or_else(|| captures.first())
        .cloned()
}

/// Old `CheckoutService.capture_paypal_return`: the payer came back from PayPal, so capture the
/// order and record the capture as a completed payment of the bill. Only the current open order
/// is captured; a capture that is not COMPLETED is not booked (PENDING waits for the webhook).
/// When the capture call fails or its reply is lost, the order is read back: money PayPal has
/// already captured is never left unbooked.
pub async fn capture_paypal_return(
    app: &App,
    gateway: &PaymentGateway,
    config: &Value,
    order_id: &str,
    invoice_id: i64,
) -> Result<WebhookOutcome> {
    if !gateway.provider.trim().eq_ignore_ascii_case("paypal") {
        return Ok(WebhookOutcome::failed(400, "Not a PayPal gateway"));
    }
    let order_key = order_id.trim().to_owned();
    let current = app
        .read(move |r| {
            let open = store::open_session(r, invoice_id)?;
            let any = store::has_sessions(r, invoice_id)?;
            Ok((open, any))
        })
        .await?;
    let (open, any_sessions) = current;
    if any_sessions {
        let is_current = open.as_ref().is_some_and(|session| {
            session.provider.eq_ignore_ascii_case("paypal")
                && session.status == "open"
                && session.session_id.as_deref() == Some(order_key.as_str())
        });
        if !is_current {
            return Ok(WebhookOutcome::failed(
                409,
                "This PayPal order is not the current payment.",
            ));
        }
    }
    // The bill is the one the order was made for, never an id taken from the address. PayPal is
    // asked first, so that no money is taken for an order of another bill.
    let order = paypal::show_order(app, config, gateway.is_test_mode, order_id).await?;
    if !order.ok {
        return Ok(WebhookOutcome::failed(
            502,
            order
                .message
                .unwrap_or_else(|| "The PayPal order was not found".to_owned()),
        ));
    }
    match paypal::order_invoice(&order.data) {
        None => {
            return Ok(WebhookOutcome::failed(
                400,
                "The PayPal order has no invoice reference.",
            ));
        }
        Some(id) if id != invoice_id => {
            return Ok(WebhookOutcome::failed(
                400,
                "The PayPal order belongs to another invoice.",
            ));
        }
        Some(_) => {}
    }
    let capture_call = paypal::capture_order(app, config, gateway.is_test_mode, order_id).await;
    let data = match capture_call {
        Ok(capture) if capture.ok => capture.data,
        Ok(capture) => {
            let message = capture
                .message
                .unwrap_or_else(|| "PayPal capture failed".to_owned());
            match paypal::show_order(app, config, gateway.is_test_mode, order_id).await {
                Ok(back) if back.ok && order_capture_row(&back.data).is_some() => {
                    if let Some(id) = paypal::order_invoice(&back.data)
                        && id != invoice_id
                    {
                        return Ok(WebhookOutcome::failed(
                            400,
                            "The PayPal order belongs to another invoice.",
                        ));
                    }
                    back.data
                }
                _ => return Ok(WebhookOutcome::failed(502, message)),
            }
        }
        Err(_) => {
            // The capture reply was lost or cut off: PayPal may have taken the money already.
            match paypal::show_order(app, config, gateway.is_test_mode, order_id).await {
                Ok(back) if back.ok && order_capture_row(&back.data).is_some() => {
                    if let Some(id) = paypal::order_invoice(&back.data)
                        && id != invoice_id
                    {
                        return Ok(WebhookOutcome::failed(
                            400,
                            "The PayPal order belongs to another invoice.",
                        ));
                    }
                    back.data
                }
                _ => return Ok(WebhookOutcome::failed(502, "PayPal capture failed")),
            }
        }
    };
    let purchase_unit = data
        .get("purchase_units")
        .and_then(Value::as_array)
        .and_then(|units| units.first())
        .cloned()
        .unwrap_or(Value::Null);
    let Some(capture_row) = order_capture_row(&data) else {
        return Ok(WebhookOutcome::failed(
            400,
            "PayPal did not report a capture status.",
        ));
    };
    let capture_status = capture_row
        .get("status")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or_default();
    if matches!(capture_status.as_str(), "PENDING" | "DECLINED" | "FAILED") {
        // Not money taken: PENDING is booked later by the webhook, and the page says it waits.
        return Ok(WebhookOutcome::waiting(
            "We are waiting for the payment service",
        ));
    }
    if capture_status != "COMPLETED" {
        return Ok(WebhookOutcome::failed(
            400,
            if capture_status.is_empty() {
                "PayPal did not report a capture status.".to_owned()
            } else {
                format!("PayPal did not complete a known payment ({capture_status}).")
            },
        ));
    }
    if let Some(id) = crate::rules::id_field(capture_row.get("custom_id"))
        && id != invoice_id
    {
        return Ok(WebhookOutcome::failed(
            400,
            "The PayPal capture belongs to another invoice.",
        ));
    }
    let amount_obj = capture_row
        .get("amount")
        .filter(|value| value.is_object())
        .or_else(|| purchase_unit.get("amount"));
    let amount_value = amount_obj
        .and_then(|amount| amount.get("value"))
        .and_then(Value::as_str)
        .unwrap_or("0");
    let currency = amount_obj
        .and_then(|amount| amount.get("currency_code"))
        .and_then(Value::as_str)
        .unwrap_or("EUR")
        .to_uppercase();
    let amount = crate::rules::parse_major_units(amount_value);
    if amount <= Dec4::ZERO {
        return Ok(WebhookOutcome::failed(
            400,
            "The PayPal capture has no valid amount.",
        ));
    }
    let transaction_id = capture_row
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or(order_id)
        .to_owned();
    let webhook = WebhookResult {
        valid: true,
        event_key: format!("paypal:capture:{transaction_id}"),
        event_type: Some("PAYMENT.CAPTURE.COMPLETED".to_owned()),
        transaction_id: Some(transaction_id),
        invoice_id: Some(invoice_id),
        amount: Some(amount),
        currency: Some(currency),
        raw: data,
        message: None,
    };
    let gateway = gateway.clone();
    let provider = "paypal".to_owned();
    match app
        .write(move |tx| apply_completed_webhook(tx, &gateway, &provider, &webhook))
        .await
    {
        Ok(()) => Ok(WebhookOutcome::ok()),
        Err(error) if matches!(error.code, "validation_error" | "conflict" | "not_found") => {
            Ok(WebhookOutcome::failed(400, error.message))
        }
        Err(error) => Err(error),
    }
}
