//! Payment gateways, gateway transactions, the provider registry and Stripe's PaymentIntents and
//! refunds. Old: `app/models/payment_gateway.py`, `app/services/payment_gateway_service.py`,
//! `app/payments/base.py`, `app/payments/registry.py`, `app/utils/stripe_integration.py`.
//!
//! The Stripe calls follow the official API reference read on 2026-12-26 (see
//! `tools/services/stripe/SOURCE.md`): form-encoded `POST /v1/payment_intents`, `GET
//! /v1/payment_intents/{id}` and form-encoded `POST /v1/refunds` at `https://api.stripe.com`.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use ts_rs::TS;
use twb_bills::store::{Invoice, audience as invoice_audience};
use twb_bills::{status as bill_status, store as bills_store};
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Value, json};
use twb_core::{App, Change, Dec4, Error, Instant, Reader, Result, Tx, User, http};

use crate::rules;
use crate::store::{self, NewPayment, Payment};

const STRIPE_BASE: &str = "https://api.stripe.com";
const STRIPE_VERSION: &str = "2026-12-16.endive";

#[derive(Debug, Clone, Serialize, TS)]
pub struct PaymentGateway {
    pub id: i64,
    pub name: String,
    pub provider: String,
    pub is_active: bool,
    pub is_test_mode: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const GATEWAY_COLUMNS: &str = "id, name, provider, is_active, is_test_mode, created_at, updated_at";

fn read_gateway(row: &Row) -> twb_core::rusqlite::Result<PaymentGateway> {
    Ok(PaymentGateway {
        id: row.get(0)?,
        name: row.get(1)?,
        provider: row.get(2)?,
        is_active: row.get(3)?,
        is_test_mode: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

pub fn get_gateway(r: &Reader, id: i64) -> Result<Option<PaymentGateway>> {
    Ok(r.query_row(
        &format!("SELECT {GATEWAY_COLUMNS} FROM payment_gateways WHERE id = ?1"),
        [id],
        read_gateway,
    )
    .optional()?)
}

pub fn get_active_gateway(r: &Reader, provider: Option<&str>) -> Result<Option<PaymentGateway>> {
    match provider.filter(|p| !p.trim().is_empty()) {
        Some(provider) => Ok(r
            .query_row(
                &format!(
                    "SELECT {GATEWAY_COLUMNS} FROM payment_gateways
                     WHERE is_active = 1 AND provider = ?1 ORDER BY id LIMIT 1"
                ),
                [provider.trim()],
                read_gateway,
            )
            .optional()?),
        None => Ok(r
            .query_row(
                &format!(
                    "SELECT {GATEWAY_COLUMNS} FROM payment_gateways
                     WHERE is_active = 1 ORDER BY id LIMIT 1"
                ),
                [],
                read_gateway,
            )
            .optional()?),
    }
}

pub fn list_gateways(r: &Reader) -> Result<Vec<PaymentGateway>> {
    let mut q = r.prepare(&format!(
        "SELECT {GATEWAY_COLUMNS} FROM payment_gateways ORDER BY id"
    ))?;
    let rows = q.query_map([], read_gateway)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Fields of a gateway configuration that hold a secret and are sealed one by one. Public
/// ids such as `publishable_key`, `client_id` and `webhook_id` stay in the clear so that a
/// restore without the old key keeps them.
const SECRET_CONFIG_FIELDS: &[&str] = &["api_key", "webhook_secret", "client_secret"];

fn is_secret_field(key: &str) -> bool {
    SECRET_CONFIG_FIELDS.contains(&key) || key.ends_with("_secret")
}

fn open_config_value(r: &Reader, value: Value) -> Result<Value> {
    Ok(match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, item) in map {
                out.insert(key, open_config_value(r, item)?);
            }
            Value::Object(out)
        }
        Value::Array(list) => Value::Array(
            list.into_iter()
                .map(|item| open_config_value(r, item))
                .collect::<Result<Vec<_>>>()?,
        ),
        Value::String(text) if text.starts_with("sealed:v1:") => Value::String(r.unseal(&text)?),
        other => other,
    })
}

/// The gateway configuration, opened (never sent in a reply as it is).
pub fn gateway_config(r: &Reader, id: i64) -> Result<Value> {
    let stored: Option<String> = r
        .query_row(
            "SELECT config FROM payment_gateways WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(stored) = stored else {
        return Ok(json!({}));
    };
    // A legacy config was sealed as one whole JSON string; a current config has each secret
    // field sealed by itself.
    let parsed: Value = if stored.starts_with("sealed:v1:") {
        let open = r.unseal(&stored).unwrap_or(stored);
        serde_json::from_str(&open).unwrap_or_else(|_| json!({}))
    } else {
        serde_json::from_str(&stored).unwrap_or_else(|_| json!({}))
    };
    open_config_value(r, parsed)
}

/// Creates a gateway: each secret field of the configuration is sealed with the data folder
/// key, while the public fields stay in the clear.
pub fn create_gateway(
    tx: &Tx,
    _user: &User,
    name: &str,
    provider: &str,
    config: &Value,
    is_test_mode: bool,
) -> Result<PaymentGateway> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Enter a name for the gateway."));
    }
    let provider = provider.trim().to_lowercase();
    if !known_provider(&provider) {
        return Err(Error::field("provider", "Choose stripe, paypal or mollie."));
    }
    if provider == "paypal" {
        let webhook_id = config
            .get("webhook_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if webhook_id.is_empty() {
            return Err(Error::field(
                "webhook_id",
                "Enter the PayPal webhook ID. It is needed so payments are not lost.",
            ));
        }
    }
    let exists: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM payment_gateways WHERE name = ?1)",
        [name],
        |row| row.get(0),
    )?;
    if exists {
        return Err(Error::conflict("A gateway with this name already exists."));
    }
    let now = tx.now();
    let mut stored = config.clone();
    if let Value::Object(map) = &mut stored {
        for (key, value) in map.iter_mut() {
            if is_secret_field(key)
                && let Value::String(text) = value
                && !text.is_empty()
                && !text.starts_with("sealed:v1:")
            {
                *text = tx.seal(text)?;
            }
        }
    }
    tx.execute(
        "INSERT INTO payment_gateways (name, provider, config, is_active, is_test_mode, created_at, updated_at)
         VALUES (?1, ?2, ?3, 1, ?4, ?5, ?5)",
        params![name, provider, stored.to_string(), is_test_mode, now],
    )?;
    let id = tx.last_insert_rowid();
    let gateway = get_gateway(tx, id)?.ok_or_else(|| Error::internal("gateway not found"))?;
    tx.log(Change::created("payment_gateway", id, &gateway.name).after(&gateway))?;
    Ok(gateway)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PaymentTransaction {
    pub id: i64,
    pub invoice_id: i64,
    pub gateway_id: i64,
    pub transaction_id: String,
    pub amount: Dec4,
    pub currency: String,
    pub gateway_fee: Option<Dec4>,
    pub net_amount: Option<Dec4>,
    pub status: String,
    pub payment_method: Option<String>,
    pub error_message: Option<String>,
    pub error_code: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub processed_at: Option<Instant>,
}

