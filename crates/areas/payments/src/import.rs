//! Public import function for payments: writes the payment row and a log entry only.
//! Import mode: no receipt mail, no notice to the client portal, no events and no change of the
//! bill's paid state (`twb_bills::status::settle` is not called).

use twb_core::rusqlite::params;
use twb_core::{Change, Date, Dec4, Error, Instant, Result, Tx};

use crate::store::{self, Payment};

/// A payment of another program, as it is imported.
#[derive(Debug, Clone)]
pub struct ImportPayment {
    pub invoice_id: i64,
    pub amount: Dec4,
    pub currency: Option<String>,
    pub payment_date: Date,
    pub method: Option<String>,
    pub reference: Option<String>,
    pub notes: Option<String>,
    /// `completed` when not given.
    pub status: Option<String>,
    pub received_by: Option<i64>,
    pub gateway_transaction_id: Option<String>,
    pub gateway_fee: Option<Dec4>,
    /// The amount after the fee. `None`: the amount.
    pub net_amount: Option<Dec4>,
    pub created_at: Option<Instant>,
    /// The sentence of the activity log; `None`: "Imported".
    pub description: Option<String>,
}

/// Writes an imported payment. No mail, no notice, no event and no bill settlement (the caller
/// sets the bill's paid state through the bills area). Writes a log entry.
pub fn import_payment(tx: &Tx, new: &ImportPayment) -> Result<Payment> {
    let inv = twb_bills::store::find(tx, new.invoice_id)?
        .ok_or_else(|| Error::not_found("Invoice not found"))?;
    let status = new
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("completed");
    let created_at = new.created_at.unwrap_or_else(|| tx.now());
    let decimals = twb_core::currency_decimals(
        new.currency
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or(inv.currency_code.as_str()),
    );
    let amount = new.amount.round_to(decimals)?;
    let gateway_fee = new
        .gateway_fee
        .map(|fee| fee.round_to(decimals))
        .transpose()?;
    let net_amount = new
        .net_amount
        .map(|net| net.round_to(decimals))
        .transpose()?
        .or(Some(amount));
    tx.execute(
        "INSERT INTO payments (invoice_id, amount, currency, payment_date, method, reference, notes,
             status, received_by, gateway_transaction_id, gateway_fee, net_amount, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        params![
            new.invoice_id,
            amount,
            new.currency,
            new.payment_date,
            new.method,
            new.reference,
            new.notes,
            status,
            new.received_by,
            new.gateway_transaction_id,
            gateway_fee,
            net_amount,
            created_at
        ],
    )?;
    let id = tx.last_insert_rowid();
    let payment = store::get(tx, id)?;
    tx.log(
        Change::created(
            "payment",
            id,
            format!("Payment for invoice {}", inv.invoice_number),
        )
        .describe(
            new.description
                .clone()
                .unwrap_or_else(|| "Imported".to_owned()),
        )
        .after(&payment),
    )?;
    Ok(payment)
}
