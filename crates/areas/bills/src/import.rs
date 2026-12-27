//! Public functions other areas call to change a bill without SQL of their own:
//! - `import_invoice`: a bill with its lines from another program (Harvest), with no mail, no
//!   notices, no events and no status change; the given status is written as it is. It logs.
//! - `set_payment_state`: the paid amount and the payment status of an imported bill, without a
//!   status change, a notice or a mail. It logs.
//! - `set_late_fee`: the late fee of a reminder level. It logs.
//! - `record_mail`: one line of the e-mail history of a bill.
//! - `clear_recurring_link`: a repeating bill that was removed lets go of the bills it made.

use twb_core::rusqlite::params;
use twb_core::{Change, Date, Dec4, Instant, Result, Tx};

use crate::store::{self, Invoice};

/// One line of an imported bill.
#[derive(Debug, Clone)]
pub struct ImportLine {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub tax_rate: Option<Dec4>,
    pub tax2_applies: bool,
    pub position: i64,
}

/// A bill of another program, as it is imported.
#[derive(Debug, Clone)]
pub struct ImportInvoice {
    pub invoice_number: String,
    pub printed_number: Option<String>,
    pub project_id: Option<i64>,
    pub client_name: String,
    pub due_date: Date,
    pub created_by: i64,
    pub client_id: i64,
    pub client_address: Option<String>,
    pub buyer_reference: Option<String>,
    pub issue_date: Date,
    pub notes: Option<String>,
    pub tax_rate: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub tax2_amount: Dec4,
    pub currency_code: String,
    pub discount_percent: Dec4,
    pub discount_amount: Dec4,
    pub subtotal: Dec4,
    pub tax_amount: Dec4,
    pub total_amount: Dec4,
    pub status: String,
    pub period_start: Option<Date>,
    pub period_end: Option<Date>,
    pub reminder_policy_id: Option<i64>,
    pub integration_metadata: Option<String>,
    /// When it was made; `None`: now.
    pub created_at: Option<Instant>,
    /// The sentence of the activity log; `None`: "Imported".
    pub description: Option<String>,
    pub lines: Vec<ImportLine>,
}

/// Writes an imported bill with its lines. No mail, no notices, no events and no status change:
/// the status of the import is written as it is. Writes a log entry.
pub fn import_invoice(tx: &Tx, new: &ImportInvoice) -> Result<Invoice> {
    let now = tx.now();
    let created_at = new.created_at.unwrap_or(now);
    tx.execute(
        "INSERT INTO invoices (invoice_number, project_id, client_name, due_date, created_by, client_id,
             client_address, buyer_reference, issue_date, notes, tax_rate, tax2_rate, tax2_compound,
             tax2_amount, currency_code, discount_percent, discount_amount, subtotal, tax_amount,
             total_amount, amount_paid, payment_status, status, period_start, period_end, printed_number,
             reminder_policy_id, created_at, updated_at, integration_metadata)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19,
             ?20, 0, 'unpaid', ?21, ?22, ?23, ?24, ?25, ?26, ?26, ?27)",
        params![
            new.invoice_number,
            new.project_id,
            new.client_name,
            new.due_date,
            new.created_by,
            new.client_id,
            new.client_address,
            new.buyer_reference,
            new.issue_date,
            new.notes,
            new.tax_rate,
            new.tax2_rate,
            new.tax2_compound,
            new.tax2_amount,
            new.currency_code,
            new.discount_percent,
            new.discount_amount,
            new.subtotal,
            new.tax_amount,
            new.total_amount,
            new.status,
            new.period_start,
            new.period_end,
            new.printed_number,
            new.reminder_policy_id,
            created_at,
            new.integration_metadata
        ],
    )?;
    let id = tx.last_insert_rowid();
    for line in &new.lines {
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount,
                 tax_rate, tax2_applies, position, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                line.description,
                line.quantity,
                line.unit_price,
                line.total_amount,
                line.tax_rate,
                line.tax2_applies,
                line.position,
                now
            ],
        )?;
    }
    let inv = store::get(tx, id)?;
    tx.log(
        Change::created("invoice", id, &inv.invoice_number)
            .describe(
                new.description
                    .clone()
                    .unwrap_or_else(|| "Imported".to_owned()),
            )
            .after(&inv),
    )?;
    Ok(inv)
}