const TX_COLUMNS: &str = "id, invoice_id, gateway_id, transaction_id, amount, currency,
  gateway_fee, net_amount, status, payment_method, error_message, error_code, created_at,
  updated_at, processed_at";

fn read_transaction(row: &Row) -> twb_core::rusqlite::Result<PaymentTransaction> {
    Ok(PaymentTransaction {
        id: row.get(0)?,
        invoice_id: row.get(1)?,
        gateway_id: row.get(2)?,
        transaction_id: row.get(3)?,
        amount: row.get(4)?,
        currency: row.get(5)?,
        gateway_fee: row.get(6)?,
        net_amount: row.get(7)?,
        status: row.get(8)?,
        payment_method: row.get(9)?,
        error_message: row.get(10)?,
        error_code: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        processed_at: row.get(14)?,
    })
}

pub fn get_transaction(r: &Reader, id: i64) -> Result<Option<PaymentTransaction>> {
    Ok(r.query_row(
        &format!("SELECT {TX_COLUMNS} FROM payment_transactions WHERE id = ?1"),
        [id],
        read_transaction,
    )
    .optional()?)
}

pub fn transaction_by_ref(r: &Reader, transaction_id: &str) -> Result<Option<PaymentTransaction>> {
    Ok(r.query_row(
        &format!("SELECT {TX_COLUMNS} FROM payment_transactions WHERE transaction_id = ?1"),
        [transaction_id],
        read_transaction,
    )
    .optional()?)
}

