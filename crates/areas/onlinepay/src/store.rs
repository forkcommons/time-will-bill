//! Reads and writes for online payment: the gateway list, the table of webhook events already
//! counted, and the transaction row that the old `CheckoutService._ensure_transaction` made.

use twb_bills::store::Invoice;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::Value;
use twb_core::{
    Change, Dec4, Error, Filter, ListQuery, ListSpec, Page, Reader, Result, Tx, User, list,
};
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

/// Old `CheckoutService._ensure_transaction`: makes the transaction row for a webhook when the
/// checkout had not made one. Returns true when it made a new row.
///
/// The `payment_transactions` table belongs to the `payments` area. Its public functions cannot
/// make this row without also bumping the bill's paid amount, which the payment row does later.
/// So this inserts the row itself, as the old service did, with no amount change on the bill.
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
    let invoice = twb_bills::store::find(tx, invoice_id)?
        .ok_or_else(|| Error::not_found("Invoice not found"))?;
    if twb_payments::gateway::transaction_by_ref(tx, transaction_id)?.is_some() {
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
