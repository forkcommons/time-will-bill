//! Reads and writes for online payment: the gateway list and the table of webhook events already
//! counted.

use twb_bills::store::Invoice;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Dec4, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User, list};
use twb_payments::gateway::PaymentGateway;

/// One page of the gateway configurations (old `GET /payment-gateways`).
pub fn gateways(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<PaymentGateway>> {
    const SPEC: ListSpec = ListSpec {
        select: "id, name, provider, is_active, is_test_mode, created_at, updated_at",
        from: "payment_gateways",
        sort: &[
            ("id", "id"),
            ("name", "name"),
            ("provider", "provider"),
            ("is_active", "is_active"),
            ("is_test_mode", "is_test_mode"),
            ("created_at", "created_at"),
        ],
        default_sort: "id",
        search: &["name", "provider"],
        ..ListSpec::DEFAULT
    };
    list(r, user, &SPEC, query, Filter::new(), read_gateway)
}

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

/// The bill when this person may see it, else 404. It is the old staff check on `/invoices/<id>/pay`.
pub fn invoice_visible(r: &Reader, user: &User, invoice_id: i64) -> Result<Invoice> {
    twb_bills::store::visible(r, user, invoice_id)
}

/// True when this webhook event was counted before.
pub fn event_seen(r: &Reader, key: &str) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM onlinepay_webhook_events WHERE event_key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Keeps that this webhook event counts. Called in the same transaction as the payment it makes.
pub fn remember_event(
    tx: &Tx,
    key: &str,
    gateway_id: i64,
    provider: &str,
    event_type: Option<&str>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO onlinepay_webhook_events (event_key, gateway_id, provider, event_type, received_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![key, gateway_id, provider, event_type, tx.now()],
    )?;
    Ok(())
}

/// One checkout session for a bill that is still starting or open.
#[derive(Debug, Clone)]
pub struct CheckoutSession {
    pub id: i64,
    pub gateway_id: i64,
    pub provider: String,
    pub amount: Dec4,
    pub currency: String,
    pub success_url: String,
    pub cancel_url: String,
    pub session_id: Option<String>,
    pub url: Option<String>,
    pub status: String,
    pub created_at: Instant,
    pub expires_at: Instant,
}

const SESSION_COLUMNS: &str = "id, gateway_id, provider, amount, currency, success_url, cancel_url,
  session_id, url, status, created_at, expires_at";

fn read_session(row: &Row) -> twb_core::rusqlite::Result<CheckoutSession> {
    Ok(CheckoutSession {
        id: row.get(0)?,
        gateway_id: row.get(1)?,
        provider: row.get(2)?,
        amount: row.get(3)?,
        currency: row.get(4)?,
        success_url: row.get(5)?,
        cancel_url: row.get(6)?,
        session_id: row.get(7)?,
        url: row.get(8)?,
        status: row.get(9)?,
        created_at: row.get(10)?,
        expires_at: row.get(11)?,
    })
}

/// The starting or open checkout session of a bill, when there is one.
pub fn open_session(r: &Reader, invoice_id: i64) -> Result<Option<CheckoutSession>> {
    Ok(r.query_row(
        &format!(
            "SELECT {SESSION_COLUMNS} FROM onlinepay_checkout_sessions
             WHERE invoice_id = ?1 AND status IN ('starting', 'open') ORDER BY id DESC LIMIT 1"
        ),
        [invoice_id],
        read_session,
    )
    .optional()?)
}

/// True when the bill has any checkout session row (open, replaced, paid or failed).
pub fn has_sessions(r: &Reader, invoice_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM onlinepay_checkout_sessions WHERE invoice_id = ?1)",
        [invoice_id],
        |row| row.get(0),
    )?)
}

