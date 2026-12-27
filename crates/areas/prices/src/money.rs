//! Money and cost of stored hours, for reports and budgets. Each hour is rounded to two decimals as
//! a bill line rounds, then multiplied; the part paid by prepaid hours is not money.

use std::collections::BTreeMap;

use twb_core::rusqlite::params_from_iter;
use twb_core::rusqlite::types::Value;
use twb_core::{Date, Dec4, Reader, Result, currency_decimals};

use crate::{PriceQuery, cost_for, currency_for, entry_rate};

/// One hour of work in money.
#[derive(Debug, Clone, PartialEq)]
pub struct EntryMoney {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub work_date: Date,
    /// Hours that are billed or, in [`labor_cost`], worked.
    pub hours: Dec4,
    /// None = no price or no cost is known.
    pub rate: Option<Dec4>,
    pub amount: Dec4,
}

struct Raw {
    id: i64,
    q: PriceQuery,
    client_id: Option<i64>,
    seconds: i64,
    saved: Option<Dec4>,
    cost: Option<Dec4>,
    prepaid: i64,
}

fn load(r: &Reader, filter: &str, values: &[Value]) -> Result<Vec<Raw>> {
    let mut q = r.prepare(&format!(
        "SELECT t.id, t.user_id, t.project_id, t.client_id, t.task_id, t.work_date,
            coalesce(t.duration_seconds, 0), t.billable_rate, t.cost_rate,
            coalesce((SELECT sum(c.seconds_consumed) FROM client_prepaid_consumptions c WHERE c.time_entry_id = t.id), 0)
         FROM time_entries t WHERE {filter} ORDER BY t.id"
    ))?;
    let rows = q.query_map(params_from_iter(values), |x| {
        let client_id = x.get(3)?;
        Ok(Raw {
            id: x.get(0)?,
            client_id,
            q: PriceQuery {
                user_id: x.get(1)?,
                project_id: x.get(2)?,
                client_id,
                task_id: x.get(4)?,
                work_date: x.get(5)?,
            },
            seconds: x.get(6)?,
            saved: x.get(7)?,
            cost: x.get(8)?,
            prepaid: x.get(9)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn row(raw: &Raw, hours: Dec4, rate: Option<Dec4>) -> Result<EntryMoney> {
    Ok(EntryMoney {
        id: raw.id,
        user_id: raw.q.user_id,
        project_id: raw.q.project_id,
        client_id: raw.client_id,
        task_id: raw.q.task_id,
        work_date: raw.q.work_date,
        hours,
        rate,
        amount: match rate {
            Some(rate) => hours.mul(rate)?,
            None => Dec4::ZERO,
        },
    })
}

fn hours(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds.max(0))?.round_to(2)
}

/// Money of the billable hours that match `filter` (SQL on `time_entries t`, values bound).
/// Hours of fixed fee projects count only when they are on a bill that is not cancelled;
/// `budget`: every hour counts at its price, also on fixed fee projects.
pub fn billable_money(
    r: &Reader,
    filter: &str,
    values: &[Value],
    budget: bool,
) -> Result<Vec<EntryMoney>> {
    let fixed = if budget {
        "1"
    } else {
        "(t.project_id IS NULL
          OR NOT EXISTS (SELECT 1 FROM projects p WHERE p.id = t.project_id AND p.is_fixed_fee = 1)
          OR EXISTS (SELECT 1 FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
                     WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.status <> 'cancelled'))"
    };
    // A prepaid hour that is used up whole is stored as not billable: it has no money either way.
    let all = format!("({filter}) AND t.billable = 1 AND {fixed}");
    let mut decimals = BTreeMap::new();
    load(r, &all, values)?
        .iter()
        .map(|raw| {
            let billed = hours(raw.seconds)?
                .sub(hours(raw.prepaid)?)?
                .max(Dec4::ZERO);
            let rate = entry_rate(r, raw.saved, &raw.q)?;
            let mut money = row(raw, billed, rate)?;
            // The price keeps its decimals; hours x price is rounded once, to the currency.
            if let Some(rate) = rate {
                let of = (raw.q.project_id, raw.client_id);
                let places = match decimals.get(&of) {
                    Some(places) => *places,
                    None => {
                        let code = currency_for(r, of.0, of.1)?;
                        *decimals.entry(of).or_insert(currency_decimals(&code))
                    }
                };
                money.amount = billed.mul_round(rate, places)?;
            }
            Ok(money)
        })
        .collect()
}

/// Billable money of one project, the one rule for the project page, the budget page and the client
/// page. `budget`: every hour counts at its price, also on fixed fee projects.
pub fn project_billable_money(r: &Reader, project_id: i64, budget: bool) -> Result<Dec4> {
    let rows = billable_money(
        r,
        "t.project_id = ? AND t.end_time IS NOT NULL",
        &[Value::Integer(project_id)],
        budget,
    )?;
    Dec4::sum(rows.iter().map(|e| e.amount))
}

/// Cost of all finished hours that match `filter`, billable or not: the saved cost, else the cost of
/// today's rows. `rate` `None` = cost unknown.
pub fn labor_cost(r: &Reader, filter: &str, values: &[Value]) -> Result<Vec<EntryMoney>> {
    let all = format!("({filter}) AND t.end_time IS NOT NULL");
    load(r, &all, values)?
        .iter()
        .map(|raw| {
            let cost = match raw.cost {
                Some(c) => Some(c),
                None => cost_for(r, raw.q.user_id, raw.q.work_date)?,
            };
            row(raw, hours(raw.seconds)?, cost)
        })
        .collect()
}

/// Sums of a group of hours.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Total {
    pub amount: Dec4,
    pub hours: Dec4,
    /// Hours whose price or cost is not known.
    pub unknown_hours: Dec4,
}

/// Totals per key, for example `|e| e.project_id`, `|e| e.work_date` or a month.
pub fn totals<K: Ord>(
    rows: &[EntryMoney],
    key: impl Fn(&EntryMoney) -> K,
) -> Result<BTreeMap<K, Total>> {
    let mut out = BTreeMap::<K, Total>::new();
    for e in rows {
        let t = out.entry(key(e)).or_default();
        t.amount = t.amount.add(e.amount)?;
        t.hours = t.hours.add(e.hours)?;
        if e.rate.is_none() {
            t.unknown_hours = t.unknown_hours.add(e.hours)?;
        }
    }
    Ok(out)
}
