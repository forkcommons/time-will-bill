//! The price and the cost saved on each hour (`time_entries.billable_rate` and `.cost_rate`).
//!
//! These two columns are the only thing of another area this crate writes: the rules that fill them
//! are money rules and live here. An hour on a bill (also a draft) or marked paid never gets
//! another price.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Date, Dec4, Error, Reader, Result, Tx};

use crate::rules::{self, bill_rate};
use crate::{PriceQuery, price_for};

/// SQL, true when the hour `t` is billed or paid.
pub const BILLED: &str = "(coalesce(t.paid, 0) = 1 OR EXISTS (SELECT 1 FROM invoice_time_links l
    WHERE l.time_entry_id = t.id AND l.released_at IS NULL))";

/// What of an hour decides its price. The time area reads it before it changes an hour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntryKey {
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub work_date: Date,
}

impl EntryKey {
    pub fn query(&self) -> PriceQuery {
        PriceQuery {
            user_id: self.user_id,
            project_id: self.project_id,
            client_id: self.client_id,
            task_id: self.task_id,
            work_date: self.work_date,
        }
    }
}

struct Stored {
    id: i64,
    key: EntryKey,
    rate: Option<Dec4>,
    seconds: i64,
    billable: bool,
    billed: bool,
}

fn select(filter: &str) -> String {
    format!(
        "SELECT t.id, t.user_id, t.project_id, t.client_id, t.task_id, t.work_date, t.billable_rate,
            coalesce(t.duration_seconds, 0), t.billable, {BILLED} FROM time_entries t WHERE {filter} ORDER BY t.id"
    )
}

