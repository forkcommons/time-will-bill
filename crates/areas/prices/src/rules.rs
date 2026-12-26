//! Which price an hour has, what it costs, and in which money. Reads only.
//!
//! The order of the price rules (first that answers wins):
//! 1. a price of this person on this project, for the date (`user_override`)
//! 2. the price of the task, when the task is one of the project (`task`)
//! 3. a price of the project, for the date (`project_override`)
//! 4. the price of the project (`project`)
//! 5. the client's price list, for the date: the person's line, else the line for all (`client_list`)
//! 6. the client's price (`client`)
//! 7. the price of the person for all projects, for the date (`person`)
//!
//! 1 to 4 and 6 are the old program's order. An hour without a project has no 1 to 4.
//! A price of 0 in a dated line or on a task is a price; a 0 on a project or client is "not set".

use twb_core::rusqlite::{Connection, OptionalExtension, params};
use twb_core::{Date, Dec4, Result};

use crate::{Price, PriceQuery};

/// The dated line that holds on `?3`; the one that starts latest, open starts last.
const ON_DAY: &str = "(effective_from IS NULL OR effective_from <= ?2) AND (effective_to IS NULL OR effective_to >= ?2)
     ORDER BY effective_from DESC NULLS LAST, id DESC LIMIT 1";

fn one(c: &Connection, sql: &str, p: impl twb_core::rusqlite::Params) -> Result<Option<Dec4>> {
    Ok(c.query_row(sql, p, |r| r.get::<_, Option<Dec4>>(0))
        .optional()?
        .flatten())
}

/// A line of `rate_overrides`; `user_id` `None` = the line of the project itself.
pub fn override_rate(
    c: &Connection,
    project_id: i64,
    user_id: Option<i64>,
    day: Date,
) -> Result<Option<Dec4>> {
    one(
        c,
        &format!(
            "SELECT hourly_rate FROM rate_overrides WHERE project_id = ?1 AND user_id IS ?3 AND {ON_DAY}"
        ),
        params![project_id, day, user_id],
    )
}

fn client_list_rate(
    c: &Connection,
    client_id: i64,
    user_id: i64,
    day: Date,
) -> Result<Option<Dec4>> {
    let sql = format!(
        "SELECT hourly_rate FROM client_rates WHERE client_id = ?1 AND user_id IS ?3 AND {ON_DAY}"
    );
    Ok(match one(c, &sql, params![client_id, day, user_id])? {
        Some(rate) => Some(rate),
        None => one(c, &sql, params![client_id, day, None::<i64>])?,
    })
}

fn set(rate: Option<Dec4>) -> Option<Dec4> {
    rate.filter(|r| !r.is_zero())
}

/// The price and the rule that gave it.
fn find(
    c: &Connection,
    q: &PriceQuery,
    client_id: Option<i64>,
) -> Result<Option<(Dec4, &'static str)>> {
    let day = q.work_date;
    if let Some(project_id) = q.project_id {
        if let Some(rate) = override_rate(c, project_id, Some(q.user_id), day)? {
            return Ok(Some((rate, "user_override")));
        }
        if let Some(task_id) = q.task_id
            && let Some(rate) = one(
                c,
                "SELECT hourly_rate FROM tasks WHERE id = ?1 AND project_id = ?2",
                params![task_id, project_id],
            )?
        {
            return Ok(Some((rate, "task")));
        }
        if let Some(rate) = override_rate(c, project_id, None, day)? {
            return Ok(Some((rate, "project_override")));
        }
        let project = one(
            c,
            "SELECT hourly_rate FROM projects WHERE id = ?1",
            [project_id],
        )?;
        if let Some(rate) = set(project) {
            return Ok(Some((rate, "project")));
        }
    }
    if let Some(client_id) = client_id {
        if let Some(rate) = client_list_rate(c, client_id, q.user_id, day)? {
            return Ok(Some((rate, "client_list")));
        }
        let client = one(
            c,
            "SELECT default_hourly_rate FROM clients WHERE id = ?1",
            [client_id],
        )?;
        if let Some(rate) = set(client) {
            return Ok(Some((rate, "client")));
        }
    }
    let person = one(
        c,
        &format!("SELECT hourly_rate FROM person_rates WHERE user_id = ?1 AND {ON_DAY}"),
        params![q.user_id, day],
    )?;
    Ok(person.map(|rate| (rate, "person")))
}

