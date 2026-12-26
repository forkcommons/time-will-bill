//! Repeating project costs (`recurring_project_costs`): a cost template that makes one cost each
//! time its date comes, and moves to the next date.

use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use twb_core::rusqlite::{Connection, OptionalExtension, params};
use twb_core::{Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::access::project_visible;
use crate::projectcosts::{self, clean};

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

const COLUMNS: &str = "rc.id, rc.project_id, rc.user_id, u.username, rc.description, rc.category,
    rc.category_id, coalesce(ec.name, rc.category), rc.amount, rc.billable, rc.currency_code, rc.frequency,
    rc.interval, rc.next_run_date, rc.start_date, rc.end_date, rc.is_active, rc.ask_amount,
    rc.last_generated_at, rc.created_at, rc.updated_at";

const FROM: &str = "recurring_project_costs rc LEFT JOIN users u ON u.id = rc.user_id
    LEFT JOIN expense_categories ec ON ec.id = rc.category_id";

fn read(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<RecurringCost> {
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

pub fn list(r: &Reader, project_id: i64) -> Result<Vec<RecurringCost>> {
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE rc.project_id = ?1
         ORDER BY rc.next_run_date ASC, rc.id ASC"
    ))?;
    let rows = q.query_map([project_id], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find(c: &Connection, id: i64) -> Result<Option<RecurringCost>> {
    Ok(c.query_row(
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE rc.id = ?1"),
        [id],
        read,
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

fn positive_amount(value: Option<Dec4>) -> Result<Dec4> {
    let Some(amount) = value else {
        return Err(Error::field("amount", "Amount is required."));
    };
    if amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be positive"));
    }
    amount.round_to(2)
}

pub fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 30,
    }
}

/// The next run date of a recurring cost, from its scheduled date (old calculate_next_run_date).
pub fn next_run_date(frequency: &str, interval: i64, from: Date, anchor: Date) -> Result<Date> {
    let interval = interval.max(1);
    match frequency {
        "daily" => Ok(from.add_days(interval)),
        "weekly" => Ok(from.add_days(interval * 7)),
        "monthly" => {
            let index = from.month() as i64 - 1 + interval;
            let year = from.year() + (index.div_euclid(12)) as i32;
            let month = (index.rem_euclid(12) + 1) as u32;
            let day = anchor.day().min(days_in_month(year, month));
            Date::new(year, month, day)
        }
        "yearly" => {
            let year = from.year() + interval as i32;
            let month = anchor.month();
            let day = anchor.day().min(days_in_month(year, month));
            Date::new(year, month, day)
        }
        _ => Err(Error::field(
            "frequency",
            "Choose daily, weekly, monthly or yearly.",
        )),
    }
}

pub fn frequency_ok(text: &str) -> bool {
    matches!(text, "daily" | "weekly" | "monthly" | "yearly")
}

pub fn create(
    tx: &Tx,
    user: &User,
    project_id: i64,
    body: &serde_json::Value,
) -> Result<RecurringCost> {
    project_visible(tx, user, project_id)?;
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
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !frequency_ok(&frequency) {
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
    let ask_amount = bool_field(body, "ask_amount", false);
    let start_date = date_field_opt(body, "start_date", "start date")?.unwrap_or(next_run_date);
    let currency = match body.get("currency_code").and_then(|v| v.as_str()) {
        Some(text) if !text.trim().is_empty() => text.trim().to_ascii_uppercase(),
        _ => crate::currency_for(tx, Some(project_id), None)?,
    };
    let category_id = body.get("category_id").and_then(|v| v.as_i64());
    let category_text = body.get("category").and_then(|v| v.as_str());
    let (category_id, category_value) =
        projectcosts::category(tx, category_id, category_text, None)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO recurring_project_costs (project_id, user_id, description, category, category_id, amount,
             billable, currency_code, frequency, interval, next_run_date, start_date, end_date, is_active,
             ask_amount, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)",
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
            start_date,
            end_date,
            is_active,
            ask_amount,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let cost = find(tx, id)?.ok_or_else(|| Error::internal("recurring cost not saved"))?;
    tx.log(Change::created("recurring_project_cost", id, &cost.description).after(&cost))?;
    Ok(cost)
}

/// After a cost of this recurring one was logged for the period that ends at `end`: an asking one
/// remembers the amount, and `next_run_date` moves past the period (never back).
pub fn after_logged(tx: &Tx, id: i64, amount: Option<Dec4>, end: Date) -> Result<()> {
    let Some(rec) = find(tx, id)? else {
        return Ok(());
    };
    let amount = if rec.ask_amount {
        amount.unwrap_or(rec.amount)
    } else {
        rec.amount
    };
    let mut day = rec.next_run_date;
    if frequency_ok(&rec.frequency) {
        let anchor = rec.start_date.unwrap_or(rec.next_run_date);
        for _ in 0..10000 {
            if day > end {
                break;
            }
            match next_run_date(&rec.frequency, rec.interval, day, anchor) {
                Ok(next) if next > day => day = next,
                _ => break,
            }
        }
    }
    tx.execute(
        "UPDATE recurring_project_costs SET amount = ?1, next_run_date = ?2, last_generated_at = ?3,
             updated_at = ?3 WHERE id = ?4",
        params![amount, day, tx.now(), id],
    )?;
    Ok(())
}

pub fn update(tx: &Tx, user: &User, id: i64, body: &serde_json::Value) -> Result<RecurringCost> {
    let old = find(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    project_visible(tx, user, old.project_id)?;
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
        Some(text) => {
            let text = text.trim().to_ascii_lowercase();
            if !frequency_ok(&text) {
                return Err(Error::field("frequency", "Invalid frequency"));
            }
            text
        }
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
    let start_date = match body.get("start_date") {
        Some(serde_json::Value::Null) => None,
        Some(_) => date_field_opt(body, "start_date", "start date")?,
        None if next_run_date != old.next_run_date => Some(next_run_date),
        None => old.start_date,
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
        Some(text) if !text.trim().is_empty() => text.trim().to_ascii_uppercase(),
        _ => old.currency_code.clone(),
    };
    let category_id_in = body.get("category_id").and_then(|v| v.as_i64());
    let category_in = body.get("category").and_then(|v| v.as_str());
    let (category_id, category_value) = if category_id_in.is_some() || clean(category_in).is_some()
    {
        projectcosts::category(tx, category_id_in, category_in, old.category_id)?
    } else {
        (old.category_id, old.category.clone())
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
            category_value,
            category_id,
            tx.now(),
            id,
        ],
    )?;
    let new = find(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    tx.log(
        Change::updated("recurring_project_cost", id, &old.description)
            .before(&old)
            .after(&new),
    )?;
    Ok(new)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = find(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    let project = project_visible(tx, user, old.project_id)?;
    if !(user.is_admin || old.user_id == user.id) {
        return Err(Error::forbidden());
    }
    tx.execute("DELETE FROM recurring_project_costs WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("recurring_project_cost", id, &old.description)
            .before(&old)
            .after(&json!({"project_name": project.name})),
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
    let next = next_run_date(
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
    let recurring = find(tx, id)?.ok_or_else(|| Error::not_found("Recurring cost not found"))?;
    project_visible(tx, user, recurring.project_id)?;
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
        "SELECT {COLUMNS} FROM {FROM}
         WHERE rc.is_active = 1 AND rc.ask_amount = 0 AND rc.next_run_date <= ?1 ORDER BY rc.next_run_date, rc.id"
    ))?;
    let due = q
        .query_map([today], read)?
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

/// Removes the recurring costs of a project that is deleted.
pub fn delete_for_project(tx: &Tx, project_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM recurring_project_costs WHERE project_id = ?1",
        [project_id],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_run_dates_follow_the_frequency() {
        let from = Date::new(2026, 3, 4).unwrap();
        let anchor = Date::new(2026, 1, 31).unwrap();
        assert_eq!(
            next_run_date("daily", 1, from, anchor).unwrap().to_string(),
            "2026-03-05"
        );
        assert_eq!(
            next_run_date("weekly", 2, from, anchor)
                .unwrap()
                .to_string(),
            "2026-03-18"
        );
        assert_eq!(
            next_run_date("monthly", 1, anchor, anchor)
                .unwrap()
                .to_string(),
            "2026-02-28"
        );
        assert_eq!(
            next_run_date("yearly", 1, from, anchor)
                .unwrap()
                .to_string(),
            "2027-01-31"
        );
    }
}
