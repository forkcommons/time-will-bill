//! Fixed fees of a project (`project_fees`): add, change, bill on a draft and free again. The bill
//! area writes the line of a fee and then marks the fee here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Date, Dec4, Error, Instant, Reader, Result, Tx};

const MAX_NAME: usize = 200;
const MAX_MONTHS: i64 = 60;
/// 9999999999.99, as the old program (`MAX_FEE_AMOUNT`).
const MAX_AMOUNT: Dec4 = Dec4::from_raw(99_999_999_999_900);

#[derive(Debug, Clone, Serialize, TS)]
pub struct Fee {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub fee_date: Date,
    pub amount: Dec4,
    pub invoice_id: Option<i64>,
    pub invoice_item_id: Option<i64>,
    pub is_billed: bool,
    pub invoice_number: Option<String>,
    pub created_by: Option<i64>,
    pub created_at: Instant,
}

impl Fee {
    pub fn is_billed(&self) -> bool {
        self.invoice_item_id.is_some()
    }
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct FeeInput {
    pub name: String,
    pub fee_date: String,
    #[ts(type = "string")]
    pub amount: serde_json::Value,
}

fn refuse(code: &'static str, message: &str) -> Error {
    Error {
        code,
        ..Error::invalid(message)
    }
}

/// The old columns and the bill a fee sits on.
const FROM: &str = "project_fees f LEFT JOIN invoices i ON i.id = f.invoice_id";
const COLUMNS: &str =
    "f.id, f.project_id, f.name, f.fee_date, f.amount, f.invoice_id, f.invoice_item_id,
    f.invoice_item_id IS NOT NULL, i.invoice_number, f.created_by, f.created_at";

fn read(x: &Row) -> twb_core::rusqlite::Result<Fee> {
    Ok(Fee {
        id: x.get(0)?,
        project_id: x.get(1)?,
        name: x.get(2)?,
        fee_date: x.get(3)?,
        amount: x.get(4)?,
        invoice_id: x.get(5)?,
        invoice_item_id: x.get(6)?,
        is_billed: x.get(7)?,
        invoice_number: x.get(8)?,
        created_by: x.get(9)?,
        created_at: x.get(10)?,
    })
}

pub fn get(r: &Reader, id: i64) -> Result<Fee> {
    r.query_row(
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE f.id = ?1"),
        [id],
        read,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Fee not found"))
}

fn list(r: &Reader, filter: &str, value: i64) -> Result<Vec<Fee>> {
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE {filter} ORDER BY f.fee_date, f.id"
    ))?;
    let rows = q.query_map([value], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn of_project(r: &Reader, project_id: i64) -> Result<Vec<Fee>> {
    list(r, "f.project_id = ?1", project_id)
}

/// Sum of these fees.
pub fn total(fees: &[Fee]) -> Result<Dec4> {
    Dec4::sum(fees.iter().map(|f| f.amount))
}

/// A fee's fields. `old_amount`: what a change keeps when the screen sent no amount (a person
/// who may not see prices leaves the field empty).
fn clean_with(input: &FeeInput, old_amount: Option<Dec4>) -> Result<(String, Date, Dec4)> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(refuse("invalid_name", "A fee needs a name."));
    }
    if name.chars().count() > MAX_NAME {
        return Err(refuse(
            "invalid_name",
            "A fee name can be at most 200 characters.",
        ));
    }
    let date = Date::parse(input.fee_date.trim())
        .map_err(|_| refuse("invalid_date", "A fee needs a date."))?;
    let wrong = || refuse("invalid_amount", "A fee needs an amount of zero or more.");
    let text = match &input.amount {
        serde_json::Value::Null => {
            return match old_amount {
                Some(amount) => Ok((name.to_owned(), date, amount)),
                None => Err(wrong()),
            };
        }
        serde_json::Value::String(s) if s.trim().is_empty() => {
            return match old_amount {
                Some(amount) => Ok((name.to_owned(), date, amount)),
                None => Err(wrong()),
            };
        }
        serde_json::Value::String(s) => s.trim().to_owned(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return Err(wrong()),
    };
    let amount = Dec4::parse(&text).map_err(|_| wrong())?;
    if amount.is_negative() {
        return Err(wrong());
    }
    if amount > MAX_AMOUNT {
        return Err(refuse("invalid_amount", "This amount is too large."));
    }
    Ok((name.to_owned(), date, amount.round_to(2)?))
}

fn clean(input: &FeeInput) -> Result<(String, Date, Dec4)> {
    clean_with(input, None)
}

fn insert(
    tx: &Tx,
    project_id: i64,
    name: &str,
    date: Date,
    amount: Dec4,
    user: Option<i64>,
) -> Result<Fee> {
    tx.execute(
        "INSERT INTO project_fees (project_id, name, fee_date, amount, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![project_id, name, date, amount, user, tx.now()],
    )?;
    let fee = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("project_fee", fee.id, name).after(&fee))?;
    Ok(fee)
}