/// The client of the hour: the project's, when there is a project.
fn client_of(
    c: &Connection,
    project_id: Option<i64>,
    client_id: Option<i64>,
) -> Result<Option<i64>> {
    Ok(match project_id {
        Some(id) => c
            .query_row("SELECT client_id FROM projects WHERE id = ?1", [id], |r| {
                r.get::<_, Option<i64>>(0)
            })
            .optional()?
            .flatten(),
        None => client_id,
    })
}

fn code(text: Option<String>) -> Option<String> {
    let code = text?.trim().to_ascii_uppercase();
    (code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())).then_some(code)
}

/// A looked-up currency code; `None` when there is no usable one.
fn code_of(
    c: &Connection,
    sql: &str,
    p: impl twb_core::rusqlite::Params,
) -> Result<Option<String>> {
    Ok(code(
        c.query_row(sql, p, |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten(),
    ))
}

/// The money of the office (settings `currency`), EUR when none is set.
pub fn office_currency(c: &Connection) -> Result<String> {
    Ok(
        code_of(c, "SELECT currency FROM settings ORDER BY id LIMIT 1", [])?
            .unwrap_or_else(|| "EUR".into()),
    )
}

/// The currency that was set for this client or in its old custom field.
fn client_currency_set(c: &Connection, client_id: i64) -> Result<Option<String>> {
    Ok(
        match code_of(
            c,
            "SELECT currency_code FROM price_currencies WHERE client_id = ?1",
            [client_id],
        )? {
            Some(found) => Some(found),
            None => code_of(
                c,
                "SELECT CASE WHEN json_valid(custom_fields) THEN json_extract(custom_fields, '$.currency') END
                 FROM clients WHERE id = ?1",
                [client_id],
            )?,
        },
    )
}

/// The money of a project's or client's prices: the project's, else the client's, else the office's.
pub fn currency_for(
    c: &Connection,
    project_id: Option<i64>,
    client_id: Option<i64>,
) -> Result<String> {
    if let Some(id) = project_id
        && let Some(found) = code_of(
            c,
            "SELECT currency_code FROM price_currencies WHERE project_id = ?1",
            [id],
        )?
    {
        return Ok(found);
    }
    if let Some(id) = client_of(c, project_id, client_id)?
        && let Some(found) = client_currency_set(c, id)?
    {
        return Ok(found);
    }
    office_currency(c)
}

/// The currency a new bill of this client starts with: the client's own, else that of its latest
/// bill, else the office's.
pub fn default_currency_for_client(c: &Connection, client_id: Option<i64>) -> Result<String> {
    if let Some(id) = client_id {
        if let Some(found) = client_currency_set(c, id)? {
            return Ok(found);
        }
        if let Some(found) = code_of(
            c,
            "SELECT currency_code FROM invoices WHERE client_id = ?1 AND currency_code IS NOT NULL
             ORDER BY issue_date DESC, id DESC LIMIT 1",
            [id],
        )? {
            return Ok(found);
        }
    }
    office_currency(c)
}

/// See [`crate::price_for`].
pub fn price_for(c: &Connection, q: &PriceQuery) -> Result<Price> {
    let client_id = client_of(c, q.project_id, q.client_id)?;
    let found = find(c, q, client_id)?;
    Ok(Price {
        rate: found.map(|(rate, _)| rate),
        currency: currency_for(c, q.project_id, client_id)?,
        source: found.map_or("none", |(_, source)| source),
    })
}

/// A price as a bill line keeps it: 2 decimals, half up.
pub fn bill_rate(rate: Dec4) -> Result<Dec4> {
    rate.round_to(2)
}

/// The price of a stored hour: its saved price (as a bill keeps it), else the price of today's rules.
pub fn entry_rate(c: &Connection, saved: Option<Dec4>, q: &PriceQuery) -> Result<Option<Dec4>> {
    match saved {
        Some(rate) => Ok(Some(bill_rate(rate)?)),
        None => Ok(price_for(c, q)?.rate),
    }
}

/// See [`crate::cost_for`].
pub fn cost_for(c: &Connection, user_id: i64, day: Date) -> Result<Option<Dec4>> {
    // Dated rows that have begun come first, the latest first; the row without a date last.
    one(
        c,
        "SELECT cost_rate FROM user_cost_rates
         WHERE user_id = ?1 AND (start_date IS NULL OR start_date <= ?2)
         ORDER BY start_date DESC NULLS LAST LIMIT 1",
        params![user_id, day],
    )
}