pub fn get_invoice_transactions(r: &Reader, invoice_id: i64) -> Result<Vec<PaymentTransaction>> {
    let mut q = r.prepare(&format!(
        "SELECT {TX_COLUMNS} FROM payment_transactions WHERE invoice_id = ?1 ORDER BY id"
    ))?;
    let rows = q.query_map([invoice_id], read_transaction)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Processes a payment through a gateway: a `payment_transactions` row and the bill's paid amount
/// through the bills area. Old `PaymentGatewayService.process_payment`.
pub fn process_payment(
    tx: &Tx,
    _user: &User,
    invoice_id: i64,
    gateway_id: i64,
    amount: Dec4,
    payment_method: &str,
    gateway_response: Option<&Value>,
) -> Result<PaymentTransaction> {
    let inv = bills_store::get(tx, invoice_id)?;
    if inv.status == "cancelled" {
        return Err(
            Error::conflict("Invoice is cancelled; payments cannot be recorded on it.")
                .with("code", "invoice_cancelled"),
        );
    }
    let gateway = get_gateway(tx, gateway_id)?
        .filter(|g| g.is_active)
        .ok_or_else(|| Error::invalid("Payment gateway not found or inactive."))?;
    let now = tx.now();
    let reference = format!("{}_{}_{}", gateway.provider, invoice_id, now.unix());
    tx.execute(
        "INSERT INTO payment_transactions (invoice_id, gateway_id, transaction_id, amount, currency,
           status, payment_method, gateway_response, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'processing', ?6, ?7, ?8, ?8)",
        params![
            invoice_id,
            gateway_id,
            reference,
            amount,
            inv.currency_code,
            payment_method,
            gateway_response.map(Value::to_string),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let new_paid = inv.amount_paid.add(amount)?;
    let settled = bill_status::settle(tx, invoice_id, Some(new_paid), None)?;
    tx.log(Change::created(
        "payment_transaction",
        id,
        format!("Transaction {reference}"),
    ))?;
    tx.event_for(
        "payment.processed",
        json!({
            "id": id,
            "transaction_id": id,
            "invoice_id": invoice_id,
            "amount": amount,
            "gateway": gateway.provider,
        }),
        &invoice_audience(&settled),
    )?;
    get_transaction(tx, id)?.ok_or_else(|| Error::internal("transaction not found"))
}

/// Old `CheckoutService._ensure_transaction`: makes the transaction row for a webhook when the
/// checkout had not made one, without moving the bill's paid amount (the ledger row does that).
/// Returns true when it made a new row.
#[allow(clippy::too_many_arguments)]
pub fn ensure_transaction(
    tx: &Tx,
    gateway_id: i64,
    provider: &str,
    invoice_id: i64,
    transaction_id: &str,
    amount: Dec4,
    currency: &str,
    raw: &Value,
) -> Result<bool> {
    let invoice =
        bills_store::find(tx, invoice_id)?.ok_or_else(|| Error::not_found("Invoice not found"))?;
    if transaction_by_ref(tx, transaction_id)?.is_some() {
        return Ok(false);
    }
    let now = tx.now();
    let response = (!raw.is_null()).then(|| raw.to_string());
    tx.execute(
        "INSERT INTO payment_transactions (invoice_id, gateway_id, transaction_id, amount, currency,
           status, payment_method, gateway_response, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'processing', ?6, ?7, ?8, ?8)",
        params![
            invoice.id,
            gateway_id,
            transaction_id,
            amount,
            currency.to_uppercase(),
            provider,
            response,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    // No gateway_response in the log: it can carry payer details.
    tx.log(Change::created(
        "payment_transaction",
        id,
        format!("Transaction {transaction_id}"),
    ))?;
    Ok(true)
}

/// Updates a gateway transaction (typically from a webhook). Old
/// `PaymentGatewayService.update_transaction_status`.
pub fn update_transaction_status(
    tx: &Tx,
    transaction_id: &str,
    status: &str,
    gateway_response: Option<&Value>,
    error_message: Option<&str>,
    error_code: Option<&str>,
) -> Result<PaymentTransaction> {
    let before = transaction_by_ref(tx, transaction_id)?
        .ok_or_else(|| Error::not_found("Transaction not found."))?;
    let now = tx.now();
    let decimals = twb_core::currency_decimals(&before.currency);
    let mut fee = before.gateway_fee;
    let mut net = before.net_amount;
    if let Some(response) = gateway_response {
        if let Some(value) = response.get("fee")
            && let Ok(parsed) = serde_json::from_value::<Dec4>(value.clone())
        {
            fee = Some(parsed.round_to(decimals)?);
        }
        if let Some(value) = response.get("net_amount")
            && let Ok(parsed) = serde_json::from_value::<Dec4>(value.clone())
        {
            net = Some(parsed.round_to(decimals)?);
        }
    }
    tx.execute(
        "UPDATE payment_transactions SET status = ?1, processed_at = ?2, updated_at = ?2,
           gateway_response = coalesce(?3, gateway_response), gateway_fee = ?4, net_amount = ?5,
           error_message = coalesce(?6, error_message), error_code = coalesce(?7, error_code)
         WHERE id = ?8",
        params![
            status,
            now,
            gateway_response.map(Value::to_string),
            fee,
            net,
            error_message,
            error_code,
            before.id
        ],
    )?;
    let inv = bills_store::get(tx, before.invoice_id)?;
    if status == "completed" && before.status != "completed" && inv.payment_date.is_none() {
        let today = tx.today()?;
        twb_bills::import::set_payment_state(
            tx,
            inv.id,
            inv.amount_paid,
            &inv.payment_status,
            Some(today),
            Some("Gateway payment received"),
        )?;
    }
    let after =
        get_transaction(tx, before.id)?.ok_or_else(|| Error::internal("transaction not found"))?;
    tx.log(
        Change::updated(
            "payment_transaction",
            before.id,
            format!("Transaction {transaction_id}"),
        )
        .before(&before)
        .after(&after),
    )?;
    let inv = bills_store::get(tx, before.invoice_id)?;
    if status == "completed" {
        tx.event_for(
            "payment.processed",
            json!({
                "id": after.id,
                "transaction_id": after.id,
                "invoice_id": after.invoice_id,
                "amount": after.amount,
            }),
            &invoice_audience(&inv),
        )?;
        if !matches!(inv.status.as_str(), "cancelled" | "written_off")
            && matches!(inv.payment_status.as_str(), "fully_paid" | "overpaid")
        {
            tx.event_for(
                "invoice.paid",
                json!({
                    "id": inv.id,
                    "invoice_id": inv.id,
                    "invoice_number": inv.invoice_number,
                    "status": inv.status,
                    "payment_status": inv.payment_status,
                    "client_id": inv.client_id,
                    "project_id": inv.project_id,
                    "transaction_id": after.id,
                }),
                &invoice_audience(&inv),
            )?;
        }
    } else if status == "failed" {
        tx.event_for(
            "payment.failed",
            json!({
                "id": after.id,
                "transaction_id": after.id,
                "invoice_id": after.invoice_id,
                "error": error_message,
            }),
            &invoice_audience(&inv),
        )?;
    }
    Ok(after)
}

/// The old `CheckoutService._ensure_payment_ledger`: one payment row for a gateway transaction.
pub fn ensure_payment_ledger(
    tx: &Tx,
    user: &User,
    webhook_transaction_id: &str,
    invoice_id: i64,
    amount: Dec4,
    currency: &str,
    provider: &str,
) -> Result<Option<Payment>> {
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM payments WHERE gateway_transaction_id = ?1",
            [webhook_transaction_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(Some(store::get(tx, id)?));
    }
    let inv = bills_store::find(tx, invoice_id)?;
    let Some(inv) = inv else {
        return Ok(None);
    };
    let created = store::create(
        tx,
        user,
        NewPayment {
            invoice_id,
            amount,
            currency: Some(currency.to_uppercase()),
            method: Some(provider.to_owned()),
            reference: Some(webhook_transaction_id.to_owned()),
            status: Some("completed".into()),
            gateway_transaction_id: Some(webhook_transaction_id.to_owned()),
            received_by: Some(inv.created_by),
            allow_closed_bill: true,
            ..NewPayment::default()
        },
    )?;
    Ok(Some(created.payment))
}

// ---------------------------------------------------------------------------------------------
// Providers (old app/payments/base.py and registry.py)
// ---------------------------------------------------------------------------------------------

pub type ProviderFuture<'a> = Pin<Box<dyn Future<Output = Result<Value>> + Send + 'a>>;

/// The payment provider plugin interface.
pub trait PaymentProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn is_test_mode(&self) -> bool;
    fn refund<'a>(
        &'a self,
        app: &'a App,
        gateway_transaction_id: &'a str,
        amount: Dec4,
        currency: &'a str,
        reason: Option<&'a str>,
    ) -> ProviderFuture<'a>;
}

pub struct StripeProvider {
    api_key: String,
    test_mode: bool,
}

impl PaymentProvider for StripeProvider {
    fn provider_name(&self) -> &str {
        "stripe"
    }

    fn is_test_mode(&self) -> bool {
        self.test_mode
    }

    fn refund<'a>(
        &'a self,
        app: &'a App,
        gateway_transaction_id: &'a str,
        amount: Dec4,
        currency: &'a str,
        reason: Option<&'a str>,
    ) -> ProviderFuture<'a> {
        Box::pin(async move {
            stripe_refund(
                app,
                &self.api_key,
                gateway_transaction_id,
                amount,
                currency,
                reason,
            )
            .await
        })
    }
}

