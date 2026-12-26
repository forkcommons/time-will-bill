//! Prepaid hours of a client that draw down (`client_prepaid_consumptions`).
//!
//! An hour that prepaid hours cover whole is set to not billable; this column of `time_entries` is
//! written here because the split between prepaid and billed is a money rule.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Date, Dec4, Error, Reader, Result, Tx};

#[derive(Debug, Clone, Copy)]
pub struct Plan {
    pub client_id: i64,
    /// Hours per period, two decimals; zero = no plan.
    pub hours: Dec4,
    /// Day of the month the period starts, 1 to 28.
    pub reset_day: u32,
}

impl Plan {
    pub fn enabled(&self) -> bool {
        self.hours > Dec4::ZERO
    }

    /// The first day of the period that holds `day`.
    pub fn period_start(&self, day: Date) -> Result<Date> {
        if day.day() >= self.reset_day {
            return Date::new(day.year(), day.month(), self.reset_day);
        }
        let (year, month) = if day.month() == 1 {
            (day.year() - 1, 12)
        } else {
            (day.year(), day.month() - 1)
        };
        Date::new(year, month, self.reset_day)
    }

    fn seconds(&self) -> i64 {
        // Dec4 counts ten-thousandths of an hour.
        self.hours.raw() * 36 / 100
    }
}

pub fn plan(r: &Reader, client_id: i64) -> Result<Plan> {
    let (hours, reset): (Option<Dec4>, Option<i64>) = r
        .query_row(
            "SELECT prepaid_hours_monthly, prepaid_reset_day FROM clients WHERE id = ?1",
            [client_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Client not found"))?;
    Ok(Plan {
        client_id,
        hours: hours.unwrap_or(Dec4::ZERO).round_to(2)?,
        reset_day: reset.unwrap_or(1).clamp(1, 28) as u32,
    })
}

/// Seconds used in the period that starts on `month`. `invoice`: its rows do not count, except those
/// of the hours in `keep`.
pub fn used_seconds(
    r: &Reader,
    client_id: i64,
    month: Date,
    invoice: Option<i64>,
    keep: &[i64],
) -> Result<i64> {
    let mut q = r.prepare_cached(
        "SELECT time_entry_id, invoice_id, seconds_consumed FROM client_prepaid_consumptions
         WHERE client_id = ?1 AND allocation_month = ?2",
    )?;
    let mut total = 0;
    for row in q.query_map(params![client_id, month], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, Option<i64>>(1)?,
            x.get::<_, i64>(2)?,
        ))
    })? {
        let (entry, on, seconds) = row?;
        if invoice.is_none() || on != invoice || keep.contains(&entry) {
            total += seconds;
        }
    }
    Ok(total)
}

/// Hours left in the period that starts on `month`; 0 without a plan.
pub fn remaining_hours(r: &Reader, client_id: i64, month: Date) -> Result<Dec4> {
    let plan = plan(r, client_id)?;
    if !plan.enabled() {
        return Ok(Dec4::ZERO);
    }
    let used = used_seconds(r, client_id, month, None, &[])?;
    Dec4::hours_from_seconds((plan.seconds() - used).max(0))?.round_to(2)
}

/// Hours used in the period that starts on `month`.
pub fn consumed_hours(r: &Reader, client_id: i64, month: Date) -> Result<Dec4> {
    Dec4::hours_from_seconds(used_seconds(r, client_id, month, None, &[])?)?.round_to(2)
}

/// How an hour was treated.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct Processed {
    pub entry_id: i64,
    pub billable_hours: Dec4,
    pub prepaid_hours: Dec4,
    pub allocation_month: Date,
}

struct Hour {
    id: i64,
    day: Date,
    seconds: i64,
}