/// The paid amount, payment status and payment day of an imported bill. No status change, no
/// notice and no mail; writes a log entry.
pub fn set_payment_state(
    tx: &Tx,
    invoice_id: i64,
    amount_paid: Dec4,
    payment_status: &str,
    payment_date: Option<Date>,
    description: Option<&str>,
) -> Result<Invoice> {
    let before = store::get(tx, invoice_id)?;
    let now = tx.now();
    match payment_date {
        Some(day) => tx.execute(
            "UPDATE invoices SET amount_paid = ?1, payment_status = ?2, payment_date = ?3, updated_at = ?4 WHERE id = ?5",
            params![amount_paid, payment_status, day, now, invoice_id],
        )?,
        None => tx.execute(
            "UPDATE invoices SET amount_paid = ?1, payment_status = ?2, updated_at = ?3 WHERE id = ?4",
            params![amount_paid, payment_status, now, invoice_id],
        )?,
    };
    let after = store::get(tx, invoice_id)?;
    let changed = after.amount_paid != before.amount_paid
        || after.payment_status != before.payment_status
        || after.payment_date != before.payment_date;
    if changed {
        tx.log(
            Change::updated("invoice", invoice_id, &after.invoice_number)
                .before(&before)
                .after(&after)
                .describe(
                    description
                        .map(str::to_owned)
                        .unwrap_or_else(|| "Payment state imported".to_owned()),
                ),
        )?;
    }
    Ok(after)
}

/// Adds the late fee of a reminder level to a bill. No status change and no mail; writes a log
/// entry with `note`.
pub fn set_late_fee(
    tx: &Tx,
    invoice_id: i64,
    late_fee_amount: Dec4,
    note: impl Into<String>,
) -> Result<Invoice> {
    let before = store::get(tx, invoice_id)?;
    tx.execute(
        "UPDATE invoices SET late_fee_amount = ?1, updated_at = ?2 WHERE id = ?3",
        params![late_fee_amount, tx.now(), invoice_id],
    )?;
    let after = store::get(tx, invoice_id)?;
    tx.log(
        Change::updated("invoice", invoice_id, &after.invoice_number)
            .before(&before)
            .after(&after)
            .describe(note),
    )?;
    Ok(after)
}

/// One line of the e-mail history of a bill.
#[derive(Debug, Clone)]
pub struct MailRecord {
    pub invoice_id: i64,
    pub recipient_email: String,
    pub subject: String,
    pub sent_at: Option<Instant>,
    pub sent_by: i64,
    /// `sent` when not given.
    pub status: Option<String>,
}

/// Writes one line of the e-mail history of a bill and gives its id.
pub fn record_mail(tx: &Tx, mail: &MailRecord) -> Result<i64> {
    let sent_at = mail.sent_at.unwrap_or_else(|| tx.now());
    let status = mail.status.as_deref().unwrap_or("sent");
    tx.execute(
        "INSERT INTO invoice_emails (invoice_id, recipient_email, subject, sent_at, sent_by,
             status, opened_count, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?4, ?4)",
        params![
            mail.invoice_id,
            mail.recipient_email,
            mail.subject,
            sent_at,
            mail.sent_by,
            status
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// A repeating bill that was removed lets go of the bills it made. Gives the number of bills.
pub fn clear_recurring_link(tx: &Tx, recurring_invoice_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE invoices SET recurring_invoice_id = NULL WHERE recurring_invoice_id = ?1",
        [recurring_invoice_id],
    )?)
}