/// Reserves the one open checkout slot of a bill before the gateway is called.
#[allow(clippy::too_many_arguments)]
pub fn reserve_session(
    tx: &Tx,
    invoice_id: i64,
    gateway_id: i64,
    provider: &str,
    amount: Dec4,
    currency: &str,
    success_url: &str,
    cancel_url: &str,
    now: Instant,
    expires_at: Instant,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO onlinepay_checkout_sessions (invoice_id, gateway_id, provider, amount, currency,
           success_url, cancel_url, status, created_at, updated_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'starting', ?8, ?8, ?9)",
        params![
            invoice_id,
            gateway_id,
            provider,
            amount,
            currency,
            success_url,
            cancel_url,
            now,
            expires_at
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Marks a reservation that had expired as no longer open.
pub fn expire_session(tx: &Tx, id: i64, now: Instant) -> Result<()> {
    tx.execute(
        "UPDATE onlinepay_checkout_sessions SET status = 'expired', updated_at = ?1
         WHERE id = ?2 AND status IN ('starting', 'open')",
        params![now, id],
    )?;
    Ok(())
}

/// The gateway gave a checkout URL: the session is open and may be reused. False when the row
/// was no longer `starting` (a payment arrived while the gateway call was out).
pub fn mark_session_open(
    tx: &Tx,
    id: i64,
    session_id: Option<&str>,
    url: &str,
    now: Instant,
    expires_at: Instant,
) -> Result<bool> {
    let changed = tx.execute(
        "UPDATE onlinepay_checkout_sessions SET status = 'open', session_id = ?1, url = ?2,
           updated_at = ?3, expires_at = ?4 WHERE id = ?5 AND status = 'starting'",
        params![session_id, url, now, expires_at, id],
    )?;
    Ok(changed > 0)
}

/// The gateway call failed: the slot is free again for a new try.
pub fn mark_session_failed(tx: &Tx, id: i64, now: Instant) -> Result<()> {
    tx.execute(
        "UPDATE onlinepay_checkout_sessions SET status = 'failed', updated_at = ?1
         WHERE id = ?2 AND status = 'starting'",
        params![now, id],
    )?;
    Ok(())
}

/// Marks the checkout session of a bill that the confirmed payment belongs to by its gateway
/// id (a Stripe Checkout Session id, a Mollie payment id or a PayPal order id). Returns how many
/// rows matched; zero means the event names no checkout session we know.
pub fn mark_session_paid_by_ref(
    tx: &Tx,
    invoice_id: i64,
    session_id: &str,
    now: Instant,
) -> Result<usize> {
    let changed = tx.execute(
        "UPDATE onlinepay_checkout_sessions SET status = 'paid', updated_at = ?1
         WHERE invoice_id = ?2 AND session_id = ?3",
        params![now, invoice_id, session_id],
    )?;
    Ok(changed)
}

/// A payment was confirmed on the bill: its open checkout session is no longer open.
pub fn close_open_sessions(tx: &Tx, invoice_id: i64, now: Instant) -> Result<()> {
    tx.execute(
        "UPDATE onlinepay_checkout_sessions SET status = 'paid', updated_at = ?1
         WHERE invoice_id = ?2 AND status IN ('starting', 'open')",
        params![now, invoice_id],
    )?;
    Ok(())
}

/// Closes open checkout sessions for a specific provider when a webhook without a session id
/// (such as Stripe `payment_intent.succeeded`) confirms payment.
pub fn close_open_sessions_for_provider(
    tx: &Tx,
    invoice_id: i64,
    provider: &str,
    now: Instant,
) -> Result<()> {
    tx.execute(
        "UPDATE onlinepay_checkout_sessions SET status = 'paid', updated_at = ?1
         WHERE invoice_id = ?2 AND provider = ?3 AND status IN ('starting', 'open')",
        params![now, invoice_id, provider],
    )?;
    Ok(())
}

/// Marks any remaining open checkout sessions expired after the bill is fully paid by another
/// session.
pub fn expire_open_sessions(tx: &Tx, invoice_id: i64, now: Instant) -> Result<()> {
    tx.execute(
        "UPDATE onlinepay_checkout_sessions SET status = 'expired', updated_at = ?1
         WHERE invoice_id = ?2 AND status IN ('starting', 'open')",
        params![now, invoice_id],
    )?;
    Ok(())
}