/// Makes a provider from its name and the opened configuration (registered by areas above
/// `payments`, such as `onlinepay` for PayPal and Mollie).
pub type ProviderFactory = fn(&Value, bool) -> Result<Box<dyn PaymentProvider>>;

fn extra_providers() -> &'static Mutex<HashMap<String, ProviderFactory>> {
    static EXTRA: OnceLock<Mutex<HashMap<String, ProviderFactory>>> = OnceLock::new();
    EXTRA.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Adds a provider to the registry. The area that owns the provider calls this when it is set up.
pub fn register_provider(name: &str, factory: ProviderFactory) {
    extra_providers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name.trim().to_lowercase(), factory);
}

fn known_provider(name: &str) -> bool {
    name == "stripe"
        || extra_providers()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(name)
}

/// The payment provider registry: a provider from its name and the opened configuration.
pub fn get_provider(
    name: &str,
    config: &Value,
    is_test_mode: bool,
) -> Result<Box<dyn PaymentProvider>> {
    let name = name.trim().to_lowercase();
    if name == "stripe" {
        return Ok(Box::new(StripeProvider {
            api_key: config
                .get("api_key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            test_mode: is_test_mode,
        }));
    }
    let factory = extra_providers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&name)
        .copied();
    match factory {
        Some(factory) => factory(config, is_test_mode),
        None => Err(Error::invalid(format!(
            "Unsupported payment provider: {name}"
        ))),
    }
}

