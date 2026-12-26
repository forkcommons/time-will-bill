//! Costs, recurring costs, extra goods, fixed fees, rate overrides, attachments and milestones of a project.

use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{Connection, OptionalExtension, params};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::rules;
use crate::store;

// ---------------------------------------------------------------------------
// Rate overrides
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct RateOverride {
    pub id: i64,
    pub project_id: i64,
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub user_display_name: Option<String>,
    pub hourly_rate: Dec4,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Date>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const RATE_COLUMNS: &str = "r.id, r.project_id, r.user_id, u.username,
    coalesce(nullif(trim(u.full_name), ''), u.username), r.hourly_rate, r.effective_from, r.effective_to,
    r.created_at, r.updated_at";

fn read_rate(row: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<RateOverride> {
    Ok(RateOverride {
        id: row.get(0)?,
        project_id: row.get(1)?,
        user_id: row.get(2)?,
        username: row.get(3)?,
        user_display_name: row.get(4)?,
        hourly_rate: row.get(5)?,
        effective_from: row.get(6)?,
        effective_to: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn list_rates(r: &Reader, project_id: i64) -> Result<Vec<RateOverride>> {
    let mut q = r.prepare(&format!(
        "SELECT {RATE_COLUMNS} FROM rate_overrides r LEFT JOIN users u ON u.id = r.user_id
         WHERE r.project_id = ?1
         ORDER BY (r.user_id IS NOT NULL) ASC, r.user_id ASC, (r.effective_from IS NOT NULL) ASC,
                  r.effective_from ASC, r.id ASC"
    ))?;
    let rows = q.query_map([project_id], read_rate)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn get_rate(r: &Reader, id: i64) -> Result<RateOverride> {
    Ok(r.query_row(
        &format!(
            "SELECT {RATE_COLUMNS} FROM rate_overrides r LEFT JOIN users u ON u.id = r.user_id WHERE r.id = ?1"
        ),
        [id],
        read_rate,
    )?)
}

pub fn find_rate(r: &Connection, id: i64) -> Result<Option<RateOverride>> {
    Ok(r.query_row(
        &format!(
            "SELECT {RATE_COLUMNS} FROM rate_overrides r LEFT JOIN users u ON u.id = r.user_id WHERE r.id = ?1"
        ),
        [id],
        read_rate,
    )
    .optional()?)
}

pub struct RateInput {
    pub user_id: Option<Option<i64>>,
    pub hourly_rate: Option<Dec4>,
    pub effective_from: Option<Option<Date>>,
    pub effective_to: Option<Option<Date>>,
}

type RateFields = (Option<i64>, Dec4, Option<Date>, Option<Date>);

fn rate_fields(
    c: &Connection,
    project_id: i64,
    user_id: Option<i64>,
    hourly_rate: Option<Dec4>,
    effective_from: Option<Date>,
    effective_to: Option<Date>,
    exclude_id: Option<i64>,
) -> Result<RateFields> {
    let Some(rate) = hourly_rate else {
        return Err(Error::field("hourly_rate", "hourly_rate is required"));
    };
    if rate.is_negative() {
        return Err(Error::field(
            "hourly_rate",
            "hourly_rate must not be negative",
        ));
    }
    let rate = rate.round_to(2)?;
    if let (Some(from), Some(to)) = (effective_from, effective_to)
        && to < from
    {
        return Err(Error::field(
            "effective_to",
            "effective_to must not be before effective_from",
        ));
    }
    if let Some(uid) = user_id {
        let found: Option<i64> = c
            .query_row("SELECT id FROM users WHERE id = ?1", [uid], |x| x.get(0))
            .optional()?;
        if found.is_none() {
            return Err(Error::field("user_id", "User not found"));
        }
    }
    // Inclusive overlap of two windows; None is unbounded.
    let mut q = c.prepare(
        "SELECT effective_from, effective_to FROM rate_overrides
         WHERE project_id = ?1 AND user_id IS ?2 AND (?3 IS NULL OR id <> ?3)",
    )?;
    let existing = q
        .query_map(params![project_id, user_id, exclude_id], |x| {
            Ok((x.get::<_, Option<Date>>(0)?, x.get::<_, Option<Date>>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    for (a_from, a_to) in existing {
        let a_start = a_from.unwrap_or(Date::new(1, 1, 1)?);
        let a_end = a_to.unwrap_or(Date::new(9999, 12, 31)?);
        let b_start = effective_from.unwrap_or(Date::new(1, 1, 1)?);
        let b_end = effective_to.unwrap_or(Date::new(9999, 12, 31)?);
        if b_start <= a_end && a_start <= b_end {
            return Err(Error::field(
                "effective_from",
                "An override for this project and person already overlaps this date range",
            ));
        }
    }
    Ok((user_id, rate, effective_from, effective_to))
}

pub fn create_rate(
    tx: &Tx,
    user: &User,
    project_id: i64,
    input: RateInput,
) -> Result<RateOverride> {
    let raw = store::visible(tx, user, project_id)?;
    if !store::can_edit(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    let user_id = input.user_id.unwrap_or(None);
    let (user_id, rate, from, to) = rate_fields(
        tx,
        project_id,
        user_id,
        input.hourly_rate,
        input.effective_from.unwrap_or(None),
        input.effective_to.unwrap_or(None),
        None,
    )?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO rate_overrides (project_id, user_id, hourly_rate, effective_from, effective_to, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![project_id, user_id, rate, from, to, now],
    )?;
    let id = tx.last_insert_rowid();
    let rate_row = get_rate(tx, id)?;
    tx.log(Change::created("rate_override", id, &raw.name).after(&rate_row))?;
    Ok(rate_row)
}

pub fn update_rate(tx: &Tx, user: &User, id: i64, input: RateInput) -> Result<RateOverride> {
    let old = find_rate(tx, id)?.ok_or_else(|| Error::not_found("Rate override not found"))?;
    let raw = store::visible(tx, user, old.project_id)?;
    if !store::can_edit(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    let user_id = match input.user_id {
        Some(value) => value,
        None => old.user_id,
    };
    let hourly_rate = input.hourly_rate.or(Some(old.hourly_rate));
    let from = match input.effective_from {
        Some(value) => value,
        None => old.effective_from,
    };
    let to = match input.effective_to {
        Some(value) => value,
        None => old.effective_to,
    };
    let (user_id, rate, from, to) =
        rate_fields(tx, old.project_id, user_id, hourly_rate, from, to, Some(id))?;
    tx.execute(
        "UPDATE rate_overrides SET user_id = ?1, hourly_rate = ?2, effective_from = ?3, effective_to = ?4,
             updated_at = ?5 WHERE id = ?6",
        params![user_id, rate, from, to, tx.now(), id],
    )?;
    let new = get_rate(tx, id)?;
    tx.log(
        Change::updated("rate_override", id, &raw.name)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

pub fn delete_rate(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = find_rate(tx, id)?.ok_or_else(|| Error::not_found("Rate override not found"))?;
    let raw = store::visible(tx, user, old.project_id)?;
    if !store::can_edit(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    tx.execute("DELETE FROM rate_overrides WHERE id = ?1", [id])?;
    tx.log(Change::deleted("rate_override", id, &raw.name).before(&old))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Costs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Cost {
    pub id: i64,
    pub project_id: i64,
    pub user_id: i64,
    pub user: Option<String>,
    pub description: String,
    pub category: String,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub amount: Dec4,
    pub currency_code: String,
    pub billable: bool,
    pub invoiced: bool,
    pub invoice_id: Option<i64>,
    pub invoice_item_id: Option<i64>,
    pub recurring_cost_id: Option<i64>,
    pub cost_date: Date,
    pub notes: Option<String>,
    pub receipt_path: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COST_COLUMNS: &str = "pc.id, pc.project_id, pc.user_id, u.username, pc.description, pc.category,
    pc.category_id, coalesce(ec.name, pc.category), pc.amount, pc.currency_code, pc.billable, pc.invoiced,
    pc.invoice_id, pc.invoice_item_id, pc.recurring_cost_id, pc.cost_date, pc.notes, pc.receipt_path,
    pc.created_at, pc.updated_at";

const COST_FROM: &str = "project_costs pc LEFT JOIN users u ON u.id = pc.user_id
    LEFT JOIN expense_categories ec ON ec.id = pc.category_id";

fn read_cost(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<Cost> {
    Ok(Cost {
        id: x.get(0)?,
        project_id: x.get(1)?,
        user_id: x.get(2)?,
        user: x.get(3)?,
        description: x.get(4)?,
        category: x.get(5)?,
        category_id: x.get(6)?,
        category_name: x.get(7)?,
        amount: x.get(8)?,
        currency_code: x.get(9)?,
        billable: x.get(10)?,
        invoiced: x.get(11)?,
        invoice_id: x.get(12)?,
        invoice_item_id: x.get(13)?,
        recurring_cost_id: x.get(14)?,
        cost_date: x.get(15)?,
        notes: x.get(16)?,
        receipt_path: x.get(17)?,
        created_at: x.get(18)?,
        updated_at: x.get(19)?,
    })
}

pub struct CostFilter {
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub category_id: Option<i64>,
    pub category: Option<String>,
}

pub fn list_costs(r: &Reader, project_id: i64, filter: &CostFilter) -> Result<Vec<Cost>> {
    let mut q = r.prepare(&format!(
        "SELECT {COST_COLUMNS} FROM {COST_FROM}
         WHERE pc.project_id = ?1
           AND (?2 IS NULL OR pc.cost_date >= ?2)
           AND (?3 IS NULL OR pc.cost_date <= ?3)
           AND (?4 IS NULL OR pc.category_id = ?4)
           AND (?4 IS NOT NULL OR ?5 IS NULL OR lower(pc.category) = lower(?5))
         ORDER BY pc.cost_date DESC, pc.id DESC"
    ))?;
    let rows = q.query_map(
        params![
            project_id,
            filter.start_date,
            filter.end_date,
            filter.category_id,
            filter.category,
        ],
        read_cost,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_cost(c: &Connection, id: i64) -> Result<Option<Cost>> {
    Ok(c.query_row(
        &format!("SELECT {COST_COLUMNS} FROM {COST_FROM} WHERE pc.id = ?1"),
        [id],
        read_cost,
    )
    .optional()?)
}

fn office_currency(c: &Tx) -> Result<String> {
    c.setting::<String>("currency")
}

/// Resolve `category_id` or the legacy `category` text (old `_apply_cost_category`).
fn resolve_category(
    c: &Connection,
    category_id: Option<i64>,
    category: Option<&str>,
    current_category_id: Option<i64>,
) -> Result<(String, Option<i64>)> {
    if let Some(id) = category_id {
        let row: Option<(String, Option<String>, i64)> = c
            .query_row(
                "SELECT name, code, is_active FROM expense_categories WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        let Some((name, code, is_active)) = row else {
            return Err(Error::field(
                "category_id",
                "Please select a valid category",
            ));
        };
        if is_active == 0 && Some(id) != current_category_id {
            return Err(Error::field(
                "category_id",
                "Please select a valid category",
            ));
        }
        return Ok((code.filter(|s| !s.is_empty()).unwrap_or(name), Some(id)));
    }
    let Some(text) = category.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(Error::field("category", "Please select a valid category"));
    };
    let found: Option<(i64, String, Option<String>)> = c
        .query_row(
            "SELECT id, name, code FROM expense_categories WHERE lower(code) = lower(?1) OR lower(name) = lower(?1) LIMIT 1",
            [text],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    if let Some((id, name, code)) = found {
        let value = code.filter(|s| !s.is_empty()).unwrap_or(name);
        Ok((value, Some(id)))
    } else {
        Ok((text.to_owned(), None))
    }
}

fn positive_amount(value: Option<Dec4>) -> Result<Dec4> {
    let Some(amount) = value else {
        return Err(Error::field("amount", "Amount is required."));
    };
    if amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be positive"));
    }
    amount.round_to(2)
}

pub fn create_cost(
    tx: &Tx,
    user: &User,
    project_id: i64,
    body: &serde_json::Value,
) -> Result<Cost> {
    store::visible(tx, user, project_id)?;
    let description = body
        .get("description")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("description", "Description is required."))?
        .to_owned();
    let amount: Option<Dec4> = match body.get("amount") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => Some(
            serde_json::from_value::<Dec4>(v.clone())
                .map_err(|_| Error::field("amount", "Invalid amount format"))?,
        ),
    };
    let amount = positive_amount(amount)?;
    let cost_date: Date = match body.get("cost_date").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => Date::parse(text.trim())
            .map_err(|_| Error::field("cost_date", "Invalid date format"))?,
        _ => return Err(Error::field("cost_date", "Date is required.")),
    };
    let billable = body
        .get("billable")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let notes = rules::clean_text(
        body.get("notes")
            .and_then(|v| v.as_str())
            .map(str::to_owned),
    );
    let currency = body
        .get("currency_code")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or(office_currency(tx)?);
    let category_id = body.get("category_id").and_then(|v| v.as_i64());
    let category = body.get("category").and_then(|v| v.as_str());
    let (category_value, category_id) = resolve_category(tx, category_id, category, None)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO project_costs (project_id, user_id, description, category, category_id, amount, currency_code,
             billable, invoiced, cost_date, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?11)",
        params![
            project_id,
            user.id,
            description,
            category_value,
            category_id,
            amount,
            currency,
            billable,
            cost_date,
            notes,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let cost = find_cost(tx, id)?.ok_or_else(|| Error::internal("cost not saved"))?;
    tx.log(Change::created("project_cost", id, &cost.description).after(&cost))?;
    Ok(cost)
}

fn cost_locked_invoice(c: &Connection, cost: &Cost) -> Result<Option<String>> {
    if !cost.invoiced {
        return Ok(None);
    }
    let Some(invoice_id) = cost.invoice_id else {
        return Ok(None);
    };
    let row: Option<(String, String)> = c
        .query_row(
            "SELECT invoice_number, status FROM invoices WHERE id = ?1",
            [invoice_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    match row {
        Some((number, status)) if status != "draft" && status != "cancelled" => Ok(Some(number)),
        _ => Ok(None),
    }
}

pub fn update_cost(tx: &Tx, user: &User, id: i64, body: &serde_json::Value) -> Result<Cost> {
    let old = find_cost(tx, id)?.ok_or_else(|| Error::not_found("Cost not found"))?;
    let raw = store::visible(tx, user, old.project_id)?;
    if !(user.is_admin || old.user_id == user.id) {
        return Err(Error::forbidden());
    }
    let description = match body.get("description").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => text.trim().to_owned(),
        Some(_) => return Err(Error::field("description", "Description is required.")),
        None => old.description.clone(),
    };
    let amount = match body.get("amount") {
        None | Some(serde_json::Value::Null) => old.amount,
        Some(v) => positive_amount(Some(
            serde_json::from_value::<Dec4>(v.clone())
                .map_err(|_| Error::field("amount", "Invalid amount format"))?,
        ))?,
    };
    let cost_date = match body.get("cost_date").and_then(|v| v.as_str()) {
        Some(text) => Date::parse(text.trim())
            .map_err(|_| Error::field("cost_date", "Invalid date format"))?,
        None => old.cost_date,
    };
    let billable = match body.get("billable").and_then(|v| v.as_bool()) {
        Some(value) => value,
        None => old.billable,
    };
    let currency = match body.get("currency_code").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => text.trim().to_owned(),
        _ => old.currency_code.clone(),
    };
    let notes = match body.get("notes") {
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(text)) => rules::clean_text(Some(text.clone())),
        _ => old.notes.clone(),
    };
    let category_id_in = body.get("category_id").and_then(|v| v.as_i64());
    let category_in = body.get("category").and_then(|v| v.as_str());
    let category_changed = category_id_in.is_some() || category_in.is_some();
    let (category, category_id) = if category_changed {
        resolve_category(tx, category_id_in, category_in, old.category_id)?
    } else {
        (old.category.clone(), old.category_id)
    };
    let locked = cost_locked_invoice(tx, &old)?;
    if let Some(number) = locked
        && (amount != old.amount
            || cost_date != old.cost_date
            || billable != old.billable
            || currency != old.currency_code)
    {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "cost_locked",
            format!(
                "This cost is on invoice {number}, which was issued: its amount, currency, date and billable flag cannot change, and it cannot be deleted. Cancel the invoice first."
            ),
        ));
    }
    tx.execute(
        "UPDATE project_costs SET description = ?1, amount = ?2, cost_date = ?3, billable = ?4, notes = ?5,
             currency_code = ?6, category = ?7, category_id = ?8, updated_at = ?9 WHERE id = ?10",
        params![
            description,
            amount,
            cost_date,
            billable,
            notes,
            currency,
            category,
            category_id,
            tx.now(),
            id,
        ],
    )?;
    let new = find_cost(tx, id)?.ok_or_else(|| Error::not_found("Cost not found"))?;
    tx.log(
        Change::updated("project_cost", id, &raw.name)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

pub fn delete_cost(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = find_cost(tx, id)?.ok_or_else(|| Error::not_found("Cost not found"))?;
    let raw = store::visible(tx, user, old.project_id)?;
    if !(user.is_admin || old.user_id == user.id) {
        return Err(Error::forbidden());
    }
    if old.invoiced && old.invoice_id.is_some() {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "cost_invoiced",
            "Cannot delete cost that has been invoiced",
        ));
    }
    tx.execute("DELETE FROM project_costs WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("project_cost", id, &old.description)
            .before(&old)
            .after(&json!({"project_name": raw.name})),
    )?;
    Ok(())
}

/// Totals of a list of costs (old get_total_costs).
pub fn costs_totals(costs: &[Cost]) -> Result<(Dec4, Dec4)> {
    let mut all = Dec4::ZERO;
    let mut billable = Dec4::ZERO;
    for cost in costs {
        all = all.add(cost.amount)?;
        if cost.billable {
            billable = billable.add(cost.amount)?;
        }
    }
    Ok((all, billable))
}

// ---------------------------------------------------------------------------
// Recurring costs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecurringCost {
    pub id: i64,
    pub project_id: i64,
    pub user_id: i64,
    pub user: Option<String>,
    pub description: String,
    pub category: String,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub amount: Dec4,
    pub billable: bool,
    pub currency_code: String,
    pub frequency: String,
    pub interval: i64,
    pub next_run_date: Date,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub is_active: bool,
    pub ask_amount: bool,
    pub last_generated_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const RECURRING_COLUMNS: &str = "rc.id, rc.project_id, rc.user_id, u.username, rc.description, rc.category,
    rc.category_id, coalesce(ec.name, rc.category), rc.amount, rc.billable, rc.currency_code, rc.frequency,
    rc.interval, rc.next_run_date, rc.start_date, rc.end_date, rc.is_active, rc.ask_amount,
    rc.last_generated_at, rc.created_at, rc.updated_at";

const RECURRING_FROM: &str = "recurring_project_costs rc LEFT JOIN users u ON u.id = rc.user_id
    LEFT JOIN expense_categories ec ON ec.id = rc.category_id";

fn read_recurring(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<RecurringCost> {
    Ok(RecurringCost {
        id: x.get(0)?,
        project_id: x.get(1)?,
        user_id: x.get(2)?,
        user: x.get(3)?,
        description: x.get(4)?,
        category: x.get(5)?,
        category_id: x.get(6)?,
        category_name: x.get(7)?,
        amount: x.get(8)?,
        billable: x.get(9)?,
        currency_code: x.get(10)?,
        frequency: x.get(11)?,
        interval: x.get(12)?,
        next_run_date: x.get(13)?,
        start_date: x.get(14)?,
        end_date: x.get(15)?,
        is_active: x.get(16)?,
        ask_amount: x.get(17)?,
        last_generated_at: x.get(18)?,
        created_at: x.get(19)?,
        updated_at: x.get(20)?,
    })
}

pub fn list_recurring(r: &Reader, project_id: i64) -> Result<Vec<RecurringCost>> {
    let mut q = r.prepare(&format!(
        "SELECT {RECURRING_COLUMNS} FROM {RECURRING_FROM} WHERE rc.project_id = ?1
         ORDER BY rc.next_run_date ASC, rc.id ASC"
    ))?;
    let rows = q.query_map([project_id], read_recurring)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_recurring(c: &Connection, id: i64) -> Result<Option<RecurringCost>> {
    Ok(c.query_row(
        &format!("SELECT {RECURRING_COLUMNS} FROM {RECURRING_FROM} WHERE rc.id = ?1"),
        [id],
        read_recurring,
    )
    .optional()?)
}

fn bool_field(body: &serde_json::Value, key: &str, default: bool) -> bool {
    body.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

fn date_field_opt(body: &serde_json::Value, key: &str, label: &str) -> Result<Option<Date>> {
    match body.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(serde_json::Value::String(text)) => Date::parse(text.trim())
            .map(Some)
            .map_err(|_| Error::field(key, format!("Invalid {label} format"))),
        _ => Err(Error::field(key, format!("Invalid {label} format"))),
    }
}

pub fn create_recurring(
    tx: &Tx,
    user: &User,
    project_id: i64,
    body: &serde_json::Value,
) -> Result<RecurringCost> {
    store::visible(tx, user, project_id)?;
    let description = body
        .get("description")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("description", "Description is required."))?
        .to_owned();
    let amount: Option<Dec4> = match body.get("amount") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => Some(
            serde_json::from_value::<Dec4>(v.clone())
                .map_err(|_| Error::field("amount", "Invalid amount format"))?,
        ),
    };
    let amount = positive_amount(amount)?;
    let frequency = body
        .get("frequency")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if !rules::frequency_ok(frequency) {
        return Err(Error::field("frequency", "Invalid frequency"));
    }
    let next_run_date = match date_field_opt(body, "next_run_date", "next run date")? {
        Some(date) => date,
        None => return Err(Error::field("next_run_date", "Next run date is required.")),
    };
    let end_date = date_field_opt(body, "end_date", "end date")?;
    let interval = body
        .get("interval")
        .and_then(|v| v.as_i64())
        .unwrap_or(1)
        .max(1);
    let billable = bool_field(body, "billable", true);
    let is_active = bool_field(body, "is_active", true);
    let currency = body
        .get("currency_code")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or(office_currency(tx)?);
    let category_id = body.get("category_id").and_then(|v| v.as_i64());
    let category = body.get("category").and_then(|v| v.as_str());
    let (category_value, category_id) = resolve_category(tx, category_id, category, None)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO recurring_project_costs (project_id, user_id, description, category, category_id, amount,
             billable, currency_code, frequency, interval, next_run_date, start_date, end_date, is_active,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11, ?12, ?13, ?14, ?14)",
        params![
            project_id,
            user.id,
            description,
            category_value,
            category_id,
            amount,
            billable,
            currency,
            frequency,
            interval,
            next_run_date,
            end_date,
            is_active,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let cost =
        find_recurring(tx, id)?.ok_or_else(|| Error::internal("recurring cost not saved"))?;
    tx.log(Change::created("recurring_project_cost", id, &cost.description).after(&cost))?;
    Ok(cost)
}

pub fn update_recurring(
    tx: &Tx,
    user: &User,
    id: i64,
    body: &serde_json::Value,
) -> Result<RecurringCost> {
    let old =
        find_recurring(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    let raw = store::visible(tx, user, old.project_id)?;
    if !(user.is_admin || old.user_id == user.id) {
        return Err(Error::forbidden());
    }
    let description = match body.get("description").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => text.trim().to_owned(),
        Some(_) => return Err(Error::field("description", "Description is required.")),
        None => old.description.clone(),
    };
    let amount = match body.get("amount") {
        None | Some(serde_json::Value::Null) => old.amount,
        Some(v) => positive_amount(Some(
            serde_json::from_value::<Dec4>(v.clone())
                .map_err(|_| Error::field("amount", "Invalid amount format"))?,
        ))?,
    };
    let frequency = match body.get("frequency").and_then(|v| v.as_str()) {
        Some(text) if rules::frequency_ok(text.trim()) => text.trim().to_owned(),
        Some(_) => return Err(Error::field("frequency", "Invalid frequency")),
        None => old.frequency.clone(),
    };
    let next_run_date = match date_field_opt(body, "next_run_date", "next run date")? {
        Some(date) => date,
        None => old.next_run_date,
    };
    let end_date = match body.get("end_date") {
        Some(serde_json::Value::Null) => None,
        Some(_) => date_field_opt(body, "end_date", "end date")?,
        None => old.end_date,
    };
    let start_date = if next_run_date != old.next_run_date {
        Some(next_run_date)
    } else {
        old.start_date
    };
    let interval = body
        .get("interval")
        .and_then(|v| v.as_i64())
        .unwrap_or(old.interval)
        .max(1);
    let billable = body
        .get("billable")
        .and_then(|v| v.as_bool())
        .unwrap_or(old.billable);
    let is_active = body
        .get("is_active")
        .and_then(|v| v.as_bool())
        .unwrap_or(old.is_active);
    let currency = match body.get("currency_code").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => text.trim().to_owned(),
        _ => old.currency_code.clone(),
    };
    let category_id_in = body.get("category_id").and_then(|v| v.as_i64());
    let category_in = body.get("category").and_then(|v| v.as_str());
    let (category, category_id) = if category_id_in.is_some() || category_in.is_some() {
        resolve_category(tx, category_id_in, category_in, old.category_id)?
    } else {
        (old.category.clone(), old.category_id)
    };
    tx.execute(
        "UPDATE recurring_project_costs SET description = ?1, amount = ?2, frequency = ?3, interval = ?4,
             next_run_date = ?5, start_date = ?6, end_date = ?7, billable = ?8, currency_code = ?9,
             is_active = ?10, category = ?11, category_id = ?12, updated_at = ?13 WHERE id = ?14",
        params![
            description,
            amount,
            frequency,
            interval,
            next_run_date,
            start_date,
            end_date,
            billable,
            currency,
            is_active,
            category,
            category_id,
            tx.now(),
            id,
        ],
    )?;
    let new =
        find_recurring(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    tx.log(
        Change::updated("recurring_project_cost", id, &raw.name)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

pub fn delete_recurring(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old =
        find_recurring(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    let raw = store::visible(tx, user, old.project_id)?;
    if !(user.is_admin || old.user_id == user.id) {
        return Err(Error::forbidden());
    }
    tx.execute("DELETE FROM recurring_project_costs WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("recurring_project_cost", id, &old.description)
            .before(&old)
            .after(&json!({"project_name": raw.name})),
    )?;
    Ok(())
}

/// Make one cost from a recurring template and move it to its next date.
fn generate_one(tx: &Tx, recurring: &RecurringCost) -> Result<i64> {
    let today = tx.today()?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO project_costs (project_id, user_id, description, category, category_id, amount,
             currency_code, billable, invoiced, recurring_cost_id, cost_date, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?12, ?12)",
        params![
            recurring.project_id,
            recurring.user_id,
            recurring.description,
            recurring.category,
            recurring.category_id,
            recurring.amount,
            recurring.currency_code,
            recurring.billable,
            recurring.id,
            today,
            format!("Generated from recurring cost #{}", recurring.id),
            now,
        ],
    )?;
    let cost_id = tx.last_insert_rowid();
    let anchor = recurring.start_date.unwrap_or(recurring.next_run_date);
    let next = rules::next_run_date(
        &recurring.frequency,
        recurring.interval,
        recurring.next_run_date,
        anchor,
    )?;
    tx.execute(
        "UPDATE recurring_project_costs SET last_generated_at = ?1, next_run_date = ?2, updated_at = ?1 WHERE id = ?3",
        params![now, next, recurring.id],
    )?;
    Ok(cost_id)
}

/// `generate-now`: make a cost from the template at once, as the old route did.
pub fn generate_now(tx: &Tx, user: &User, id: i64) -> Result<i64> {
    let recurring =
        find_recurring(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    store::visible(tx, user, recurring.project_id)?;
    if !(user.is_admin || recurring.user_id == user.id) {
        return Err(Error::forbidden());
    }
    let cost_id = generate_one(tx, &recurring)?;
    tx.log(
        Change::created("project_cost", cost_id, &recurring.description).describe(format!(
            "Generated a cost from recurring cost #{} on project #{}",
            recurring.id, recurring.project_id
        )),
    )?;
    Ok(cost_id)
}

/// The clock job: every active template whose next date has come makes one cost.
/// Safe to run twice: the template moves to its next date in the same transaction.
pub fn generate_due(tx: &Tx) -> Result<usize> {
    let today = tx.today()?;
    let now = tx.now();
    let mut q = tx.prepare(&format!(
        "SELECT {RECURRING_COLUMNS} FROM {RECURRING_FROM}
         WHERE rc.is_active = 1 AND rc.ask_amount = 0 AND rc.next_run_date <= ?1 ORDER BY rc.next_run_date, rc.id"
    ))?;
    let due = q
        .query_map([today], read_recurring)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut count = 0;
    for recurring in due {
        if let Some(end) = recurring.end_date
            && today > end
        {
            tx.execute(
                "UPDATE recurring_project_costs SET is_active = 0, updated_at = ?1 WHERE id = ?2",
                params![now, recurring.id],
            )?;
            continue;
        }
        generate_one(tx, &recurring)?;
        count += 1;
    }
    Ok(count)
}

// ---------------------------------------------------------------------------
// Extra goods
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Good {
    pub id: i64,
    pub project_id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub category: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub currency_code: String,
    pub billable: bool,
    pub sku: Option<String>,
    pub stock_item_id: Option<i64>,
    pub created_by: i64,
    pub creator: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const GOOD_COLUMNS: &str = "g.id, g.project_id, g.invoice_id, g.name, g.description, g.category, g.quantity,
    g.unit_price, g.total_amount, g.currency_code, g.billable, g.sku, g.stock_item_id, g.created_by, u.username,
    g.created_at, g.updated_at";

const GOOD_FROM: &str = "extra_goods g LEFT JOIN users u ON u.id = g.created_by";

fn read_good(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<Good> {
    Ok(Good {
        id: x.get(0)?,
        project_id: x.get(1)?,
        invoice_id: x.get(2)?,
        name: x.get(3)?,
        description: x.get(4)?,
        category: x.get(5)?,
        quantity: x.get(6)?,
        unit_price: x.get(7)?,
        total_amount: x.get(8)?,
        currency_code: x.get(9)?,
        billable: x.get(10)?,
        sku: x.get(11)?,
        stock_item_id: x.get(12)?,
        created_by: x.get(13)?,
        creator: x.get(14)?,
        created_at: x.get(15)?,
        updated_at: x.get(16)?,
    })
}

pub fn list_goods(r: &Reader, project_id: i64) -> Result<Vec<Good>> {
    let mut q = r.prepare(&format!(
        "SELECT {GOOD_COLUMNS} FROM {GOOD_FROM} WHERE g.project_id = ?1 ORDER BY g.created_at DESC, g.id DESC"
    ))?;
    let rows = q.query_map([project_id], read_good)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_good(c: &Connection, id: i64) -> Result<Option<Good>> {
    Ok(c.query_row(
        &format!("SELECT {GOOD_COLUMNS} FROM {GOOD_FROM} WHERE g.id = ?1"),
        [id],
        read_good,
    )
    .optional()?)
}

const GOOD_CATEGORIES: &[&str] = &["product", "service", "material", "license", "other"];

struct GoodFields {
    name: String,
    description: Option<String>,
    category: String,
    quantity: Dec4,
    unit_price: Dec4,
    total_amount: Dec4,
    sku: Option<String>,
    billable: bool,
    currency_code: String,
    stock_item_id: Option<i64>,
}

fn good_fields(c: &Tx, body: &serde_json::Value, old: Option<&Good>) -> Result<GoodFields> {
    let name = match body.get("name").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => text.trim().to_owned(),
        Some(_) => return Err(Error::field("name", "Name and unit price are required")),
        None => match old {
            Some(g) => g.name.clone(),
            None => return Err(Error::field("name", "Name and unit price are required")),
        },
    };
    let unit_price = match body.get("unit_price") {
        None | Some(serde_json::Value::Null) => old.map(|g| g.unit_price),
        Some(v) => Some(
            serde_json::from_value::<Dec4>(v.clone())
                .map_err(|_| Error::field("unit_price", "Invalid unit price format"))?,
        ),
    };
    let Some(unit_price) = unit_price else {
        return Err(Error::field(
            "unit_price",
            "Name and unit price are required",
        ));
    };
    if unit_price.is_negative() {
        return Err(Error::field("unit_price", "Unit price cannot be negative"));
    }
    let unit_price = unit_price.round_to(2)?;
    let quantity = match body.get("quantity") {
        None | Some(serde_json::Value::Null) => {
            old.map(|g| g.quantity).unwrap_or(Dec4::from_int(1)?)
        }
        Some(v) => serde_json::from_value::<Dec4>(v.clone())
            .map_err(|_| Error::field("quantity", "Invalid quantity format"))?,
    };
    if quantity <= Dec4::ZERO {
        return Err(Error::field("quantity", "Quantity must be positive"));
    }
    let quantity = quantity.round_to(2)?;
    let category = match body.get("category").and_then(|v| v.as_str()) {
        Some(text) if GOOD_CATEGORIES.contains(&text.trim()) => text.trim().to_owned(),
        Some(_) => {
            return Err(Error::field(
                "category",
                "Choose product, service, material, license or other.",
            ));
        }
        None => old
            .map(|g| g.category.clone())
            .unwrap_or_else(|| "product".to_owned()),
    };
    let description = match body.get("description") {
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(text)) => rules::clean_text(Some(text.clone())),
        _ => old.and_then(|g| g.description.clone()),
    };
    let sku = match body.get("sku") {
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(text)) => rules::clean_text(Some(text.clone())),
        _ => old.and_then(|g| g.sku.clone()),
    };
    let billable = body
        .get("billable")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| old.map(|g| g.billable).unwrap_or(true));
    let currency_code = match body.get("currency_code").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => text.trim().to_owned(),
        _ => match old {
            Some(g) => g.currency_code.clone(),
            None => office_currency(c)?,
        },
    };
    let stock_item_id = match body.get("stock_item_id") {
        Some(serde_json::Value::Null) => None,
        Some(v) => Some(
            v.as_i64()
                .ok_or_else(|| Error::field("stock_item_id", "Stock item not found"))?,
        ),
        None => old.and_then(|g| g.stock_item_id),
    };
    if let Some(id) = stock_item_id {
        let found: Option<i64> = c
            .query_row("SELECT id FROM stock_items WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?;
        if found.is_none() {
            return Err(Error::field("stock_item_id", "Stock item not found"));
        }
    }
    let total_amount = quantity.mul_round(unit_price, 2)?;
    Ok(GoodFields {
        name,
        description,
        category,
        quantity,
        unit_price,
        total_amount,
        sku,
        billable,
        currency_code,
        stock_item_id,
    })
}

pub fn create_good(
    tx: &Tx,
    user: &User,
    project_id: i64,
    body: &serde_json::Value,
) -> Result<Good> {
    store::visible(tx, user, project_id)?;
    let f = good_fields(tx, body, None)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO extra_goods (project_id, name, description, category, quantity, unit_price, total_amount,
             currency_code, billable, sku, stock_item_id, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        params![
            project_id,
            f.name,
            f.description,
            f.category,
            f.quantity,
            f.unit_price,
            f.total_amount,
            f.currency_code,
            f.billable,
            f.sku,
            f.stock_item_id,
            user.id,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let good = find_good(tx, id)?.ok_or_else(|| Error::internal("good not saved"))?;
    tx.log(Change::created("extra_good", id, &good.name).after(&good))?;
    Ok(good)
}

pub fn update_good(tx: &Tx, user: &User, id: i64, body: &serde_json::Value) -> Result<Good> {
    let old = find_good(tx, id)?.ok_or_else(|| Error::not_found("Extra good not found"))?;
    let project_id = old
        .project_id
        .ok_or_else(|| Error::not_found("Extra good not found"))?;
    store::visible(tx, user, project_id)?;
    if !(user.is_admin || old.created_by == user.id) {
        return Err(Error::forbidden());
    }
    if let Some(invoice_id) = old.invoice_id {
        let status: Option<String> = tx
            .query_row(
                "SELECT status FROM invoices WHERE id = ?1",
                [invoice_id],
                |x| x.get(0),
            )
            .optional()?;
        if status.as_deref().is_some_and(|s| s != "draft") {
            return Err(Error::new(
                StatusCode::BAD_REQUEST,
                "good_invoiced",
                "This good is on an issued invoice",
            ));
        }
    }
    let f = good_fields(tx, body, Some(&old))?;
    tx.execute(
        "UPDATE extra_goods SET name = ?1, description = ?2, category = ?3, quantity = ?4, unit_price = ?5,
             total_amount = ?6, currency_code = ?7, billable = ?8, sku = ?9, stock_item_id = ?10,
             updated_at = ?11 WHERE id = ?12",
        params![
            f.name,
            f.description,
            f.category,
            f.quantity,
            f.unit_price,
            f.total_amount,
            f.currency_code,
            f.billable,
            f.sku,
            f.stock_item_id,
            tx.now(),
            id,
        ],
    )?;
    let new = find_good(tx, id)?.ok_or_else(|| Error::not_found("Extra good not found"))?;
    tx.log(
        Change::updated("extra_good", id, &new.name)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

pub fn delete_good(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = find_good(tx, id)?.ok_or_else(|| Error::not_found("Extra good not found"))?;
    let project_id = old
        .project_id
        .ok_or_else(|| Error::not_found("Extra good not found"))?;
    store::visible(tx, user, project_id)?;
    if !(user.is_admin || old.created_by == user.id) {
        return Err(Error::forbidden());
    }
    if old.invoice_id.is_some() {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "good_invoiced",
            "Cannot delete extra good that has been added to an invoice",
        ));
    }
    tx.execute("DELETE FROM extra_goods WHERE id = ?1", [id])?;
    tx.log(Change::deleted("extra_good", id, &old.name).before(&old))?;
    Ok(())
}

pub fn goods_totals(goods: &[Good]) -> Result<(Dec4, Dec4)> {
    let mut all = Dec4::ZERO;
    let mut billable = Dec4::ZERO;
    for good in goods {
        all = all.add(good.total_amount)?;
        if good.billable {
            billable = billable.add(good.total_amount)?;
        }
    }
    Ok((all, billable))
}

// ---------------------------------------------------------------------------
// Fixed fees
// ---------------------------------------------------------------------------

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

const FEE_COLUMNS: &str =
    "f.id, f.project_id, f.name, f.fee_date, f.amount, f.invoice_id, f.invoice_item_id,
    f.invoice_item_id IS NOT NULL, i.invoice_number, f.created_by, f.created_at";

const FEE_FROM: &str = "project_fees f LEFT JOIN invoices i ON i.id = f.invoice_id";

fn read_fee(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<Fee> {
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

pub fn list_fees(r: &Reader, project_id: i64) -> Result<Vec<Fee>> {
    let mut q = r.prepare(&format!(
        "SELECT {FEE_COLUMNS} FROM {FEE_FROM} WHERE f.project_id = ?1 ORDER BY f.fee_date ASC, f.id ASC"
    ))?;
    let rows = q.query_map([project_id], read_fee)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_fee(c: &Connection, id: i64) -> Result<Option<Fee>> {
    Ok(c.query_row(
        &format!("SELECT {FEE_COLUMNS} FROM {FEE_FROM} WHERE f.id = ?1"),
        [id],
        read_fee,
    )
    .optional()?)
}

fn fee_project(tx: &Tx, user: &User, project_id: i64) -> Result<store::RawProject> {
    let raw = store::visible(tx, user, project_id)?;
    if !store::can_edit(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    if !raw.is_fixed_fee {
        return Err(Error::not_found("Fixed fee project not found"));
    }
    Ok(raw)
}

pub fn fees_total(fees: &[Fee]) -> Result<Dec4> {
    let mut total = Dec4::ZERO;
    for fee in fees {
        total = total.add(fee.amount)?;
    }
    Ok(total)
}

pub fn create_fee(tx: &Tx, user: &User, project_id: i64, body: &serde_json::Value) -> Result<Fee> {
    let raw = fee_project(tx, user, project_id)?;
    let name = rules::fee_name(body.get("name").and_then(|v| v.as_str()).unwrap_or(""))?;
    let fee_date = body
        .get("fee_date")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("fee_date", "Choose the fee date"))?;
    let fee_date =
        Date::parse(fee_date).map_err(|_| Error::field("fee_date", "Choose a valid date"))?;
    let amount = body
        .get("amount")
        .and_then(|v| serde_json::from_value::<Dec4>(v.clone()).ok());
    let amount = rules::fee_amount_text(amount)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO project_fees (project_id, name, fee_date, amount, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![project_id, name, fee_date, amount, user.id, now],
    )?;
    let id = tx.last_insert_rowid();
    let fee = find_fee(tx, id)?.ok_or_else(|| Error::internal("fee not saved"))?;
    tx.log(Change::created("project_fee", id, &raw.name).after(&fee))?;
    Ok(fee)
}

pub fn create_monthly_fees(
    tx: &Tx,
    user: &User,
    project_id: i64,
    body: &serde_json::Value,
) -> Result<Vec<Fee>> {
    let raw = fee_project(tx, user, project_id)?;
    let name = rules::fee_name(body.get("name").and_then(|v| v.as_str()).unwrap_or(""))?;
    let amount = body
        .get("amount")
        .and_then(|v| serde_json::from_value::<Dec4>(v.clone()).ok());
    let amount = rules::fee_amount_text(amount)?;
    let first_text = body
        .get("first_date")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("first_date", "Choose the first date"))?;
    let first =
        Date::parse(first_text).map_err(|_| Error::field("first_date", "Choose a valid date"))?;
    let months = body
        .get("months")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| Error::field("months", "Enter the number of months, from 1 to 60"))?;
    if !(1..=60).contains(&months) {
        return Err(Error::field(
            "months",
            "Enter the number of months, from 1 to 60",
        ));
    }
    let now = tx.now();
    let mut ids = Vec::new();
    for offset in 0..months {
        let fee_date = rules::month_date(first, offset, first.day())?;
        tx.execute(
            "INSERT INTO project_fees (project_id, name, fee_date, amount, created_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![project_id, name, fee_date, amount, user.id, now],
        )?;
        ids.push(tx.last_insert_rowid());
    }
    let mut out = Vec::new();
    for id in ids {
        out.push(find_fee(tx, id)?.ok_or_else(|| Error::internal("fee not saved"))?);
    }
    tx.log(
        Change::created("project_fee", out[0].id, &raw.name)
            .describe(format!(
                "Added {} monthly fees to \"{}\"",
                out.len(),
                raw.name
            ))
            .after(&out),
    )?;
    Ok(out)
}

pub fn update_fee(tx: &Tx, user: &User, id: i64, body: &serde_json::Value) -> Result<Fee> {
    let old = find_fee(tx, id)?.ok_or_else(|| Error::not_found("Fee not found"))?;
    let raw = fee_project(tx, user, old.project_id)?;
    if old.is_billed {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "fee_billed",
            "This fee is on a bill. Take it off the draft bill to change it.",
        ));
    }
    let name = rules::fee_name(body.get("name").and_then(|v| v.as_str()).unwrap_or(""))?;
    let fee_date = body
        .get("fee_date")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("fee_date", "Choose the fee date"))?;
    let fee_date =
        Date::parse(fee_date).map_err(|_| Error::field("fee_date", "Choose a valid date"))?;
    let amount = body
        .get("amount")
        .and_then(|v| serde_json::from_value::<Dec4>(v.clone()).ok());
    let amount = rules::fee_amount_text(amount)?;
    tx.execute(
        "UPDATE project_fees SET name = ?1, fee_date = ?2, amount = ?3 WHERE id = ?4",
        params![name, fee_date, amount, id],
    )?;
    let new = find_fee(tx, id)?.ok_or_else(|| Error::not_found("Fee not found"))?;
    tx.log(
        Change::updated("project_fee", id, &raw.name)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

pub fn delete_fee(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = find_fee(tx, id)?.ok_or_else(|| Error::not_found("Fee not found"))?;
    let raw = fee_project(tx, user, old.project_id)?;
    if old.is_billed {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "fee_billed",
            "This fee is on a bill. Take it off the draft bill to delete it.",
        ));
    }
    tx.execute("DELETE FROM project_fees WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("project_fee", id, &raw.name)
            .before(&old)
            .after(&json!({"project_name": raw.name})),
    )?;
    Ok(())
}

/// Whether a fee of this project is on a bill (stops project deletion).
pub fn project_has_billed_fee(c: &Connection, project_id: i64) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM project_fees WHERE project_id = ?1 AND invoice_item_id IS NOT NULL)",
        [project_id],
        |x| x.get::<_, i64>(0),
    )? != 0)
}

/// Sum fees dated in the period (inclusive) by project, billed or not, for fixed fee projects.
pub fn fees_total_by_project(
    r: &Reader,
    start_day: Date,
    end_day: Date,
) -> Result<std::collections::BTreeMap<i64, Dec4>> {
    let mut q = r.prepare(
        "SELECT f.project_id, coalesce(sum(f.amount), 0) FROM project_fees f
         JOIN projects p ON p.id = f.project_id
         WHERE p.is_fixed_fee = 1 AND f.fee_date >= ?1 AND f.fee_date <= ?2
         GROUP BY f.project_id ORDER BY f.project_id",
    )?;
    let rows = q.query_map(params![start_day, end_day], |x| {
        Ok((x.get::<_, i64>(0)?, x.get::<_, Dec4>(1)?))
    })?;
    let mut out = std::collections::BTreeMap::new();
    for row in rows {
        let (id, total) = row?;
        out.insert(id, total.round_to(2)?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Attachments (records; the files themselves live in the data folder)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Attachment {
    pub id: i64,
    pub project_id: i64,
    pub filename: String,
    pub original_filename: String,
    pub file_size: i64,
    pub file_size_display: String,
    pub mime_type: Option<String>,
    pub description: Option<String>,
    pub is_visible_to_client: bool,
    pub uploaded_by: i64,
    pub uploader: Option<String>,
    pub uploaded_at: Instant,
    pub file_extension: String,
    pub is_image: bool,
    pub is_pdf: bool,
    pub is_document: bool,
    pub download_url: String,
}

const ATTACHMENT_COLUMNS: &str =
    "a.id, a.project_id, a.filename, a.original_filename, a.file_size, a.mime_type,
    a.description, a.is_visible_to_client, a.uploaded_by, u.username, a.uploaded_at";

const ATTACHMENT_FROM: &str = "project_attachments a LEFT JOIN users u ON u.id = a.uploaded_by";

fn read_attachment(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<Attachment> {
    let original: String = x.get(3)?;
    let size: i64 = x.get(4)?;
    let display = rules::file_size_display(size)
        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let id: i64 = x.get(0)?;
    Ok(Attachment {
        id,
        project_id: x.get(1)?,
        filename: x.get(2)?,
        file_extension: rules::extension_of(&original),
        is_image: rules::is_image(&original),
        is_pdf: rules::is_pdf(&original),
        is_document: rules::is_document(&original),
        original_filename: original,
        file_size: size,
        file_size_display: display,
        mime_type: x.get(5)?,
        description: x.get(6)?,
        is_visible_to_client: x.get(7)?,
        uploaded_by: x.get(8)?,
        uploader: x.get(9)?,
        uploaded_at: x.get(10)?,
        download_url: format!("/api/v1/projects/attachments/{id}/download"),
    })
}

pub fn list_attachments(r: &Reader, project_id: i64) -> Result<Vec<Attachment>> {
    let mut q = r.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM {ATTACHMENT_FROM} WHERE a.project_id = ?1
         ORDER BY a.uploaded_at DESC, a.id DESC"
    ))?;
    let rows = q.query_map([project_id], read_attachment)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_attachment(c: &Connection, id: i64) -> Result<Option<Attachment>> {
    Ok(c.query_row(
        &format!("SELECT {ATTACHMENT_COLUMNS} FROM {ATTACHMENT_FROM} WHERE a.id = ?1"),
        [id],
        read_attachment,
    )
    .optional()?)
}

pub fn attachment_path(c: &Connection, id: i64) -> Result<Option<(i64, String, String)>> {
    Ok(c.query_row(
        "SELECT project_id, file_path, original_filename FROM project_attachments WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )
    .optional()?)
}

pub struct NewAttachment<'a> {
    pub filename: &'a str,
    pub original_filename: &'a str,
    pub file_path: &'a str,
    pub file_size: i64,
    pub mime_type: Option<&'a str>,
    pub description: Option<String>,
    pub is_visible_to_client: bool,
}

pub fn insert_attachment(
    tx: &Tx,
    user: &User,
    project_id: i64,
    new: NewAttachment<'_>,
) -> Result<Attachment> {
    let raw = store::visible(tx, user, project_id)?;
    if !store::can_edit(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO project_attachments (project_id, filename, original_filename, file_path, file_size,
             mime_type, description, is_visible_to_client, uploaded_by, uploaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            project_id,
            new.filename,
            new.original_filename,
            new.file_path,
            new.file_size,
            new.mime_type,
            rules::clean_text(new.description),
            new.is_visible_to_client,
            user.id,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let attachment =
        find_attachment(tx, id)?.ok_or_else(|| Error::internal("attachment not saved"))?;
    tx.log(
        Change::created("project_attachment", id, new.original_filename.to_owned())
            .after(&attachment),
    )?;
    tx.event_for(
        "project.attachment.uploaded",
        json!({"id": attachment.id, "project_id": project_id, "attachment_id": attachment.id}),
        &Audience::new().project(project_id),
    )?;
    Ok(attachment)
}

pub fn delete_attachment(tx: &Tx, user: &User, id: i64) -> Result<(i64, String)> {
    let item = find_attachment(tx, id)?.ok_or_else(|| Error::not_found("Attachment not found"))?;
    let raw = store::visible(tx, user, item.project_id)?;
    if !(user.is_admin || store::can_edit(user, raw.created_by)) {
        return Err(Error::forbidden());
    }
    let path = tx
        .query_row(
            "SELECT file_path FROM project_attachments WHERE id = ?1",
            [id],
            |x| x.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_default();
    tx.execute("DELETE FROM project_attachments WHERE id = ?1", [id])?;
    tx.log(Change::deleted("project_attachment", id, &item.original_filename).before(&item))?;
    tx.event_for(
        "project.attachment.deleted",
        json!({"id": id, "project_id": item.project_id, "attachment_id": id}),
        &Audience::new().project(item.project_id),
    )?;
    Ok((item.project_id, path))
}

// ---------------------------------------------------------------------------
// Milestones (the old projects API reads and makes them)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Milestone {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub due_date: Option<Date>,
    pub status: String,
    pub created_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub is_overdue: bool,
}

pub fn list_milestones(r: &Reader, project_id: i64, today: Date) -> Result<Vec<Milestone>> {
    let mut q = r.prepare(
        "SELECT id, project_id, name, description, due_date, status, created_by, created_at, updated_at
         FROM milestones WHERE project_id = ?1
         ORDER BY (due_date IS NULL) ASC, due_date ASC, name ASC",
    )?;
    let rows = q.query_map([project_id], |x| {
        let due_date: Option<Date> = x.get(4)?;
        let status: String = x.get(5)?;
        let is_overdue = due_date.is_some_and(|d| d < today) && status != "completed";
        Ok(Milestone {
            id: x.get(0)?,
            project_id: x.get(1)?,
            name: x.get(2)?,
            description: x.get(3)?,
            due_date,
            status,
            created_by: x.get(6)?,
            created_at: x.get(7)?,
            updated_at: x.get(8)?,
            is_overdue,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn create_milestone(
    tx: &Tx,
    user: &User,
    project_id: i64,
    body: &serde_json::Value,
) -> Result<Milestone> {
    let raw = store::visible(tx, user, project_id)?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("name", "Name is required"))?
        .to_owned();
    let due_date = match body.get("due_date") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(text)) if text.trim().is_empty() => None,
        Some(serde_json::Value::String(text)) => {
            Some(Date::parse(text.trim()).map_err(|_| Error::field("due_date", "Invalid date"))?)
        }
        _ => return Err(Error::field("due_date", "Invalid date")),
    };
    let description = rules::clean_text(
        body.get("description")
            .and_then(|v| v.as_str())
            .map(str::to_owned),
    );
    let status = body
        .get("status")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("upcoming")
        .to_owned();
    let now = tx.now();
    tx.execute(
        "INSERT INTO milestones (project_id, name, description, due_date, status, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![project_id, name, description, due_date, status, user.id, now],
    )?;
    let id = tx.last_insert_rowid();
    let list = list_milestones(tx, project_id, tx.today()?)?;
    let milestone = list
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| Error::internal("milestone not saved"))?;
    tx.log(
        Change::created("milestone", id, &raw.name)
            .describe(format!(
                "Added milestone \"{}\" to \"{}\"",
                milestone.name, raw.name
            ))
            .after(&milestone),
    )?;
    Ok(milestone)
}
