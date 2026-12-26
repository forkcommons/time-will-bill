//! The clock jobs of the reminders area.

use twb_core::{App, Result};

/// `check_overdue_invoices` (old daily at 9:00): overdue notices of the office and the client
/// portal, the invoice.overdue event, the due reminder mails and their late fees.
pub async fn check_overdue(app: App) -> Result<()> {
    crate::store::check_overdue(app).await
}

/// `smart_reminder_push` (old every 15 minutes): browser push of actionable smart notices.
pub async fn smart_reminder_push(app: App) -> Result<()> {
    crate::push::smart_reminder_push(app).await
}