// ---------------------------------------------------------------------------------------------
// Stripe HTTP (docs read on 2026-12-26, see tools/services/stripe/SOURCE.md)
// ---------------------------------------------------------------------------------------------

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

fn stripe_request(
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

async fn stripe_reply(app: &App, request: http::Request) -> Result<Value> {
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

/// `StripeIntegration.create_payment_intent`: a PaymentIntent for the invoice.
pub async fn create_payment_intent(
    app: &App,
    api_key: &str,
    amount: Dec4,
    currency: &str,
    invoice_id: i64,
    description: Option<&str>,
    metadata: Option<&Value>,
) -> Result<Value> {
    let mut pairs = vec![
        (
            "amount".to_owned(),
            rules::to_stripe_amount(amount, currency)?.to_string(),
        ),
        ("currency".to_owned(), currency.to_lowercase()),
        ("metadata[invoice_id]".to_owned(), invoice_id.to_string()),
    ];
    if let Some(description) = description.filter(|d| !d.trim().is_empty()) {
        pairs.push(("description".to_owned(), description.trim().to_owned()));
    }
    if let Some(Value::Object(map)) = metadata {
        for (key, value) in map {
            if key == "invoice_id" {
                continue;
            }
            let text = match value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            pairs.push((format!("metadata[{key}]"), text));
        }
    }
    let url = format!("{STRIPE_BASE}/v1/payment_intents");
    let request = stripe_request(http::Method::POST, url, api_key, Some(form(&pairs)));
    stripe_reply(app, request).await
}

/// `StripeIntegration.get_payment_intent`: one PaymentIntent by its id.
pub async fn get_payment_intent(
    app: &App,
    api_key: &str,
    payment_intent_id: &str,
) -> Result<Value> {
    let id: String = payment_intent_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let url = format!("{STRIPE_BASE}/v1/payment_intents/{id}");
    let request = stripe_request(http::Method::GET, url, api_key, None);
    stripe_reply(app, request).await
}

/// A refund through Stripe's Refunds API (`POST /v1/refunds`).
pub async fn stripe_refund(
    app: &App,
    api_key: &str,
    payment_intent: &str,
    amount: Dec4,
    currency: &str,
    reason: Option<&str>,
) -> Result<Value> {
    let mut pairs = vec![
        ("payment_intent".to_owned(), payment_intent.to_owned()),
        (
            "amount".to_owned(),
            rules::to_stripe_amount(amount, currency)?.to_string(),
        ),
    ];
    if let Some(reason) = reason.filter(|r| !r.trim().is_empty()) {
        pairs.push(("reason".to_owned(), "requested_by_customer".to_owned()));
        pairs.push((
            "metadata[reason]".to_owned(),
            reason.trim().chars().take(500).collect::<String>(),
        ));
    }
    let url = format!("{STRIPE_BASE}/v1/refunds");
    let request = stripe_request(http::Method::POST, url, api_key, Some(form(&pairs)));
    stripe_reply(app, request).await
}

/// The gateway the refund route looks for, and its provider ready to refund a payment.
pub async fn provider_refund(
    app: &App,
    gateway: &PaymentGateway,
    config: &Value,
    payment: &Payment,
    reason: Option<&str>,
) -> Result<Value> {
    let provider = get_provider(&gateway.provider, config, gateway.is_test_mode)?;
    let transaction = payment.gateway_transaction_id.as_deref().unwrap_or("");
    provider
        .refund(
            app,
            transaction,
            payment.amount,
            payment.currency.as_deref().unwrap_or("EUR"),
            reason,
        )
        .await
}

/// Finds the active gateway of a provider and opens its configuration.
pub fn active_gateway_with_config(
    r: &Reader,
    provider: &str,
) -> Result<Option<(PaymentGateway, Value)>> {
    let Some(gateway) = get_active_gateway(r, Some(provider))? else {
        return Ok(None);
    };
    let config = gateway_config(r, gateway.id)?;
    Ok(Some((gateway, config)))
}

/// The bill of a payment, for the refund path.
pub fn invoice_of(r: &Reader, invoice_id: i64) -> Result<Invoice> {
    bills_store::get(r, invoice_id)
}
