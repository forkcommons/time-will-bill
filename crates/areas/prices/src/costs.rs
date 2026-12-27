//! What a person costs per hour, with start dates (`user_cost_rates`).

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx};

/// The largest cost the old program accepted: 99999999.9999.
const MAX_COST: Dec4 = Dec4::from_raw(999_999_999_999);

#[derive(Debug, Clone, Serialize, TS)]
pub struct CostRow {
    pub id: i64,
    pub user_id: i64,
    pub cost_rate: Dec4,
    /// None = from the start.
    pub start_date: Option<Date>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// What a change of a cost row does to hours.
#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct CostEffect {
    pub changed_entries: i64,
    pub changed_hours: Dec4,
}

/// The cost a form sends: a number, not negative, at most 99999999.9999.
pub fn parse_cost(text: &str) -> Result<Dec4> {
    let wrong = |m: &str| Error::field("cost_rate", m);
    let rate = Dec4::parse(text.trim()).map_err(|_| wrong("Enter a valid cost per hour."))?;
    if rate.is_negative() {
        return Err(wrong("Cost per hour cannot be negative."));
    }
    if rate > MAX_COST {
        return Err(wrong("Cost per hour cannot exceed 99999999.9999."));
    }
    Ok(rate)
}

pub fn rows(r: &Reader, user_id: i64) -> Result<Vec<CostRow>> {
    let mut q = r.prepare(
        "SELECT id, user_id, cost_rate, start_date, created_at, updated_at FROM user_cost_rates
         WHERE user_id = ?1 ORDER BY start_date",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(CostRow {
            id: x.get(0)?,
            user_id: x.get(1)?,
            cost_rate: x.get(2)?,
            start_date: x.get(3)?,
            created_at: x.get(4)?,
            updated_at: x.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The first day of the next dated row after `start`; the row without a date runs to the first one.
fn next_start(r: &Reader, user_id: i64, start: Option<Date>) -> Result<Option<Date>> {
    Ok(r.query_row(
        "SELECT min(start_date) FROM user_cost_rates WHERE user_id = ?1 AND (?2 IS NULL OR start_date > ?2)",
        params![user_id, start],
        |x| x.get(0),
    )?)
}

/// The hours of the days a row holds for whose saved cost is not `target`.
const DIFFERENT: &str =
    "user_id = ?1 AND (?2 IS NULL OR work_date >= ?2) AND (?3 IS NULL OR work_date < ?3)
    AND cost_rate IS NOT ?4";

fn affected(
    r: &Reader,
    user_id: i64,
    from: Option<Date>,
    until: Option<Date>,
    target: Option<Dec4>,
) -> Result<CostEffect> {
    let mut q = r.prepare(&format!(
        "SELECT coalesce(duration_seconds, 0) FROM time_entries WHERE {DIFFERENT}"
    ))?;
    let mut effect = CostEffect::default();
    for seconds in q.query_map(params![user_id, from, until, target], |x| {
        x.get::<_, i64>(0)
    })? {
        effect.changed_entries += 1;
        effect.changed_hours = effect
            .changed_hours
            .add(Dec4::hours_from_seconds(seconds?)?.round_to(2)?)?;
    }
    Ok(effect)
}

fn pin(
    tx: &Tx,
    user_id: i64,
    from: Option<Date>,
    until: Option<Date>,
    target: Option<Dec4>,
) -> Result<()> {
    tx.execute(
        &format!("UPDATE time_entries SET cost_rate = ?4 WHERE {DIFFERENT}"),
        params![user_id, from, until, target],
    )?;
    Ok(())
}

/// Adds or changes the row of this start date and saves the cost on the hours of its days, also
/// billed ones: a cost is on no bill. `dry_run` only counts.
pub fn set_cost_rate(
    tx: &Tx,
    user_id: i64,
    cost: Dec4,
    start: Option<Date>,
    dry_run: bool,
) -> Result<CostEffect> {
    let exists: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1)",
        [user_id],
        |x| x.get(0),
    )?;
    if !exists {
        return Err(Error::not_found("Person not found"));
    }
    let until = next_start(tx, user_id, start)?;
    let effect = affected(tx, user_id, start, until, Some(cost))?;
    if dry_run {
        return Ok(effect);
    }
    let found: Option<(i64, Dec4)> = tx
        .query_row(
            "SELECT id, cost_rate FROM user_cost_rates WHERE user_id = ?1 AND start_date IS ?2",
            params![user_id, start],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let (id, change) = match found {
        Some((id, old)) => {
            tx.execute(
                "UPDATE user_cost_rates SET cost_rate = ?1, updated_at = ?2 WHERE id = ?3",
                params![cost, tx.now(), id],
            )?;
            (
                id,
                Change::updated("user_cost_rate", id, "cost").before(&old),
            )
        }
        None => {
            tx.execute(
                "INSERT INTO user_cost_rates (user_id, cost_rate, start_date, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![user_id, cost, start, tx.now()],
            )?;
            let id = tx.last_insert_rowid();
            (id, Change::created("user_cost_rate", id, "cost"))
        }
    };
    pin(tx, user_id, start, until, Some(cost))?;
    tx.log(change.after(&cost))?;
    tx.event_for(
        "cost.changed",
        serde_json::json!({"id": id, "user_id": user_id}),
        &Audience::new().user(user_id).or_can("see_costs"),
    )?;
    Ok(effect)
}

/// Removes a row; the hours of its days get the cost of the row before it, else of the row without
/// a date, else none.
pub fn delete_cost_rate(tx: &Tx, user_id: i64, row_id: i64, dry_run: bool) -> Result<CostEffect> {
    let row = rows(tx, user_id)?
        .into_iter()
        .find(|r| r.id == row_id)
        .ok_or_else(|| Error::not_found("Cost row not found"))?;
    let until = next_start(tx, user_id, row.start_date)?;
    let target: Option<Dec4> = match row.start_date {
        None => None,
        Some(start) => tx
            .query_row(
                "SELECT cost_rate FROM user_cost_rates WHERE user_id = ?1 AND (start_date IS NULL OR start_date < ?2)
                 ORDER BY start_date DESC NULLS LAST LIMIT 1",
                params![user_id, start],
                |x| x.get(0),
            )
            .optional()?,
    };
    let effect = affected(tx, user_id, row.start_date, until, target)?;
    if dry_run {
        return Ok(effect);
    }
    tx.execute("DELETE FROM user_cost_rates WHERE id = ?1", [row_id])?;
    pin(tx, user_id, row.start_date, until, target)?;
    tx.log(Change::deleted("user_cost_rate", row_id, "cost").before(&row))?;
    tx.event_for(
        "cost.changed",
        serde_json::json!({"id": row_id, "user_id": user_id}),
        &Audience::new().user(user_id).or_can("see_costs"),
    )?;
    Ok(effect)
}

/// Listener for `user.purging` (users area): removes the cost rows of a deleted or erased person.
pub fn on_user_purging(
    tx: &Tx,
    payload: &twb_core::serde_json::Value,
) -> Result<twb_core::serde_json::Value> {
    let user_id = payload
        .get("id")
        .and_then(twb_core::serde_json::Value::as_i64)
        .ok_or_else(|| Error::internal("user.purging needs id"))?;
    tx.execute("DELETE FROM user_cost_rates WHERE user_id = ?1", [user_id])?;
    Ok(twb_core::serde_json::Value::Null)
}

/// Import mode: adds a cost row without re-pricing existing hours, and logs it.
pub fn import_cost_rate(tx: &Tx, user_id: i64, cost: Dec4, start: Option<Date>) -> Result<i64> {
    tx.execute(
        "INSERT INTO user_cost_rates (user_id, cost_rate, start_date, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![user_id, cost, start, tx.now()],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("user_cost_rate", id, "cost")
            .describe("Loaded from Harvest")
            .after(&twb_core::serde_json::json!({"user_id": user_id})),
    )?;
    Ok(id)
}
