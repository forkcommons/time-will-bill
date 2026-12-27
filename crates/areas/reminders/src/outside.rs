//! Public functions other areas call on the reminders tables.

use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Result, Tx};

/// The policy the Harvest move-in gives to its bills: no reminder level, so old bills are not
/// chased.
pub const HARVEST_NO_REMINDER_POLICY: &str = "Harvest bills: no reminders";

/// The id of the "Harvest bills: no reminders" policy. Makes it when it is missing and makes it
/// active and not default again when an old run changed it. No event and no log (as the old
/// move-in).
pub fn no_reminder_policy(tx: &Tx) -> Result<i64> {
    let found: Option<(i64, bool, bool)> = tx
        .query_row(
            "SELECT id, active, is_default FROM reminder_policies WHERE name = ?1",
            [HARVEST_NO_REMINDER_POLICY],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((id, active, is_default)) = found {
        if !active || is_default {
            tx.execute(
                "UPDATE reminder_policies SET active = 1, is_default = 0, updated_at = ?1 WHERE id = ?2",
                params![tx.now(), id],
            )?;
        }
        return Ok(id);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO reminder_policies (name, active, is_default, created_at, updated_at)
         VALUES (?1, 1, 0, ?2, ?2)",
        params![HARVEST_NO_REMINDER_POLICY, now],
    )?;
    Ok(tx.last_insert_rowid())
}
