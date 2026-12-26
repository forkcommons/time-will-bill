//! The daily check of quotes that are about to expire (old app/utils/scheduled_tasks.py
//! check_expiring_quotes): reminders 7, 3 and 1 days before `valid_until`.

use twb_core::{App, Result};

use crate::store;

pub async fn check_expiring(app: App) -> Result<()> {
    let candidates: Vec<(i64, String)> = app
        .read(|r| {
            let today = r.today()?;
            let seven = today.add_days(7);
            let mut q = r.prepare(
                "SELECT id, valid_until FROM quotes
                 WHERE status = 'sent' AND valid_until IS NOT NULL AND valid_until >= ?1 AND valid_until <= ?2
                 ORDER BY id",
            )?;
            let rows = q.query_map(twb_core::rusqlite::params![today, seven], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?))
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await?;
    for (id, _valid_until) in candidates {
        if app.stopping() {
            break;
        }
        app.write(move |tx| {
            let quote = store::get(tx, id)?;
            let today = tx.today()?;
            let Some(valid_until) = quote.valid_until else {
                return Ok(());
            };
            let days = valid_until.days_since(today);
            if ![7, 3, 1].contains(&days) {
                return Ok(());
            }
            for user_id in crate::email::reminder_recipient_ids(tx, &quote)? {
                // Safe to run twice: one reminder for a person, quote and day.
                let kind = format!("expiring_{days}");
                let added = tx.execute(
                    "INSERT OR IGNORE INTO quote_reminders (quote_id, user_id, kind, reminder_day, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    twb_core::rusqlite::params![id, user_id, kind, today, tx.now()],
                )?;
                if added == 1 {
                    let _ = crate::email::quote_expiring_to_user(tx, &quote, user_id, days)?;
                    tx.event_for(
                        "quote.expiring",
                        serde_json::json!({"id": id, "days_remaining": days}),
                        &twb_core::Audience::new()
                            .user(quote.created_by)
                            .or_can("edit_quotes"),
                    )?;
                }
            }
            Ok(())
        })
        .await?;
    }
    Ok(())
}
