//! Public import function for credit notes: writes the note and its lines with a log entry only.
//! Import mode: no event, no mail, no notice and no change of the bill (a full credit does not
//! cancel the bill here).

use twb_core::rusqlite::params;
use twb_core::{Change, Date, Dec4, Error, Instant, Result, Tx};

use crate::store::{self, CreditNote};

/// One line of an imported credit note.
#[derive(Debug, Clone)]
pub struct ImportCreditItem {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub tax_rate: Option<Dec4>,
    pub tax2_applies: bool,
    pub vat_category: Option<String>,
    pub discount_percent: Dec4,
    pub discount_amount: Dec4,
    pub position: i64,
    pub invoice_item_id: Option<i64>,
    pub created_at: Option<Instant>,
}

/// A credit note of another program, as it is imported.
#[derive(Debug, Clone)]
pub struct ImportCreditNote {
    pub invoice_id: i64,
    pub credit_number: String,
    pub amount: Dec4,
    pub reason: Option<String>,
    pub created_by: i64,
    pub status: Option<String>,
    pub issue_date: Option<Date>,
    pub currency_code: String,
    pub subtotal: Dec4,
    pub tax_amount: Dec4,
    pub tax2_amount: Dec4,
    pub total_amount: Dec4,
    pub tax_rate: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub vat_category: Option<String>,
    pub notes: Option<String>,
    pub created_at: Option<Instant>,
    /// The sentence of the activity log; `None`: "Imported".
    pub description: Option<String>,
    pub items: Vec<ImportCreditItem>,
}

/// Writes an imported credit note and its lines. No event, no mail, no notice and no change of the
/// bill. Writes a log entry.
pub fn import_credit_note(tx: &Tx, new: &ImportCreditNote) -> Result<CreditNote> {
    if twb_bills::store::find(tx, new.invoice_id)?.is_none() {
        return Err(Error::not_found("Invoice not found"));
    }
    let now = tx.now();
    let created_at = new.created_at.unwrap_or(now);
    let status = new
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("draft");
    tx.execute(
        "INSERT INTO credit_notes (invoice_id, credit_number, amount, reason, created_by, created_at,
             updated_at, status, issue_date, currency_code, subtotal, tax_amount, tax2_amount,
             total_amount, tax_rate, tax2_rate, tax2_compound, vat_category, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            new.invoice_id,
            new.credit_number,
            new.amount,
            new.reason,
            new.created_by,
            created_at,
            status,
            new.issue_date,
            new.currency_code,
            new.subtotal,
            new.tax_amount,
            new.tax2_amount,
            new.total_amount,
            new.tax_rate,
            new.tax2_rate,
            new.tax2_compound,
            new.vat_category,
            new.notes
        ],
    )?;
    let id = tx.last_insert_rowid();
    for item in &new.items {
        tx.execute(
            "INSERT INTO credit_note_items (credit_note_id, description, quantity, unit_price,
                 total_amount, tax_rate, tax2_applies, vat_category, discount_percent, discount_amount,
                 position, invoice_item_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id,
                item.description,
                item.quantity,
                item.unit_price,
                item.total_amount,
                item.tax_rate,
                item.tax2_applies,
                item.vat_category,
                item.discount_percent,
                item.discount_amount,
                item.position,
                item.invoice_item_id,
                item.created_at.unwrap_or(now)
            ],
        )?;
    }
    let note = store::get(tx, id)?;
    tx.log(
        Change::created("credit_note", id, &note.credit_number)
            .describe(
                new.description
                    .clone()
                    .unwrap_or_else(|| "Imported".to_owned()),
            )
            .after(&note),
    )?;
    Ok(note)
}