/// The hours of `ids`, oldest first.
fn hours_of(r: &Reader, ids: &[i64]) -> Result<Vec<Hour>> {
    let mut q = r.prepare(
        "SELECT id, work_date, coalesce(duration_seconds, 0) FROM time_entries
         WHERE id IN (SELECT value FROM json_each(?1)) ORDER BY start_time, id",
    )?;
    let rows = q.query_map([serde_json::to_string(ids)?], |x| {
        Ok(Hour {
            id: x.get(0)?,
            day: x.get(1)?,
            seconds: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn rounded(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// What prepaid hours would cover of these hours, oldest first, without writing. `used` comes from
/// the ledger (without the rows of `invoice` but those in `keep`).
fn split(
    r: &Reader,
    plan: &Plan,
    hours: &[Hour],
    invoice: Option<i64>,
    keep: &[i64],
) -> Result<Vec<Processed>> {
    let mut left = BTreeMap::<Date, i64>::new();
    let mut out = Vec::new();
    for h in hours {
        let month = plan.period_start(h.day)?;
        let total = rounded(h.seconds.max(0))?;
        let mut prepaid = Dec4::ZERO;
        if plan.enabled() && total > Dec4::ZERO {
            let free = match left.get(&month) {
                Some(free) => *free,
                None => {
                    (plan.seconds() - used_seconds(r, plan.client_id, month, invoice, keep)?).max(0)
                }
            };
            prepaid = total.min(rounded(free)?);
            left.insert(month, (free - prepaid.raw() * 36 / 100).max(0));
        }
        out.push(Processed {
            entry_id: h.id,
            billable_hours: total.sub(prepaid)?,
            prepaid_hours: prepaid,
            allocation_month: month,
        });
    }
    Ok(out)
}

/// What prepaid hours would cover, without writing: for the first step of a bill.
pub fn preview(
    r: &Reader,
    client_id: i64,
    entry_ids: &[i64],
    invoice: Option<i64>,
) -> Result<Vec<Processed>> {
    let plan = plan(r, client_id)?;
    split(r, &plan, &hours_of(r, entry_ids)?, invoice, &[])
}

fn set_billable(tx: &Tx, id: i64, billable: bool) -> Result<()> {
    tx.execute(
        "UPDATE time_entries SET billable = ?1 WHERE id = ?2",
        params![billable, id],
    )?;
    Ok(())
}

/// Takes prepaid hours for these hours and writes the ledger. `invoice`: the draft that bills them;
/// its earlier rows are made again, but those of the hours in `keep` stay as they are.
pub fn process(
    tx: &Tx,
    client_id: i64,
    entry_ids: &[i64],
    invoice: Option<i64>,
    keep: &[i64],
) -> Result<Vec<Processed>> {
    let plan = plan(tx, client_id)?;
    if plan.enabled()
        && let Some(invoice) = invoice
    {
        for entry in of_invoice(tx, invoice)? {
            if !keep.contains(&entry) {
                give_back(tx, entry)?;
            }
        }
    }
    let mut hours = hours_of(tx, entry_ids)?;
    // An hour that already has its row keeps it: one hour, one row.
    let mut had = BTreeSet::new();
    for h in &hours {
        if ledger_seconds(tx, h.id)?.is_some() {
            had.insert(h.id);
        }
    }
    hours.retain(|h| !had.contains(&h.id));
    let out = split(tx, &plan, &hours, invoice, keep)?;
    if !plan.enabled() {
        return Ok(out);
    }
    for p in &out {
        if p.prepaid_hours.is_zero() && p.billable_hours.is_zero() {
            continue;
        }
        if p.prepaid_hours > Dec4::ZERO {
            tx.execute(
                "INSERT INTO client_prepaid_consumptions
                   (client_id, time_entry_id, invoice_id, allocation_month, seconds_consumed, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![
                    client_id,
                    p.entry_id,
                    invoice,
                    p.allocation_month,
                    p.prepaid_hours.raw() * 36 / 100,
                    tx.now()
                ],
            )?;
        }
        set_billable(tx, p.entry_id, p.billable_hours > Dec4::ZERO)?;
    }
    Ok(out)
}

fn ledger_seconds(r: &Reader, entry_id: i64) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT seconds_consumed FROM client_prepaid_consumptions WHERE time_entry_id = ?1",
        [entry_id],
        |x| x.get(0),
    )
    .optional()?)
}

fn of_invoice(r: &Reader, invoice: i64) -> Result<Vec<i64>> {
    let mut q = r.prepare(
        "SELECT time_entry_id FROM client_prepaid_consumptions WHERE invoice_id = ?1 ORDER BY id",
    )?;
    let rows = q.query_map([invoice], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Removes the row of an hour and makes the hour billable again; returns the hours freed.
fn give_back(tx: &Tx, entry_id: i64) -> Result<Dec4> {
    let Some(seconds) = ledger_seconds(tx, entry_id)? else {
        return Ok(Dec4::ZERO);
    };
    tx.execute(
        "DELETE FROM client_prepaid_consumptions WHERE time_entry_id = ?1",
        [entry_id],
    )?;
    set_billable(tx, entry_id, true)?;
    rounded(seconds)
}

/// Gives back the prepaid hours that hours used on this draft (a line removed, or replaced without
/// them). The other hours of the draft keep theirs. Returns the hours freed.
pub fn release(tx: &Tx, invoice: i64, entry_ids: &[i64]) -> Result<Dec4> {
    let mut freed = Dec4::ZERO;
    for entry in of_invoice(tx, invoice)? {
        if entry_ids.contains(&entry) {
            freed = freed.add(give_back(tx, entry)?)?;
        }
    }
    Ok(freed)
}

/// Gives back everything a bill used (deleted or cancelled).
pub fn release_invoice(tx: &Tx, invoice: i64) -> Result<Dec4> {
    let entries = of_invoice(tx, invoice)?;
    release(tx, invoice, &entries)
}

/// Moves the prepaid hours a bill used to the draft that replaces it (cancel and reissue).
pub fn move_invoice(tx: &Tx, from: i64, to: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE client_prepaid_consumptions SET invoice_id = ?1, updated_at = ?2 WHERE invoice_id = ?3",
        params![to, tx.now(), from],
    )?)
}

/// Hours among `ids` with a prepaid row that does not belong to this bill.
pub fn used_elsewhere(r: &Reader, invoice: i64, ids: &[i64]) -> Result<Vec<i64>> {
    let mut q = r.prepare(
        "SELECT time_entry_id FROM client_prepaid_consumptions
         WHERE time_entry_id IN (SELECT value FROM json_each(?1)) AND invoice_id IS NOT ?2 ORDER BY time_entry_id",
    )?;
    let rows = q.query_map(params![serde_json::to_string(ids)?, invoice], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// One period of the plan, for the screens.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Period {
    pub month: Date,
    pub plan_hours: Dec4,
    pub consumed_hours: Dec4,
    pub remaining_hours: Dec4,
}

/// The periods of the given days, without writing. Empty without a plan.
pub fn summary(r: &Reader, client_id: i64, days: &[Date]) -> Result<Vec<Period>> {
    let plan = plan(r, client_id)?;
    if !plan.enabled() {
        return Ok(Vec::new());
    }
    let mut months = BTreeSet::new();
    for day in days {
        months.insert(plan.period_start(*day)?);
    }
    months
        .into_iter()
        .map(|month| {
            let consumed = consumed_hours(r, client_id, month)?;
            Ok(Period {
                month,
                plan_hours: plan.hours,
                consumed_hours: consumed,
                remaining_hours: plan.hours.sub(consumed)?.max(Dec4::ZERO),
            })
        })
        .collect()
}