pub fn create(tx: &Tx, project_id: i64, input: &FeeInput, user: Option<i64>) -> Result<Fee> {
    let (name, date, amount) = clean(input)?;
    insert(tx, project_id, &name, date, amount, user)
}

/// One fee a month for `months` (1 to 60), on the same day; the month's last day if it is shorter.
pub fn create_monthly(
    tx: &Tx,
    project_id: i64,
    first: &FeeInput,
    months: i64,
    user: Option<i64>,
) -> Result<Vec<Fee>> {
    if !(1..=MAX_MONTHS).contains(&months) {
        return Err(refuse(
            "invalid_months",
            "Choose a number of months between 1 and 60.",
        ));
    }
    let (name, start, amount) = clean(first)?;
    (0..months)
        .map(|offset| {
            let index = i64::from(start.month()) - 1 + offset;
            let year = start.year() + (index / 12) as i32;
            let month = (index % 12) as u32 + 1;
            let date = (0..4)
                .filter_map(|back| Date::new(year, month, start.day().saturating_sub(back)).ok())
                .next()
                .ok_or_else(|| refuse("invalid_date", "A fee needs a date."))?;
            insert(tx, project_id, &name, date, amount, user)
        })
        .collect()
}

pub fn update(tx: &Tx, id: i64, input: &FeeInput) -> Result<Fee> {
    let old = get(tx, id)?;
    if old.is_billed() {
        return Err(refuse(
            "fee_billed",
            "This fee is on a bill. Take it off the draft bill to change it.",
        ));
    }
    let (name, date, amount) = clean_with(input, Some(old.amount))?;
    tx.execute(
        "UPDATE project_fees SET name = ?1, fee_date = ?2, amount = ?3 WHERE id = ?4",
        params![name, date, amount, id],
    )?;
    let fee = get(tx, id)?;
    tx.log(
        Change::updated("project_fee", id, &name)
            .before(&old)
            .after(&fee),
    )?;
    Ok(fee)
}

pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    if old.is_billed() {
        return Err(refuse(
            "fee_billed",
            "This fee is on a bill. Take it off the draft bill to delete it.",
        ));
    }
    tx.execute("DELETE FROM project_fees WHERE id = ?1", [id])?;
    tx.log(Change::deleted("project_fee", id, &old.name).before(&old))
}

/// A fee on a bill: this stops the project from being deleted.
pub fn has_billed(r: &Reader, project_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM project_fees WHERE project_id = ?1 AND invoice_item_id IS NOT NULL)",
        [project_id],
        |x| x.get(0),
    )?)
}

/// Before "fixed fee" of a project is changed: with a billed fee it cannot go back to hourly.
pub fn check_fixed_fee_change(r: &Reader, project_id: i64, fixed: bool) -> Result<()> {
    if !fixed && has_billed(r, project_id)? {
        return Err(refuse(
            "has_billed_fees",
            "This project has a fee on a bill. Take the fee off its bill before billing the project hourly.",
        ));
    }
    Ok(())
}

/// Unbilled fees of fixed fee projects, oldest first; with `invoice` also the fees on that draft.
pub fn unbilled(r: &Reader, project_ids: &[i64], invoice: Option<i64>) -> Result<Vec<Fee>> {
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE f.project_id IN (SELECT value FROM json_each(?1))
           AND EXISTS (SELECT 1 FROM projects p WHERE p.id = f.project_id AND p.is_fixed_fee = 1)
           AND (f.invoice_item_id IS NULL OR f.invoice_id IS ?2 AND ?2 IS NOT NULL)
         ORDER BY f.fee_date, f.id"
    ))?;
    let rows = q.query_map(params![serde_json::to_string(project_ids)?, invoice], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// "Copy a project": its fees go to the copy, on no bill, with the copier as their creator.
pub fn copy_project(tx: &Tx, from: i64, to: i64, user_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "INSERT INTO project_fees (project_id, name, fee_date, amount, created_by, created_at)
         SELECT ?1, name, fee_date, amount, ?2, ?3 FROM project_fees WHERE project_id = ?4",
        params![to, user_id, tx.now(), from],
    )?)
}

