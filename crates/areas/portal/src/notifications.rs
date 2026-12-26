//! Notices of the client portal. `client_notifications` has one owner, this area; other areas
//! call this function instead of writing the table.

use twb_core::rusqlite::params;
use twb_core::{Result, Tx};

/// One notice for a client portal.
#[derive(Debug, Clone)]
pub struct NewNotification<'a> {
    pub client_id: i64,
    /// `invoice_overdue`, `invoice_paid`, `budget_alert`, ...
    pub kind: &'a str,
    pub title: &'a str,
    pub message: &'a str,
    pub link_url: Option<&'a str>,
    pub link_text: Option<&'a str>,
    /// JSON of facts the screen needs, such as `{"invoice_id": 3}`.
    pub extra_data: Option<&'a str>,
}

/// Writes one notice for a client portal and gives its id.
pub fn add(tx: &Tx, new: &NewNotification<'_>) -> Result<i64> {
    tx.execute(
        "INSERT INTO client_notifications (client_id, type, title, message, link_url, link_text,
             is_read, extra_data, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8)",
        params![
            new.client_id,
            new.kind,
            new.title,
            new.message,
            new.link_url,
            new.link_text,
            new.extra_data,
            tx.now()
        ],
    )?;
    Ok(tx.last_insert_rowid())
}
