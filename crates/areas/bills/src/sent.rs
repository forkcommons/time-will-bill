//! What went to the client is kept: the e-mailed file, or, for a bill only marked as sent or
//! issued, what it said at that moment.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Dec4, Error, Instant, Reader, Result, Tx};

use crate::store::Invoice;

#[derive(Debug, Clone, Serialize, TS)]
pub struct SentCopy {
    pub id: i64,
    pub number: String,
    pub total_amount: Dec4,
    pub currency_code: String,
    /// `issued`, `sent`, `paid` or `email`.
    pub how: String,
    pub created_at: Instant,
}

fn insert(
    tx: &Tx,
    inv: &Invoice,
    how: &str,
    pdf: Option<&[u8]>,
    doc: Option<String>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO invoice_sent_copies (invoice_id, pdf, doc, number, total_amount, currency_code,
           how, created_by, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            inv.id,
            pdf,
            doc,
            inv.display_number(),
            inv.total_amount,
            inv.currency_code,
            how,
            tx.actor().user_id,
            tx.now()
        ],
    )?;
    Ok(())
}

/// Keeps what the bill says now.
pub fn keep(tx: &Tx, inv: &Invoice, how: &str) -> Result<()> {
    let doc = crate::pdf::collect(tx, inv.id, false)?.doc;
    insert(
        tx,
        inv,
        how,
        None,
        Some(twb_core::serde_json::to_string(&doc)?),
    )
}

/// Keeps the file that was e-mailed.
pub fn keep_file(tx: &Tx, inv: &Invoice, pdf: &[u8]) -> Result<()> {
    insert(tx, inv, "email", Some(pdf), None)
}

pub fn list(r: &Reader, invoice: i64) -> Result<Vec<SentCopy>> {
    let mut q = r.prepare(
        "SELECT id, number, total_amount, currency_code, how, created_at FROM invoice_sent_copies
         WHERE invoice_id = ?1 ORDER BY id DESC",
    )?;
    let rows = q.query_map([invoice], |x| {
        Ok(SentCopy {
            id: x.get(0)?,
            number: x.get(1)?,
            total_amount: x.get(2)?,
            currency_code: x.get(3)?,
            how: x.get(4)?,
            created_at: x.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The PDF of one kept copy.
pub fn file(r: &Reader, invoice: i64, copy: i64) -> Result<Vec<u8>> {
    let (pdf, doc): (Option<Vec<u8>>, Option<String>) = r
        .query_row(
            "SELECT pdf, doc FROM invoice_sent_copies WHERE id = ?1 AND invoice_id = ?2",
            [copy, invoice],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Copy not found."))?;
    if let Some(bytes) = pdf {
        return Ok(bytes);
    }
    let doc = twb_core::serde_json::from_str(&doc.unwrap_or_default())?;
    twb_pdf::render_bill(&doc, &crate::pdf::look(false))
        .map_err(|e| Error::internal(format!("PDF: {e}")))
}