/// Removes the fees of a project that is deleted.
pub fn delete_for_project(tx: &Tx, project_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM project_fees WHERE project_id = ?1",
        [project_id],
    )?)
}

/// The fees that may go on this draft, with the text of each line ("Project: fee"), in the order
/// asked. Refuses as the old program: not a draft, unknown, billed, other client, hourly project.
pub fn check_for_bill(r: &Reader, invoice: i64, fee_ids: &[i64]) -> Result<Vec<(Fee, String)>> {
    let (status, client): (String, Option<i64>) = r
        .query_row(
            "SELECT status, client_id FROM invoices WHERE id = ?1",
            [invoice],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Invoice not found."))?;
    if status != "draft" {
        return Err(refuse(
            "not_draft",
            "Fees can only be added to a draft bill.",
        ));
    }
    let mut out = Vec::new();
    for &id in fee_ids {
        if out.iter().any(|(f, _): &(Fee, String)| f.id == id) {
            continue;
        }
        let fee = get(r, id)?;
        if fee.is_billed() {
            return Err(refuse(
                "fee_billed",
                &format!("The fee '{}' is already on a bill.", fee.name),
            ));
        }
        let (project, owner, fixed): (String, Option<i64>, bool) = r.query_row(
            "SELECT name, client_id, is_fixed_fee FROM projects WHERE id = ?1",
            [fee.project_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )?;
        if owner != client {
            return Err(refuse(
                "wrong_client",
                &format!(
                    "The fee '{}' belongs to another client's project.",
                    fee.name
                ),
            ));
        }
        if !fixed {
            return Err(refuse(
                "not_fixed_fee",
                &format!(
                    "The project of the fee '{}' is billed by the hour.",
                    fee.name
                ),
            ));
        }
        let text = format!("{project}: {}", fee.name);
        out.push((fee, text));
    }
    Ok(out)
}

/// Marks a fee as billed by a line; a fee is never on two bills.
pub fn bill(tx: &Tx, fee_id: i64, invoice: i64, line: i64) -> Result<()> {
    let changed = tx.execute(
        "UPDATE project_fees SET invoice_id = ?1, invoice_item_id = ?2 WHERE id = ?3 AND invoice_item_id IS NULL",
        params![invoice, line, fee_id],
    )?;
    if changed == 0 {
        return Err(refuse("fee_billed", "This fee is already on a bill."));
    }
    Ok(())
}

/// Frees the fees of these lines.
pub fn release_lines(tx: &Tx, line_ids: &[i64]) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE project_fees SET invoice_id = NULL, invoice_item_id = NULL
         WHERE invoice_item_id IN (SELECT value FROM json_each(?1))",
        [serde_json::to_string(line_ids)?],
    )?)
}

/// Frees every fee of a bill that is deleted or cancelled.
pub fn release_invoice(tx: &Tx, invoice: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE project_fees SET invoice_id = NULL, invoice_item_id = NULL
         WHERE invoice_id = ?1 OR invoice_item_id IN (SELECT id FROM invoice_items WHERE invoice_id = ?1)",
        [invoice],
    )?)
}

/// Cancel and reissue: fees billed by old lines point at the copies (`old line -> new line`).
pub fn move_to(tx: &Tx, draft: i64, lines: &BTreeMap<i64, i64>) -> Result<usize> {
    let mut moved = 0;
    for (old, new) in lines {
        moved += tx.execute(
            "UPDATE project_fees SET invoice_id = ?1, invoice_item_id = ?2 WHERE invoice_item_id = ?3",
            params![draft, new, old],
        )?;
    }
    Ok(moved)
}

/// Sum of the fees dated in the period (both days count) per fixed fee project, billed or not.
pub fn totals_by_project(r: &Reader, from: Date, to: Date) -> Result<BTreeMap<i64, Dec4>> {
    let mut q = r.prepare(
        "SELECT f.project_id, sum(f.amount) FROM project_fees f JOIN projects p ON p.id = f.project_id
         WHERE p.is_fixed_fee = 1 AND f.fee_date BETWEEN ?1 AND ?2 GROUP BY f.project_id",
    )?;
    let rows = q.query_map(params![from, to], |x| Ok((x.get(0)?, x.get(1)?)))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