fn stored(r: &Reader, filter: &str, p: impl twb_core::rusqlite::Params) -> Result<Vec<Stored>> {
    let mut q = r.prepare(&select(filter))?;
    let rows = q.query_map(p, |x| {
        Ok(Stored {
            id: x.get(0)?,
            key: EntryKey {
                user_id: x.get(1)?,
                project_id: x.get(2)?,
                client_id: x.get(3)?,
                task_id: x.get(4)?,
                work_date: x.get(5)?,
            },
            rate: x.get(6)?,
            seconds: x.get(7)?,
            billable: x.get(8)?,
            billed: x.get(9)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn entry(r: &Reader, id: i64) -> Result<Stored> {
    stored(r, "t.id = ?1", [id])?
        .pop()
        .ok_or_else(|| Error::not_found("Time entry not found"))
}

/// The key of a stored hour.
pub fn entry_key(r: &Reader, id: i64) -> Result<EntryKey> {
    Ok(entry(r, id)?.key)
}

fn set_rate(tx: &Tx, id: i64, rate: Option<Dec4>) -> Result<()> {
    tx.execute(
        "UPDATE time_entries SET billable_rate = ?1 WHERE id = ?2",
        params![rate, id],
    )?;
    Ok(())
}

fn set_cost(tx: &Tx, id: i64, cost: Option<Dec4>) -> Result<()> {
    tx.execute(
        "UPDATE time_entries SET cost_rate = ?1 WHERE id = ?2",
        params![cost, id],
    )?;
    Ok(())
}

/// Call after a new hour is stored: saves its price and cost. A price or cost the caller stored
/// itself (an import) stays.
pub fn pin_new(tx: &Tx, id: i64) -> Result<()> {
    let e = entry(tx, id)?;
    if e.rate.is_none()
        && let Some(rate) = price_for(tx, &e.key.query())?.rate
    {
        set_rate(tx, id, Some(rate))?;
    }
    tx.execute(
        "UPDATE time_entries SET cost_rate = ?1 WHERE id = ?2 AND cost_rate IS NULL",
        params![rules::cost_for(tx, e.key.user_id, e.key.work_date)?, id],
    )?;
    Ok(())
}

fn task_price(r: &Reader, task_id: i64) -> Result<Option<Dec4>> {
    Ok(r.query_row(
        "SELECT hourly_rate FROM tasks WHERE id = ?1",
        [task_id],
        |x| x.get::<_, Option<Dec4>>(0),
    )
    .optional()?
    .flatten())
}

/// Call after a stored hour changed, with its key from before: saves the price and cost again when
/// what decides them changed. A billed or paid hour keeps its price.
pub fn pin_changed(tx: &Tx, id: i64, old: &EntryKey) -> Result<()> {
    let e = entry(tx, id)?;
    let new = e.key;
    let moved = new.project_id != old.project_id
        || (new.project_id.is_none() && new.client_id != old.client_id);
    let decides = moved
        || new.task_id != old.task_id
        || new.user_id != old.user_id
        || new.work_date != old.work_date;
    if decides && !e.billed {
        match price_for(tx, &new.query())?.rate {
            Some(rate) => set_rate(tx, id, Some(rate))?,
            // Moved to a place without a price: the old price does not belong there.
            None if moved => set_rate(tx, id, None)?,
            None => {
                // The saved price came from the task being left, not from this placement.
                if new.task_id != old.task_id
                    && let Some(task) = old.task_id
                    && e.rate.is_some()
                    && task_price(tx, task)? == e.rate
                {
                    set_rate(tx, id, None)?;
                }
            }
        }
    }
    // A cost is on no bill: it follows the person and the date also on billed hours.
    if new.user_id != old.user_id || new.work_date != old.work_date {
        set_cost(tx, id, rules::cost_for(tx, new.user_id, new.work_date)?)?;
    }
    Ok(())
}

/// After hours were moved to another project in one go (a task moved): the price of the new place,
/// or none. Billed and paid hours keep theirs.
pub fn pin_moved(tx: &Tx, ids: &[i64]) -> Result<()> {
    for &id in ids {
        let e = entry(tx, id)?;
        if !e.billed {
            set_rate(tx, id, price_for(tx, &e.key.query())?.rate)?;
        }
    }
    Ok(())
}

/// What "use the price of today's settings" did, or would do.
#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct Repriced {
    pub checked: i64,
    pub changed: i64,
    pub no_rate: i64,
    pub skipped_billed: i64,
    pub old_amount: Dec4,
    pub new_amount: Dec4,
}

/// The hours a price change may reach. All given limits hold together.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reach {
    pub project_id: Option<i64>,
    /// Hours of this client: of its projects, or on the client itself.
    pub client_id: Option<i64>,
    pub user_id: Option<i64>,
    pub task_id: Option<i64>,
    /// Only hours on or after this day.
    pub from: Option<Date>,
}

const IN_REACH: &str = "(?1 IS NULL OR t.project_id = ?1)
    AND (?2 IS NULL OR coalesce((SELECT p.client_id FROM projects p WHERE p.id = t.project_id), t.client_id) = ?2)
    AND (?3 IS NULL OR t.user_id = ?3) AND (?4 IS NULL OR t.task_id = ?4)
    AND (?5 IS NULL OR t.work_date >= ?5)";

fn in_reach(r: &Reader, reach: &Reach, extra: &str) -> Result<Vec<Stored>> {
    stored(
        r,
        &format!("{IN_REACH} AND {extra}"),
        params![
            reach.project_id,
            reach.client_id,
            reach.user_id,
            reach.task_id,
            reach.from
        ],
    )
}

fn billed_hours(e: &Stored) -> Result<Dec4> {
    if e.billable {
        Dec4::hours_from_seconds(e.seconds)?.round_to(2)
    } else {
        Ok(Dec4::ZERO)
    }
}

/// Plans (and unless `dry_run`, saves) a price on the hours in reach. `only_missing`: hours that
/// have no saved price yet.
fn apply(tx: &Tx, reach: &Reach, only_missing: bool, dry_run: bool) -> Result<Repriced> {
    let extra = if only_missing {
        "t.billable_rate IS NULL"
    } else {
        "1"
    };
    let mut out = Repriced::default();
    for e in in_reach(tx, reach, extra)? {
        out.checked += 1;
        if e.billed {
            out.skipped_billed += 1;
            continue;
        }
        let Some(rate) = price_for(tx, &e.key.query())?.rate else {
            out.no_rate += 1;
            continue;
        };
        let hours = billed_hours(&e)?;
        let new = bill_rate(rate)?;
        let old = match e.rate {
            Some(r) => bill_rate(r)?,
            None => new,
        };
        out.old_amount = out.old_amount.add(hours.mul(old)?)?;
        out.new_amount = out.new_amount.add(hours.mul(new)?)?;
        if e.rate != Some(rate) {
            out.changed += 1;
            if !dry_run {
                set_rate(tx, e.id, Some(rate))?;
            }
        }
    }
    out.old_amount = out.old_amount.round_to(2)?;
    out.new_amount = out.new_amount.round_to(2)?;
    Ok(out)
}

/// Saves the price on hours that are not billed and have none.
pub fn fill_missing(tx: &Tx, project_id: Option<i64>, dry_run: bool) -> Result<Repriced> {
    let reach = Reach {
        project_id,
        ..Reach::default()
    };
    apply(tx, &reach, true, dry_run)
}

/// Gives every unbilled hour in reach the price of today's settings, for its own date.
pub fn reprice_unbilled(tx: &Tx, reach: &Reach, dry_run: bool) -> Result<Repriced> {
    apply(tx, reach, false, dry_run)
}
