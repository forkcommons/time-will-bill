//! Reads and writes for online payment: the gateway list and the table of webhook events already
//! counted.

use twb_bills::store::Invoice;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Filter, ListQuery, ListSpec, Page, Reader, Result, Tx, User, list};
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
