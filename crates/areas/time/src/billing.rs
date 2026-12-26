//! Marks on time entries that a bill makes: hours marked paid with the bill's number, hours given
//! back when a bill is cancelled or deleted, and an hour marked non-billable when it leaves a line.

use twb_core::rusqlite::params;
use twb_core::{Result, Tx};

/// Marks the hours on the lines of an issued bill as paid, with the bill's number.
pub fn mark_paid(tx: &Tx, invoice_number: &str, entry_ids: &[i64]) -> Result<usize> {
    if entry_ids.is_empty() {
        return Ok(0);
    }
    Ok(tx.execute(
        "UPDATE time_entries SET paid = 1, invoice_number = ?1
         WHERE id IN (SELECT value FROM json_each(?2))",
        params![invoice_number, twb_core::serde_json::to_string(entry_ids)?],
    )?)
}

/// Gives back the hours of a cancelled or deleted bill: unpaid again, without its number.
pub fn release_paid(tx: &Tx, invoice_number: &str, entry_ids: &[i64]) -> Result<usize> {
    if entry_ids.is_empty() {
        return Ok(0);
    }
    Ok(tx.execute(
        "UPDATE time_entries SET paid = 0, invoice_number = NULL
         WHERE id IN (SELECT value FROM json_each(?1)) AND paid = 1 AND invoice_number = ?2",
        params![twb_core::serde_json::to_string(entry_ids)?, invoice_number],
    )?)
}

/// Marks time entries billable or not.
pub fn set_billable(tx: &Tx, entry_ids: &[i64], billable: bool) -> Result<usize> {
    if entry_ids.is_empty() {
        return Ok(0);
    }
    Ok(tx.execute(
        "UPDATE time_entries SET billable = ?1 WHERE id IN (SELECT value FROM json_each(?2))",
        params![billable, twb_core::serde_json::to_string(entry_ids)?],
    )?)
}
