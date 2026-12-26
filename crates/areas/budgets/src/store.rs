//! Reading and writing the budgets tables (`budget_alerts`, `project_person_budgets`,
//! `project_task_budgets`, `project_budget_settings`, `budget_alert_marks`), and the forecasts
//! that the old `budget_forecasting.py` calculated from time entries and project costs.
//!
//! Time entries, projects, tasks, users and project costs are read with SQL; their areas write them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::Value;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Mail, Reader, Result, Tx, User};

use twb_projects::rules as project_rules;
use twb_projects::store::{RawProject, visible as visible_project};

use crate::rules::{self, State};

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn hours_of(seconds: i64) -> Result<Dec4> {
    if seconds <= 0 {
        return Ok(Dec4::ZERO);
    }
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

// ---------------------------------------------------------------------------
// Budget alerts
// ---------------------------------------------------------------------------

/// One `budget_alerts` row (old BudgetAlert.to_dict).
#[derive(Debug, Clone, Serialize, TS)]
pub struct BudgetAlert {
    pub id: i64,
    pub project_id: i64,
    pub project_name: Option<String>,
    pub alert_type: String,
    pub alert_level: String,
    pub budget_consumed_percent: Dec4,
    pub budget_amount: Dec4,
    pub consumed_amount: Dec4,
    pub message: String,
    pub is_acknowledged: bool,
    pub acknowledged_by: Option<i64>,
    pub acknowledged_at: Option<Instant>,
    pub created_at: Instant,
}

const ALERT_SELECT: &str = "SELECT a.id, a.project_id, p.name, a.alert_type, a.alert_level,
    a.budget_consumed_percent, a.budget_amount, a.consumed_amount, a.message, a.is_acknowledged,
    a.acknowledged_by, a.acknowledged_at, a.created_at
    FROM budget_alerts a LEFT JOIN projects p ON p.id = a.project_id";

fn read_alert(row: &Row) -> twb_core::rusqlite::Result<BudgetAlert> {
    Ok(BudgetAlert {
        id: row.get(0)?,
        project_id: row.get(1)?,
        project_name: row.get(2)?,
        alert_type: row.get(3)?,
        alert_level: row.get(4)?,
        budget_consumed_percent: row.get(5)?,
        budget_amount: row.get(6)?,
        consumed_amount: row.get(7)?,
        message: row.get(8)?,
        is_acknowledged: row.get(9)?,
        acknowledged_by: row.get(10)?,
        acknowledged_at: row.get(11)?,
        created_at: row.get(12)?,
    })
}

fn alert_rows(r: &Reader, clause: &str, values: &[Value]) -> Result<Vec<BudgetAlert>> {
    let sql = format!("{ALERT_SELECT} WHERE {clause} ORDER BY a.created_at DESC, a.id DESC");
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(values), read_alert)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_alert(r: &Reader, id: i64) -> Result<Option<BudgetAlert>> {
    Ok(
        r.query_row(&format!("{ALERT_SELECT} WHERE a.id = ?1"), [id], read_alert)
            .optional()?,
    )
}

pub fn get_alert(r: &Reader, id: i64) -> Result<BudgetAlert> {
    find_alert(r, id)?.ok_or_else(|| Error::not_found("Budget alert not found"))
}

/// The projects a person has logged finished time on, and may open.
/// Logging time alone does not show the budget (old `_own_budget_project_ids`).
pub fn own_budget_project_ids(r: &Reader, user: &User) -> Result<Vec<i64>> {
    let scope = user.scope(r)?;
    let mut q = r.prepare(
        "SELECT DISTINCT project_id FROM time_entries
         WHERE user_id = ?1 AND project_id IS NOT NULL AND end_time IS NOT NULL",
    )?;
    let rows = q.query_map([user.id], |x| x.get::<_, i64>(0))?;
    let mut out = Vec::new();
    for row in rows {
        let id = row?;
        if scope.allows_project(id) {
            out.push(id);
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// True when the project exists and this person may open its budget page.
pub fn can_open_budget(r: &Reader, user: &User, project_id: i64) -> Result<bool> {
    let exists: i64 = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
        [project_id],
        |x| x.get(0),
    )?;
    if exists == 0 {
        return Ok(false);
    }
    if user.is_admin {
        return Ok(true);
    }
    Ok(own_budget_project_ids(r, user)?.contains(&project_id))
}

fn budget_project(r: &Reader, user: &User, project_id: i64) -> Result<RawProject> {
    if !can_open_budget(r, user, project_id)? {
        return Err(Error::not_found("Project not found"));
    }
    twb_projects::store::raw_by_id(r, project_id)?
        .ok_or_else(|| Error::not_found("Project not found"))
}

/// Alerts that this person may see. `old_scope`: only projects worked on (old `/api/budget/alerts`);
/// otherwise the projects this person may open (`?project_id=` still narrows to one).
pub fn alerts(
    r: &Reader,
    user: &User,
    project_id: Option<i64>,
    acknowledged: bool,
    old_scope: bool,
) -> Result<Vec<BudgetAlert>> {
    if let Some(id) = project_id
        && !can_open_budget(r, user, id)?
    {
        return Err(Error::not_found("Project not found"));
    }
    let mut clauses = vec!["a.is_acknowledged = ?".to_owned()];
    let mut values = vec![Value::Integer(i64::from(acknowledged))];
    if let Some(id) = project_id {
        clauses.push("a.project_id = ?".to_owned());
        values.push(Value::Integer(id));
    } else if !user.is_admin {
        let ids = if old_scope {
            own_budget_project_ids(r, user)?
        } else {
            user.scope(r)?.projects.unwrap_or_default()
        };
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        clauses.push(format!("a.project_id IN ({list})"));
    }
    alert_rows(r, &clauses.join(" AND "), &values)
}

/// One page of alerts for the old `/api/v1/budget-alerts` door.
pub struct AlertPage {
    pub items: Vec<BudgetAlert>,
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
}

pub fn alert_page(
    r: &Reader,
    user: &User,
    project_id: Option<i64>,
    page: u32,
    per_page: u32,
) -> Result<AlertPage> {
    if let Some(id) = project_id
        && !can_open_budget(r, user, id)?
    {
        return Err(Error::not_found("Project not found"));
    }
    let page = page.max(1);
    let per_page = per_page.clamp(1, 100);
    let mut clauses = vec!["1=1".to_owned()];
    let mut values = Vec::new();
    if let Some(id) = project_id {
        clauses.push("a.project_id = ?".to_owned());
        values.push(Value::Integer(id));
    } else if !user.is_admin {
        let ids = user.scope(r)?.projects.unwrap_or_default();
        if ids.is_empty() {
            return Ok(AlertPage {
                items: Vec::new(),
                total: 0,
                page,
                per_page,
            });
        }
        let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        clauses.push(format!("a.project_id IN ({list})"));
    }
    let condition = clauses.join(" AND ");
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM budget_alerts a WHERE {condition}"),
        params_from_iter(&values),
        |x| x.get(0),
    )?;
    let mut q = r.prepare(&format!(
        "{ALERT_SELECT} WHERE {condition} ORDER BY a.created_at DESC, a.id DESC LIMIT {per_page} OFFSET {}",
        (page as u64 - 1) * per_page as u64
    ))?;
    let items = q
        .query_map(params_from_iter(&values), read_alert)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(AlertPage {
        items,
        total,
        page,
        per_page,
    })
}

/// One new alert as the old v1 create door accepted it.
pub struct NewAlert {
    pub project_id: i64,
    pub alert_type: String,
    pub alert_level: String,
    pub budget_consumed_percent: Dec4,
    pub budget_amount: Dec4,
    pub consumed_amount: Dec4,
    pub message: String,
}

pub fn insert_alert(tx: &Tx, new: &NewAlert) -> Result<BudgetAlert> {
    tx.execute(
        "INSERT INTO budget_alerts (project_id, alert_type, alert_level, budget_consumed_percent,
             budget_amount, consumed_amount, message, is_acknowledged, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
        params![
            new.project_id,
            new.alert_type,
            new.alert_level,
            new.budget_consumed_percent,
            new.budget_amount,
            new.consumed_amount,
            new.message,
            tx.now()
        ],
    )?;
    let id = tx.last_insert_rowid();
    let alert = get_alert(tx, id)?;
    tx.log(Change::created("budget_alert", id, &alert.message).after(&alert))?;
    tx.event_for(
        "budget_alert.created",
        serde_json::json!({"id": id, "project_id": alert.project_id}),
        &Audience::new().project(alert.project_id),
    )?;
    Ok(alert)
}

/// Marks an alert acknowledged (old `BudgetAlert.acknowledge`). Already acknowledged: unchanged.
pub fn acknowledge(tx: &Tx, user: &User, alert_id: i64) -> Result<BudgetAlert> {
    let old = get_alert(tx, alert_id)?;
    if !can_open_budget(tx, user, old.project_id)? {
        return Err(Error::not_found("Budget alert not found"));
    }
    if old.is_acknowledged {
        return Ok(old);
    }
    let now = tx.now();
    tx.execute(
        "UPDATE budget_alerts SET is_acknowledged = 1, acknowledged_by = ?1, acknowledged_at = ?2 WHERE id = ?3",
        params![user.id, now, alert_id],
    )?;
    let alert = get_alert(tx, alert_id)?;
    tx.log(
        Change::updated("budget_alert", alert_id, &alert.message)
            .before(&old)
            .after(&alert),
    )?;
    tx.event_for(
        "budget_alert.acknowledged",
        serde_json::json!({"id": alert_id, "project_id": alert.project_id}),
        &Audience::new().project(alert.project_id),
    )?;
    Ok(alert)
}

// ---------------------------------------------------------------------------
// Money and hours of a project, a person or a task
// ---------------------------------------------------------------------------

fn range_clauses(clauses: &mut Vec<String>, values: &mut Vec<Value>, range: Option<(Date, Date)>) {
    if let Some((start, end)) = range {
        clauses.push("t.work_date >= ?".to_owned());
        values.push(Value::Text(start.to_string()));
        clauses.push("t.work_date <= ?".to_owned());
        values.push(Value::Text(end.to_string()));
    }
}

fn sum_money(r: &Reader, filter: &str, values: &[Value]) -> Result<Dec4> {
    let rows = twb_prices::money::billable_money(r, filter, values, true)?;
    Dec4::sum(rows.iter().map(|e| e.amount))
}

fn sum_seconds(r: &Reader, filter: &str, values: &[Value]) -> Result<i64> {
    let sql = format!(
        "SELECT coalesce(sum(coalesce(t.duration_seconds, 0)), 0) FROM time_entries t
         WHERE t.end_time IS NOT NULL AND ({filter})"
    );
    let mut q = r.prepare(&sql)?;
    Ok(q.query_row(params_from_iter(values), |x| x.get(0))?)
}

/// (billable money, finished hours) of the finished entries that match.
fn consumed(
    r: &Reader,
    base: &str,
    base_value: Value,
    extra: Option<(&str, Value)>,
    range: Option<(Date, Date)>,
) -> Result<(Dec4, Dec4)> {
    let mut clauses = vec![base.to_owned(), "t.end_time IS NOT NULL".to_owned()];
    let mut values = vec![base_value];
    if let Some((clause, value)) = extra {
        clauses.push(clause.to_owned());
        values.push(value);
    }
    range_clauses(&mut clauses, &mut values, range);
    let filter = clauses.join(" AND ");
    let money = sum_money(r, &filter, &values)?.round_to(2)?;
    let hours = hours_of(sum_seconds(r, &filter, &values)?)?;
    Ok((money, hours))
}

fn project_consumed(
    r: &Reader,
    project_id: i64,
    range: Option<(Date, Date)>,
) -> Result<(Dec4, Dec4)> {
    consumed(
        r,
        "t.project_id = ?",
        Value::Integer(project_id),
        None,
        range,
    )
}

fn person_consumed(
    r: &Reader,
    project_id: i64,
    user_id: i64,
    range: Option<(Date, Date)>,
) -> Result<(Dec4, Dec4)> {
    consumed(
        r,
        "t.project_id = ?",
        Value::Integer(project_id),
        Some(("t.user_id = ?", Value::Integer(user_id))),
        range,
    )
}

fn task_consumed(
    r: &Reader,
    project_id: i64,
    task_id: i64,
    range: Option<(Date, Date)>,
) -> Result<(Dec4, Dec4)> {
    consumed(
        r,
        "t.project_id = ?",
        Value::Integer(project_id),
        Some(("t.task_id = ?", Value::Integer(task_id))),
        range,
    )
}

fn resets_monthly(r: &Reader, project_id: i64) -> Result<bool> {
    let found: Option<bool> = r
        .query_row(
            "SELECT resets_monthly FROM project_budget_settings WHERE project_id = ?1",
            [project_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.unwrap_or(false))
}

fn budget_range_for(r: &Reader, project_id: i64, today: Date) -> Result<Option<(Date, Date)>> {
    rules::budget_range(today, resets_monthly(r, project_id)?)
}

// ---------------------------------------------------------------------------
// Budget status
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct BudgetStatus {
    pub budget_amount: Dec4,
    pub consumed_amount: Dec4,
    pub remaining_amount: Dec4,
    pub consumed_percentage: Dec4,
    pub status: String,
    pub threshold_percent: i64,
    pub project_name: String,
    pub project_id: i64,
    pub budget_hours: Option<Dec4>,
    pub consumed_hours: Option<Dec4>,
    pub remaining_hours: Option<Dec4>,
    pub hours_percentage: Option<Dec4>,
    pub hours_status: Option<String>,
    pub resets_monthly: bool,
}

/// Old `get_budget_status`, plus the hours budget of the agreed plan.
pub fn budget_status(
    r: &Reader,
    raw: &RawProject,
    resets: bool,
    today: Date,
) -> Result<Option<BudgetStatus>> {
    let Some(budget) = raw.budget_amount.filter(|b| !b.is_zero()) else {
        return Ok(None);
    };
    let range = rules::budget_range(today, resets)?;
    let (consumed_money, consumed_hours) = project_consumed(r, raw.id, range)?;
    let threshold = raw.budget_threshold_percent;
    let percentage_raw = consumed_money.percent_of(budget, 4)?;
    let state = rules::state(percentage_raw, threshold)?;
    let percentage = percentage_raw.round_to(1)?;
    let (hours_parts, hours_state) = match raw.estimated_hours.filter(|h| !h.is_zero()) {
        Some(hours_budget) => {
            let raw_percent = consumed_hours.percent_of(hours_budget, 4)?;
            let state = rules::state(raw_percent, threshold)?;
            let percent = raw_percent.round_to(1)?;
            let remaining = hours_budget.sub(consumed_hours)?.round_to(2)?;
            (
                Some((hours_budget, percent, remaining)),
                Some(state.as_str()),
            )
        }
        None => (None, None),
    };
    Ok(Some(BudgetStatus {
        budget_amount: budget,
        consumed_amount: consumed_money,
        remaining_amount: budget.sub(consumed_money)?.round_to(2)?,
        consumed_percentage: percentage,
        status: state.as_str().to_owned(),
        threshold_percent: threshold,
        project_name: raw.name.clone(),
        project_id: raw.id,
        budget_hours: hours_parts.map(|p| p.0),
        consumed_hours: hours_parts.map(|_| consumed_hours),
        remaining_hours: hours_parts.map(|p| p.2),
        hours_percentage: hours_parts.map(|p| p.1),
        hours_status: hours_state.map(str::to_owned),
        resets_monthly: resets,
    }))
}

/// The status of a project this person may open, else "not found" (or `None` without a budget).
pub fn status_of(
    r: &Reader,
    user: &User,
    project_id: i64,
) -> Result<Option<(RawProject, Option<BudgetStatus>)>> {
    let raw = budget_project(r, user, project_id)?;
    let today = r.today()?;
    let resets = resets_monthly(r, project_id)?;
    let status = budget_status(r, &raw, resets, today)?;
    Ok(Some((raw, status)))
}

// ---------------------------------------------------------------------------
// Burn rate, completion estimate, resource allocation, cost trends
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct BurnRate {
    pub daily_burn_rate: Dec4,
    pub weekly_burn_rate: Dec4,
    pub monthly_burn_rate: Dec4,
    pub period_total: Dec4,
    pub period_days: i64,
    pub start_date: Date,
    pub end_date: Date,
}

fn direct_costs(r: &Reader, project_id: i64, start: Date, end: Date) -> Result<Dec4> {
    let total: Dec4 = r.query_row(
        "SELECT coalesce(sum(amount), 0) FROM project_costs
         WHERE project_id = ?1 AND billable = 1 AND cost_date >= ?2 AND cost_date <= ?3",
        params![project_id, start, end],
        |x| x.get(0),
    )?;
    Ok(total)
}

fn period_time_money(
    r: &Reader,
    project_id: i64,
    start: Date,
    end: Date,
) -> Result<Vec<twb_prices::money::EntryMoney>> {
    twb_prices::money::billable_money(
        r,
        "t.project_id = ? AND t.end_time IS NOT NULL AND t.work_date >= ? AND t.work_date <= ?",
        &[
            Value::Integer(project_id),
            Value::Text(start.to_string()),
            Value::Text(end.to_string()),
        ],
        true,
    )
}

/// Old `calculate_burn_rate`: billable hours and billable project costs in the last `days` days.
pub fn calculate_burn_rate(r: &Reader, project_id: i64, days: i64) -> Result<Option<BurnRate>> {
    if twb_projects::store::raw_by_id(r, project_id)?.is_none() {
        return Ok(None);
    }
    let today = r.today()?;
    let start = today.add_days(-days);
    let rows = period_time_money(r, project_id, start, today)?;
    let time_cost = Dec4::sum(rows.iter().map(|e| e.amount))?;
    let costs = direct_costs(r, project_id, start, today)?;
    let total = time_cost.add(costs)?.round_to(2)?;
    let (daily, weekly, monthly) = if days > 0 {
        let days_dec = Dec4::from_int(days)?;
        let daily = total.div_to(days_dec, 2)?;
        let weekly = total
            .mul_round(Dec4::from_int(7)?, 4)?
            .div_to(days_dec, 2)?;
        let monthly = total
            .mul_round(Dec4::from_int(30)?, 4)?
            .div_to(days_dec, 2)?;
        (daily, weekly, monthly)
    } else {
        (Dec4::ZERO, Dec4::ZERO, Dec4::ZERO)
    };
    Ok(Some(BurnRate {
        daily_burn_rate: daily,
        weekly_burn_rate: weekly,
        monthly_burn_rate: monthly,
        period_total: total,
        period_days: days,
        start_date: start,
        end_date: today,
    }))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CompletionEstimate {
    pub estimated_completion_date: Option<Date>,
    pub days_remaining: Option<i64>,
    pub budget_amount: Dec4,
    pub consumed_amount: Dec4,
    pub remaining_budget: Dec4,
    pub daily_burn_rate: Dec4,
    pub confidence: String,
    pub message: String,
}

fn daily_costs(r: &Reader, project_id: i64, start: Date, end: Date) -> Result<Vec<Dec4>> {
    let rows = period_time_money(r, project_id, start, end)?;
    let mut by_day: BTreeMap<Date, Dec4> = BTreeMap::new();
    for row in rows {
        let slot = by_day.entry(row.work_date).or_insert(Dec4::ZERO);
        *slot = slot.add(row.amount)?;
    }
    Ok(by_day.into_values().collect())
}

/// Old `estimate_completion_date`.
pub fn estimate_completion_date(
    r: &Reader,
    project_id: i64,
    analysis_days: i64,
) -> Result<Option<CompletionEstimate>> {
    let Some(raw) = twb_projects::store::raw_by_id(r, project_id)? else {
        return Ok(None);
    };
    let Some(budget) = raw.budget_amount.filter(|b| !b.is_zero()) else {
        return Ok(None);
    };
    let today = r.today()?;
    let resets = resets_monthly(r, project_id)?;
    let range = rules::budget_range(today, resets)?;
    let (consumed, _) = project_consumed(r, project_id, range)?;
    let remaining = budget.sub(consumed)?;
    let Some(burn) = calculate_burn_rate(r, project_id, analysis_days)? else {
        return Ok(None);
    };
    let daily = burn.daily_burn_rate;
    if daily.is_zero() {
        return Ok(Some(CompletionEstimate {
            estimated_completion_date: None,
            days_remaining: None,
            budget_amount: budget,
            consumed_amount: consumed,
            remaining_budget: remaining.round_to(2)?,
            daily_burn_rate: daily,
            confidence: "low".to_owned(),
            message: rules::NO_ACTIVITY_MESSAGE.to_owned(),
        }));
    }
    if remaining <= Dec4::ZERO {
        return Ok(Some(CompletionEstimate {
            estimated_completion_date: Some(today),
            days_remaining: Some(0),
            budget_amount: budget,
            consumed_amount: consumed,
            remaining_budget: remaining.round_to(2)?,
            daily_burn_rate: daily,
            confidence: "high".to_owned(),
            message: rules::EXHAUSTED_MESSAGE.to_owned(),
        }));
    }
    // int(remaining / daily_burn): the whole days left, rounded down.
    let days_remaining =
        i64::try_from((remaining.raw() as i128) / (daily.raw() as i128)).unwrap_or(i64::MAX);
    let estimated = today.add_days(days_remaining);
    let start = today.add_days(-analysis_days);
    let costs = daily_costs(r, project_id, start, today)?;
    let confidence = rules::confidence(&costs);
    Ok(Some(CompletionEstimate {
        estimated_completion_date: Some(estimated),
        days_remaining: Some(days_remaining),
        budget_amount: budget,
        consumed_amount: consumed,
        remaining_budget: remaining.round_to(2)?,
        daily_burn_rate: daily,
        confidence: confidence.to_owned(),
        message: format!("Based on {analysis_days} days of activity"),
    }))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ResourceUser {
    pub user_id: i64,
    pub username: String,
    pub hours: Dec4,
    pub cost: Option<Dec4>,
    pub cost_percentage: Option<Dec4>,
    pub hours_percentage: Dec4,
    pub entry_count: i64,
    pub average_hours_per_entry: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ResourceAllocation {
    pub users: Vec<ResourceUser>,
    pub total_hours: Dec4,
    pub total_cost: Option<Dec4>,
    pub period_days: i64,
    pub start_date: Date,
    pub end_date: Date,
    pub hourly_rate: Option<Dec4>,
}

/// Old `analyze_resource_allocation`. Money (cost and hourly rate) is only shown to people who
/// may see prices.
pub fn analyze_resource_allocation(
    r: &Reader,
    user: &User,
    project_id: i64,
    days: i64,
) -> Result<Option<ResourceAllocation>> {
    let Some(raw) = twb_projects::store::raw_by_id(r, project_id)? else {
        return Ok(None);
    };
    let today = r.today()?;
    let start = today.add_days(-days);
    let mut q = r.prepare(
        "SELECT t.user_id, coalesce(nullif(trim(u.full_name), ''), u.username),
                coalesce(sum(coalesce(t.duration_seconds, 0)), 0), count(t.id)
         FROM time_entries t JOIN users u ON u.id = t.user_id
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL AND t.billable = 1
           AND t.work_date >= ?2 AND t.work_date <= ?3
         GROUP BY t.user_id, u.username, u.full_name
         ORDER BY t.user_id",
    )?;
    struct RowData {
        user_id: i64,
        name: String,
        seconds: i64,
        count: i64,
    }
    let rows = q
        .query_map(params![project_id, start, today], |x| {
            Ok(RowData {
                user_id: x.get(0)?,
                name: x.get(1)?,
                seconds: x.get(2)?,
                count: x.get(3)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let show_prices = user.see_prices();
    if !show_prices {
        let mut users: Vec<ResourceUser> = rows
            .iter()
            .map(|row| -> Result<ResourceUser> {
                let hours = hours_of(row.seconds)?;
                Ok(ResourceUser {
                    user_id: row.user_id,
                    username: row.name.clone(),
                    hours,
                    cost: None,
                    cost_percentage: None,
                    hours_percentage: Dec4::ZERO,
                    entry_count: row.count,
                    average_hours_per_entry: if row.count > 0 {
                        hours.div_to(Dec4::from_int(row.count)?, 2)?
                    } else {
                        Dec4::ZERO
                    },
                })
            })
            .collect::<Result<_>>()?;
        let total_seconds: i64 = rows.iter().map(|r| r.seconds).sum();
        let total_hours = hours_of(total_seconds)?;
        for u in &mut users {
            u.hours_percentage = if total_hours > Dec4::ZERO {
                u.hours.percent_of(total_hours, 1)?
            } else {
                Dec4::ZERO
            };
        }
        users.sort_by(|a, b| b.hours.cmp(&a.hours).then(a.user_id.cmp(&b.user_id)));
        return Ok(Some(ResourceAllocation {
            users,
            total_hours,
            total_cost: None,
            period_days: days,
            start_date: start,
            end_date: today,
            hourly_rate: None,
        }));
    }
    let money_rows = period_time_money(r, project_id, start, today)?;
    let mut cost_by_user: BTreeMap<i64, Dec4> = BTreeMap::new();
    for row in money_rows {
        let slot = cost_by_user.entry(row.user_id).or_insert(Dec4::ZERO);
        *slot = slot.add(row.amount)?;
    }
    let total_seconds: i64 = rows.iter().map(|r| r.seconds).sum();
    let total_hours = hours_of(total_seconds)?;
    let mut total_cost = Dec4::ZERO;
    let mut users: Vec<ResourceUser> = Vec::new();
    for row in &rows {
        let hours = hours_of(row.seconds)?;
        let cost = cost_by_user
            .get(&row.user_id)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .round_to(2)?;
        total_cost = total_cost.add(cost)?;
        users.push(ResourceUser {
            user_id: row.user_id,
            username: row.name.clone(),
            hours,
            cost: Some(cost),
            cost_percentage: None,
            hours_percentage: if total_hours > Dec4::ZERO {
                hours.percent_of(total_hours, 1)?
            } else {
                Dec4::ZERO
            },
            entry_count: row.count,
            average_hours_per_entry: if row.count > 0 {
                hours.div_to(Dec4::from_int(row.count)?, 2)?
            } else {
                Dec4::ZERO
            },
        });
    }
    let total_cost = total_cost.round_to(2)?;
    for u in &mut users {
        u.cost_percentage = Some(match u.cost {
            Some(cost) if total_cost > Dec4::ZERO => cost.percent_of(total_cost, 1)?,
            _ => Dec4::ZERO,
        });
    }
    users.sort_by(|a, b| {
        b.cost
            .unwrap_or(Dec4::ZERO)
            .cmp(&a.cost.unwrap_or(Dec4::ZERO))
            .then(b.hours.cmp(&a.hours))
            .then(a.user_id.cmp(&b.user_id))
    });
    let rate = raw.hourly_rate.unwrap_or(Dec4::ZERO);
    Ok(Some(ResourceAllocation {
        users,
        total_hours,
        total_cost: Some(total_cost),
        period_days: days,
        start_date: start,
        end_date: today,
        hourly_rate: Some(rate),
    }))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TrendPeriod {
    pub period: String,
    pub cost: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CostTrends {
    pub periods: Vec<TrendPeriod>,
    pub trend_direction: String,
    pub average_cost_per_period: Dec4,
    pub trend_percentage: Dec4,
    pub granularity: String,
    pub period_count: i64,
    pub start_date: Date,
    pub end_date: Date,
}

/// Old `analyze_cost_trends`.
pub fn analyze_cost_trends(
    r: &Reader,
    project_id: i64,
    days: i64,
    granularity: &str,
) -> Result<Option<CostTrends>> {
    if twb_projects::store::raw_by_id(r, project_id)?.is_none() {
        return Ok(None);
    }
    let today = r.today()?;
    let start = today.add_days(-days);
    let mut buckets: BTreeMap<String, Dec4> = BTreeMap::new();
    for row in period_time_money(r, project_id, start, today)? {
        let key = rules::cost_period_key(row.work_date, granularity);
        let slot = buckets.entry(key).or_insert(Dec4::ZERO);
        *slot = slot.add(row.amount)?;
    }
    let mut q = r.prepare(
        "SELECT cost_date, amount FROM project_costs
         WHERE project_id = ?1 AND billable = 1 AND cost_date >= ?2 AND cost_date <= ?3",
    )?;
    let costs = q
        .query_map(params![project_id, start, today], |x| {
            Ok((x.get::<_, Date>(0)?, x.get::<_, Dec4>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    for (day, amount) in costs {
        let key = rules::cost_period_key(day, granularity);
        let slot = buckets.entry(key).or_insert(Dec4::ZERO);
        *slot = slot.add(amount)?;
    }
    let mut periods = Vec::new();
    let mut rounded = Vec::new();
    for (period, cost) in buckets {
        let cost = cost.round_to(2)?;
        rounded.push(cost);
        periods.push(TrendPeriod { period, cost });
    }
    let t = rules::trend(&rounded)?;
    Ok(Some(CostTrends {
        periods,
        trend_direction: t.direction.to_owned(),
        average_cost_per_period: t.average,
        trend_percentage: t.percentage,
        granularity: granularity.to_owned(),
        period_count: rounded.len() as i64,
        start_date: start,
        end_date: today,
    }))
}

// ---------------------------------------------------------------------------
// Summary
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct AlertStats {
    pub total_alerts: i64,
    pub unacknowledged_alerts: i64,
    pub critical_alerts: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BudgetSummary {
    pub total_projects: i64,
    pub healthy: i64,
    pub warning: i64,
    pub critical: i64,
    pub over_budget: i64,
    pub total_budget: Dec4,
    pub total_consumed: Dec4,
    pub projects: Vec<BudgetStatus>,
    pub alert_stats: AlertStats,
}

fn project_ids_in(r: &Reader, clause: &str, values: &[Value]) -> Result<Vec<i64>> {
    let mut q = r.prepare(&format!(
        "SELECT id FROM projects WHERE {clause} ORDER BY name, id"
    ))?;
    let rows = q.query_map(params_from_iter(values), |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Old `get_budget_summary`.
pub fn summary(r: &Reader, user: &User) -> Result<BudgetSummary> {
    let today = r.today()?;
    let ids = if user.is_admin {
        project_ids_in(
            r,
            "budget_amount IS NOT NULL AND budget_amount <> 0 AND status = 'active'",
            &[],
        )?
    } else {
        let own = own_budget_project_ids(r, user)?;
        if own.is_empty() {
            Vec::new()
        } else {
            let mut values = vec![Value::Text("active".to_owned())];
            let placeholders = (0..own.len()).map(|_| "?").collect::<Vec<_>>().join(",");
            values.extend(own.iter().map(|id| Value::Integer(*id)));
            project_ids_in(
                r,
                &format!(
                    "budget_amount IS NOT NULL AND budget_amount <> 0 AND status = ? AND id IN ({placeholders})"
                ),
                &values,
            )?
        }
    };
    let mut out = BudgetSummary {
        total_projects: 0,
        healthy: 0,
        warning: 0,
        critical: 0,
        over_budget: 0,
        total_budget: Dec4::ZERO,
        total_consumed: Dec4::ZERO,
        projects: Vec::new(),
        alert_stats: AlertStats::default(),
    };
    for id in ids {
        let Some(raw) = twb_projects::store::raw_by_id(r, id)? else {
            continue;
        };
        let resets = resets_monthly(r, id)?;
        if let Some(status) = budget_status(r, &raw, resets, today)? {
            out.total_projects += 1;
            match status.status.as_str() {
                "healthy" => out.healthy += 1,
                "warning" => out.warning += 1,
                "critical" => out.critical += 1,
                "over_budget" => out.over_budget += 1,
                _ => {}
            }
            if let Some(budget) = raw.budget_amount {
                out.total_budget = out.total_budget.add(budget)?;
            }
            out.total_consumed = out.total_consumed.add(status.consumed_amount)?;
            out.projects.push(status);
        }
    }
    out.total_budget = out.total_budget.round_to(2)?;
    out.total_consumed = out.total_consumed.round_to(2)?;
    // Alert statistics, as old get_alert_summary.
    let stats = if user.is_admin {
        alert_stats(r, None)?
    } else {
        let own = own_budget_project_ids(r, user)?;
        alert_stats(r, Some(&own))?
    };
    out.alert_stats = stats;
    Ok(out)
}

fn alert_stats(r: &Reader, only: Option<&[i64]>) -> Result<AlertStats> {
    let (filter, values): (String, Vec<Value>) = match only {
        Some([]) => return Ok(AlertStats::default()),
        Some(ids) => (
            format!(
                "WHERE project_id IN ({})",
                ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
            ),
            Vec::new(),
        ),
        None => (String::new(), Vec::new()),
    };
    let condition = |extra: &str| -> String {
        if filter.is_empty() {
            format!("WHERE {extra}")
        } else {
            format!("{filter} AND {extra}")
        }
    };
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM budget_alerts {filter}"),
        params_from_iter(&values),
        |x| x.get(0),
    )?;
    let unack: i64 = r.query_row(
        &format!(
            "SELECT count(*) FROM budget_alerts {}",
            condition("is_acknowledged = 0")
        ),
        params_from_iter(&values),
        |x| x.get(0),
    )?;
    let critical: i64 = r.query_row(
        &format!(
            "SELECT count(*) FROM budget_alerts {}",
            condition("is_acknowledged = 0 AND alert_level = 'critical'")
        ),
        params_from_iter(&values),
        |x| x.get(0),
    )?;
    Ok(AlertStats {
        total_alerts: total,
        unacknowledged_alerts: unack,
        critical_alerts: critical,
    })
}

// ---------------------------------------------------------------------------
// Per-person and per-task budgets, monthly reset
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PersonBudget {
    pub id: i64,
    pub project_id: i64,
    pub user_id: i64,
    pub username: String,
    pub name: String,
    pub budget_hours: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
    pub consumed_hours: Dec4,
    pub consumed_amount: Dec4,
    pub hours_percentage: Option<Dec4>,
    pub amount_percentage: Option<Dec4>,
    pub status: String,
}

fn state_of(
    consumed: Dec4,
    budget: Option<Dec4>,
    threshold: i64,
) -> Result<(Option<Dec4>, Option<State>)> {
    match budget.filter(|b| !b.is_zero()) {
        Some(budget) => {
            let percent = consumed.percent_of(budget, 4)?;
            Ok((
                Some(percent.round_to(1)?),
                Some(rules::state(percent, threshold)?),
            ))
        }
        None => Ok((None, None)),
    }
}

pub fn person_budgets(
    r: &Reader,
    raw: &RawProject,
    range: Option<(Date, Date)>,
) -> Result<Vec<PersonBudget>> {
    let mut q = r.prepare(
        "SELECT pb.id, pb.project_id, pb.user_id, u.username,
                coalesce(nullif(trim(u.full_name), ''), u.username), pb.budget_hours, pb.budget_amount
         FROM project_person_budgets pb JOIN users u ON u.id = pb.user_id
         WHERE pb.project_id = ?1 ORDER BY u.username, pb.id",
    )?;
    let rows = q
        .query_map([raw.id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<Dec4>>(5)?,
                row.get::<_, Option<Dec4>>(6)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (id, project_id, user_id, username, name, budget_hours, budget_amount) in rows {
        let (consumed_amount, consumed_hours) = person_consumed(r, project_id, user_id, range)?;
        let (hours_percentage, hours_state) =
            state_of(consumed_hours, budget_hours, raw.budget_threshold_percent)?;
        let (amount_percentage, amount_state) =
            state_of(consumed_amount, budget_amount, raw.budget_threshold_percent)?;
        let status = match (hours_state, amount_state) {
            (Some(a), Some(b)) => rules::worse(a, b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => State::Healthy,
        };
        out.push(PersonBudget {
            id,
            project_id,
            user_id,
            username,
            name,
            budget_hours,
            budget_amount,
            consumed_hours,
            consumed_amount,
            hours_percentage,
            amount_percentage,
            status: status.as_str().to_owned(),
        });
    }
    Ok(out)
}

pub fn person_budget(
    r: &Reader,
    raw: &RawProject,
    user_id: i64,
    range: Option<(Date, Date)>,
) -> Result<Option<PersonBudget>> {
    Ok(person_budgets(r, raw, range)?
        .into_iter()
        .find(|p| p.user_id == user_id))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskBudget {
    pub id: i64,
    pub project_id: i64,
    pub task_id: i64,
    pub task_name: String,
    pub budget_hours: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
    pub consumed_hours: Dec4,
    pub consumed_amount: Dec4,
    pub hours_percentage: Option<Dec4>,
    pub amount_percentage: Option<Dec4>,
    pub threshold_percent: i64,
    pub status: String,
}

pub fn task_budgets(
    r: &Reader,
    raw: &RawProject,
    range: Option<(Date, Date)>,
) -> Result<Vec<TaskBudget>> {
    let mut q = r.prepare(
        "SELECT tb.id, tb.project_id, tb.task_id, t.name, tb.budget_hours, tb.budget_amount,
                tb.threshold_percent
         FROM project_task_budgets tb JOIN tasks t ON t.id = tb.task_id
         WHERE tb.project_id = ?1 ORDER BY t.name, tb.id",
    )?;
    let rows = q
        .query_map([raw.id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<Dec4>>(4)?,
                row.get::<_, Option<Dec4>>(5)?,
                row.get::<_, i64>(6)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (id, project_id, task_id, task_name, budget_hours, budget_amount, threshold_percent) in rows
    {
        let (consumed_amount, consumed_hours) = task_consumed(r, project_id, task_id, range)?;
        let (hours_percentage, hours_state) =
            state_of(consumed_hours, budget_hours, threshold_percent)?;
        let (amount_percentage, amount_state) =
            state_of(consumed_amount, budget_amount, threshold_percent)?;
        let status = match (hours_state, amount_state) {
            (Some(a), Some(b)) => rules::worse(a, b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => State::Healthy,
        };
        out.push(TaskBudget {
            id,
            project_id,
            task_id,
            task_name,
            budget_hours,
            budget_amount,
            consumed_hours,
            consumed_amount,
            hours_percentage,
            amount_percentage,
            threshold_percent,
            status: status.as_str().to_owned(),
        });
    }
    Ok(out)
}

fn positive_budget(value: Option<Dec4>, field: &str, label: &str) -> Result<Option<Dec4>> {
    match value {
        None => Ok(None),
        Some(v) if v <= Dec4::ZERO => Err(Error::field(
            field,
            format!("{label} must be greater than 0."),
        )),
        Some(v) => Ok(Some(v.round_to(2)?)),
    }
}

fn project_for_edit(r: &Reader, user: &User, project_id: i64) -> Result<RawProject> {
    visible_project(r, user, project_id)
}

pub fn set_person_budget(
    tx: &Tx,
    user: &User,
    project_id: i64,
    target_user_id: i64,
    budget_hours: Option<Dec4>,
    budget_amount: Option<Dec4>,
) -> Result<Option<PersonBudget>> {
    let raw = project_for_edit(tx, user, project_id)?;
    let exists: i64 = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1)",
        [target_user_id],
        |x| x.get(0),
    )?;
    if exists == 0 {
        return Err(Error::not_found("User not found"));
    }
    let hours = positive_budget(budget_hours, "budget_hours", "The budget in hours")?;
    let amount = positive_budget(budget_amount, "budget_amount", "The budget in money")?;
    let now = tx.now();
    if hours.is_none() && amount.is_none() {
        tx.execute(
            "DELETE FROM project_person_budgets WHERE project_id = ?1 AND user_id = ?2",
            params![project_id, target_user_id],
        )?;
        return Ok(None);
    }
    tx.execute(
        "INSERT INTO project_person_budgets (project_id, user_id, budget_hours, budget_amount, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT (project_id, user_id) DO UPDATE SET
             budget_hours = excluded.budget_hours, budget_amount = excluded.budget_amount,
             updated_at = excluded.updated_at",
        params![project_id, target_user_id, hours, amount, now],
    )?;
    let today = tx.today()?;
    let range = budget_range_for(tx, project_id, today)?;
    let saved = person_budget(tx, &raw, target_user_id, range)?
        .ok_or_else(|| Error::internal("the person budget was not saved"))?;
    tx.log(Change::updated("project_person_budget", saved.id, &raw.name).after(&saved))?;
    tx.event_for(
        "budget.updated",
        serde_json::json!({"id": project_id, "project_id": project_id}),
        &Audience::new().project(project_id),
    )?;
    Ok(Some(saved))
}

pub fn set_task_budget(
    tx: &Tx,
    user: &User,
    project_id: i64,
    task_id: i64,
    budget_hours: Option<Dec4>,
    budget_amount: Option<Dec4>,
    threshold_percent: Option<i64>,
) -> Result<Option<TaskBudget>> {
    let raw = project_for_edit(tx, user, project_id)?;
    let found: Option<i64> = tx
        .query_row(
            "SELECT project_id FROM tasks WHERE id = ?1",
            [task_id],
            |x| x.get(0),
        )
        .optional()?;
    match found {
        Some(pid) if pid == project_id => {}
        _ => return Err(Error::not_found("Task not found")),
    }
    let hours = positive_budget(budget_hours, "budget_hours", "The budget in hours")?;
    let amount = positive_budget(budget_amount, "budget_amount", "The budget in money")?;
    if hours.is_none() && amount.is_none() {
        tx.execute(
            "DELETE FROM project_task_budgets WHERE project_id = ?1 AND task_id = ?2",
            params![project_id, task_id],
        )?;
        return Ok(None);
    }
    let existing_threshold: Option<i64> = tx
        .query_row(
            "SELECT threshold_percent FROM project_task_budgets WHERE project_id = ?1 AND task_id = ?2",
            params![project_id, task_id],
            |x| x.get(0),
        )
        .optional()?;
    let threshold = match threshold_percent {
        Some(v) => project_rules::threshold_percent(v, raw.budget_threshold_percent)?,
        None => existing_threshold.unwrap_or(raw.budget_threshold_percent),
    };
    tx.execute(
        "INSERT INTO project_task_budgets (project_id, task_id, budget_hours, budget_amount,
             threshold_percent, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT (task_id) DO UPDATE SET project_id = excluded.project_id,
             budget_hours = excluded.budget_hours, budget_amount = excluded.budget_amount,
             threshold_percent = excluded.threshold_percent, updated_at = excluded.updated_at",
        params![project_id, task_id, hours, amount, threshold, tx.now()],
    )?;
    let today = tx.today()?;
    let range = budget_range_for(tx, project_id, today)?;
    let saved = task_budgets(tx, &raw, range)?
        .into_iter()
        .find(|t| t.task_id == task_id)
        .ok_or_else(|| Error::internal("the task budget was not saved"))?;
    tx.log(Change::updated("project_task_budget", saved.id, &raw.name).after(&saved))?;
    tx.event_for(
        "budget.updated",
        serde_json::json!({"id": project_id, "project_id": project_id}),
        &Audience::new().project(project_id),
    )?;
    Ok(Some(saved))
}

pub fn set_resets_monthly(
    tx: &Tx,
    user: &User,
    project_id: i64,
    resets_monthly: bool,
) -> Result<bool> {
    let raw = project_for_edit(tx, user, project_id)?;
    tx.execute(
        "INSERT INTO project_budget_settings (project_id, resets_monthly, updated_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT (project_id) DO UPDATE SET resets_monthly = excluded.resets_monthly,
             updated_at = excluded.updated_at",
        params![project_id, resets_monthly, tx.now()],
    )?;
    tx.log(
        Change::updated("project_budget_settings", project_id, &raw.name)
            .after(&serde_json::json!({"resets_monthly": resets_monthly})),
    )?;
    tx.event_for(
        "budget.updated",
        serde_json::json!({"id": project_id, "project_id": project_id}),
        &Audience::new().project(project_id),
    )?;
    Ok(resets_monthly)
}

// ---------------------------------------------------------------------------
// Checking alerts and sending the mail
// ---------------------------------------------------------------------------

struct BudgetCheck {
    scope: &'static str,
    ref_id: i64,
    subject: String,
    hours: bool,
    budget: Dec4,
    consumed: Dec4,
    threshold: i64,
}

struct CheckLimits {
    hours: Option<Dec4>,
    hours_consumed: Dec4,
    amount: Option<Dec4>,
    amount_consumed: Dec4,
    threshold: i64,
}

fn push_checks(
    checks: &mut Vec<BudgetCheck>,
    scope: &'static str,
    ref_id: i64,
    subject: &str,
    limits: CheckLimits,
) {
    if let Some(budget) = limits.amount.filter(|b| !b.is_zero()) {
        checks.push(BudgetCheck {
            scope,
            ref_id,
            subject: subject.to_owned(),
            hours: false,
            budget,
            consumed: limits
                .amount_consumed
                .round_to(2)
                .unwrap_or(limits.amount_consumed),
            threshold: limits.threshold,
        });
    }
    if let Some(budget) = limits.hours.filter(|b| !b.is_zero()) {
        checks.push(BudgetCheck {
            scope,
            ref_id,
            subject: subject.to_owned(),
            hours: true,
            budget,
            consumed: limits.hours_consumed,
            threshold: limits.threshold,
        });
    }
}

fn mail_recipient(r: &Reader) -> Result<String> {
    r.setting::<String>("company_email")
}

/// Checks every budget of the project and creates the alerts (and the mail) that are due.
/// One alert and one mail are made for each limit and period (old `check_budget_alerts`).
pub fn check_budget_alerts(tx: &Tx, project_id: i64) -> Result<Vec<BudgetAlert>> {
    let Some(raw) = twb_projects::store::raw_by_id(tx, project_id)? else {
        return Ok(Vec::new());
    };
    let today = tx.today()?;
    let resets = resets_monthly(tx, project_id)?;
    let range = rules::budget_range(today, resets)?;
    let key = rules::period_key(today, resets);
    let (project_money, project_hours) = project_consumed(tx, project_id, range)?;
    let threshold = raw.budget_threshold_percent;
    let mut checks = Vec::new();
    push_checks(
        &mut checks,
        "project",
        0,
        "Project",
        CheckLimits {
            hours: raw.estimated_hours,
            hours_consumed: project_hours,
            amount: raw.budget_amount,
            amount_consumed: project_money,
            threshold,
        },
    );
    // People budgets of the project.
    let people: Vec<(i64, String, Option<Dec4>, Option<Dec4>)> = {
        let mut q = tx.prepare(
            "SELECT pb.user_id, coalesce(nullif(trim(u.full_name), ''), u.username),
                    pb.budget_hours, pb.budget_amount
             FROM project_person_budgets pb JOIN users u ON u.id = pb.user_id
             WHERE pb.project_id = ?1 ORDER BY pb.user_id",
        )?;
        q.query_map([project_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (user_id, name, hours, amount) in people {
        let (money, used_hours) = person_consumed(tx, project_id, user_id, range)?;
        let subject = format!("Team member {name}");
        push_checks(
            &mut checks,
            "person",
            user_id,
            &subject,
            CheckLimits {
                hours,
                hours_consumed: used_hours,
                amount,
                amount_consumed: money,
                threshold,
            },
        );
    }
    // Task budgets of the project.
    type TaskBudgetRow = (i64, String, Option<Dec4>, Option<Dec4>, i64);
    let tasks: Vec<TaskBudgetRow> = {
        let mut q = tx.prepare(
            "SELECT tb.task_id, t.name, tb.budget_hours, tb.budget_amount, tb.threshold_percent
             FROM project_task_budgets tb JOIN tasks t ON t.id = tb.task_id
             WHERE tb.project_id = ?1 ORDER BY tb.task_id",
        )?;
        q.query_map([project_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (task_id, name, hours, amount, task_threshold) in tasks {
        let (money, used_hours) = task_consumed(tx, project_id, task_id, range)?;
        let subject = format!("Task {name}");
        push_checks(
            &mut checks,
            "task",
            task_id,
            &subject,
            CheckLimits {
                hours,
                hours_consumed: used_hours,
                amount,
                amount_consumed: money,
                threshold: task_threshold,
            },
        );
    }
    let recipient = mail_recipient(tx)?;
    let mut created = Vec::new();
    for check in checks {
        let percentage = check.consumed.percent_of(check.budget, 1)?;
        let Some(kind) = rules::alert_type(percentage, check.threshold, check.hours)? else {
            continue;
        };
        let already: Option<i64> = tx
            .query_row(
                "SELECT alert_id FROM budget_alert_marks
                 WHERE project_id = ?1 AND scope = ?2 AND ref_id = ?3 AND alert_type = ?4 AND period_key = ?5",
                params![project_id, check.scope, check.ref_id, kind, key],
                |x| x.get(0),
            )
            .optional()?;
        if already.is_some() {
            continue;
        }
        let message = rules::alert_message(
            &kind,
            percentage,
            check.budget,
            check.consumed,
            &check.subject,
            check.hours,
        )?;
        let level = rules::alert_level(&kind);
        let alert = insert_alert(
            tx,
            &NewAlert {
                project_id,
                alert_type: kind.clone(),
                alert_level: level.to_owned(),
                budget_consumed_percent: percentage,
                budget_amount: check.budget,
                consumed_amount: check.consumed,
                message: message.clone(),
            },
        )?;
        tx.execute(
            "INSERT INTO budget_alert_marks (project_id, scope, ref_id, alert_type, period_key, alert_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                project_id,
                check.scope,
                check.ref_id,
                kind,
                key,
                alert.id,
                tx.now()
            ],
        )?;
        if !recipient.trim().is_empty() {
            let subject = format!("Budget alert: {}", raw.name);
            let text = format!("{message}\n\nProject: {}\n", raw.name);
            tx.mail(&Mail::to(recipient.trim(), subject, text))?;
        }
        created.push(alert);
    }
    Ok(created)
}

/// The old `check_project_budget_alerts` job: every active project that has a budget.
/// Safe to run twice (the marks stop a second alert for the same limit and period).
pub async fn check_all_budget_alerts(app: twb_core::App) -> Result<()> {
    let ids: Vec<i64> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT p.id FROM projects p
                 WHERE p.status = 'active' AND (
                     (p.budget_amount IS NOT NULL AND p.budget_amount <> 0)
                     OR (p.estimated_hours IS NOT NULL AND p.estimated_hours <> 0)
                     OR EXISTS (SELECT 1 FROM project_person_budgets b WHERE b.project_id = p.id)
                     OR EXISTS (SELECT 1 FROM project_task_budgets b WHERE b.project_id = p.id)
                 ) ORDER BY p.id",
            )?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    for id in ids {
        if app.stopping() {
            break;
        }
        app.write(move |tx| check_budget_alerts(tx, id).map(|_| ()))
            .await?;
    }
    Ok(())
}

/// Old `notify_budget_alert`: a notification for the client portal.
/// The clients area has no public "create notification" yet, so this writes the table with SQL.
pub fn notify_budget_alert(
    tx: &Tx,
    project_id: i64,
    client_id: i64,
    budget_percentage: Dec4,
) -> Result<Option<i64>> {
    let Some(raw) = twb_projects::store::raw_by_id(tx, project_id)? else {
        return Ok(None);
    };
    let percent = budget_percentage.format(0)?;
    tx.execute(
        "INSERT INTO client_notifications (client_id, type, title, message, link_url, link_text,
             is_read, extra_data, created_at)
         VALUES (?1, 'budget_alert', ?2, ?3, '/client-portal/projects', 'View Project', 0, ?4, ?5)",
        params![
            client_id,
            format!("Budget Alert: {}", raw.name),
            format!(
                "Project {} has reached {}% of its budget.",
                raw.name, percent
            ),
            serde_json::json!({"project_id": project_id, "budget_percentage": budget_percentage})
                .to_string(),
            tx.now()
        ],
    )?;
    Ok(Some(tx.last_insert_rowid()))
}

// ---------------------------------------------------------------------------
// The whole budget view of one project
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserOption {
    pub id: i64,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskOption {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BudgetChoices {
    pub users: Vec<UserOption>,
    pub tasks: Vec<TaskOption>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectBudgetView {
    pub project_id: i64,
    pub project_name: String,
    pub project_status: String,
    pub status: Option<BudgetStatus>,
    pub burn_rate: BurnRate,
    pub completion_estimate: Option<CompletionEstimate>,
    pub resource_allocation: ResourceAllocation,
    pub cost_trends: CostTrends,
    pub alerts: Vec<BudgetAlert>,
    pub resets_monthly: bool,
    pub people: Vec<PersonBudget>,
    pub tasks: Vec<TaskBudget>,
    pub choices: BudgetChoices,
}

fn choices(r: &Reader, project_id: i64) -> Result<BudgetChoices> {
    let users = {
        let mut q = r.prepare(
            "SELECT id, username, coalesce(nullif(trim(full_name), ''), username)
             FROM users WHERE is_active = 1 AND anonymized_at IS NULL ORDER BY username, id",
        )?;
        let rows = q.query_map([], |x| {
            Ok(UserOption {
                id: x.get(0)?,
                username: x.get(1)?,
                name: x.get(2)?,
            })
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let tasks = {
        let mut q = r.prepare(
            "SELECT id, name FROM tasks WHERE project_id = ?1 AND status <> 'cancelled' ORDER BY name, id",
        )?;
        let rows = q.query_map([project_id], |x| {
            Ok(TaskOption {
                id: x.get(0)?,
                name: x.get(1)?,
            })
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    Ok(BudgetChoices { users, tasks })
}

pub fn view(r: &Reader, user: &User, project_id: i64) -> Result<ProjectBudgetView> {
    let raw = budget_project(r, user, project_id)?;
    let today = r.today()?;
    let resets = resets_monthly(r, project_id)?;
    let range = rules::budget_range(today, resets)?;
    let status = budget_status(r, &raw, resets, today)?;
    let burn_rate = calculate_burn_rate(r, project_id, 30)?
        .ok_or_else(|| Error::not_found("Project not found"))?;
    let completion_estimate = estimate_completion_date(r, project_id, 30)?;
    let resource_allocation = analyze_resource_allocation(r, user, project_id, 30)?
        .ok_or_else(|| Error::not_found("Project not found"))?;
    let mut cost_trends = analyze_cost_trends(r, project_id, 90, "week")?
        .ok_or_else(|| Error::not_found("Project not found"))?;
    // The view shows week trends, as the old project detail page did.
    if cost_trends.granularity != "week" {
        cost_trends = analyze_cost_trends(r, project_id, 90, "week")?
            .ok_or_else(|| Error::not_found("Project not found"))?;
    }
    let alerts = alert_rows(
        r,
        "a.project_id = ? AND a.is_acknowledged = 0",
        &[Value::Integer(project_id)],
    )?;
    let people = person_budgets(r, &raw, range)?;
    let tasks = task_budgets(r, &raw, range)?;
    Ok(ProjectBudgetView {
        project_id,
        project_name: raw.name.clone(),
        project_status: raw.status.as_str().to_owned(),
        status,
        burn_rate,
        completion_estimate,
        resource_allocation,
        cost_trends,
        alerts,
        resets_monthly: resets,
        people,
        tasks,
        choices: choices(r, project_id)?,
    })
}

// ---------------------------------------------------------------------------
// Warning on the timesheet when an entry goes over a budget
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimesheetWarning {
    pub scope: String,
    pub scope_id: i64,
    pub unit: String,
    pub level: String,
    pub percentage: Dec4,
    pub message: String,
    pub budget: Dec4,
    pub consumed: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimesheetWarningReply {
    pub warnings: Vec<TimesheetWarning>,
}

struct WarningLimits {
    budget_hours: Option<Dec4>,
    hours_after: Option<Dec4>,
    budget_money: Option<Dec4>,
    money_after: Option<Dec4>,
    threshold: i64,
}

fn warning_of(
    out: &mut Vec<TimesheetWarning>,
    scope: &str,
    scope_id: i64,
    subject: &str,
    limits: WarningLimits,
) -> Result<()> {
    let WarningLimits {
        budget_hours,
        hours_after,
        budget_money,
        money_after,
        threshold,
    } = limits;
    let mut add = |unit: &str, budget: Dec4, after: Dec4, hours: bool| -> Result<()> {
        if budget <= Dec4::ZERO {
            return Ok(());
        }
        let percentage = after.percent_of(budget, 1)?;
        let level = if after >= budget {
            "critical"
        } else if percentage >= Dec4::from_int(threshold)? {
            "warning"
        } else {
            return Ok(());
        };
        let message = if hours {
            format!(
                "Adding this entry takes {subject} to {}% of its hours budget ({} of {} h)",
                percentage.format(1)?,
                after.format(2)?,
                budget.format(2)?
            )
        } else {
            format!(
                "Adding this entry takes {subject} to {}% of its budget (${} of ${})",
                percentage.format(1)?,
                after.format(2)?,
                budget.format(2)?
            )
        };
        out.push(TimesheetWarning {
            scope: scope.to_owned(),
            scope_id,
            unit: unit.to_owned(),
            level: level.to_owned(),
            percentage,
            message,
            budget,
            consumed: after,
        });
        Ok(())
    };
    if let (Some(budget), Some(after)) = (budget_money, money_after) {
        add("money", budget, after, false)?;
    }
    if let (Some(budget), Some(after)) = (budget_hours, hours_after) {
        add("hours", budget, after, true)?;
    }
    Ok(())
}

/// The warnings for an entry of `hours` hours that this person is about to save (or has saved):
/// project, person and task budgets that the entry takes to the threshold or over.
pub fn timesheet_warnings(
    r: &Reader,
    user: &User,
    project_id: i64,
    task_id: Option<i64>,
    work_date: Date,
    hours: Dec4,
) -> Result<Vec<TimesheetWarning>> {
    let raw = visible_project(r, user, project_id)?;
    let resets = resets_monthly(r, project_id)?;
    let range = if resets {
        Some(rules::month_range(work_date)?)
    } else {
        None
    };
    // What this entry is worth at the price of its day.
    let price = twb_prices::price_for(
        r,
        &twb_prices::PriceQuery {
            user_id: user.id,
            project_id: Some(project_id),
            client_id: Some(raw.client_id),
            task_id,
            work_date,
        },
    )?;
    let money = match price.rate {
        Some(rate) => hours.mul_round(rate, 2)?,
        None => Dec4::ZERO,
    };
    let threshold = raw.budget_threshold_percent;
    let mut out = Vec::new();
    let (project_money, project_hours) = project_consumed(r, project_id, range)?;
    warning_of(
        &mut out,
        "project",
        project_id,
        &format!("project {}", raw.name),
        WarningLimits {
            budget_hours: raw.estimated_hours,
            hours_after: Some(project_hours.add(hours)?),
            budget_money: raw.budget_amount,
            money_after: Some(project_money.add(money)?),
            threshold,
        },
    )?;
    if let Some(pb) = person_budget(r, &raw, user.id, range)? {
        let (person_money, person_hours) = person_consumed(r, project_id, user.id, range)?;
        warning_of(
            &mut out,
            "person",
            user.id,
            &format!("your budget on {}", raw.name),
            WarningLimits {
                budget_hours: pb.budget_hours,
                hours_after: Some(person_hours.add(hours)?),
                budget_money: pb.budget_amount,
                money_after: Some(person_money.add(money)?),
                threshold,
            },
        )?;
    }
    if let Some(task_id) = task_id
        && let Some(tb) = task_budgets(r, &raw, range)?
            .into_iter()
            .find(|t| t.task_id == task_id)
    {
        let (task_money, task_hours) = task_consumed(r, project_id, task_id, range)?;
        warning_of(
            &mut out,
            "task",
            task_id,
            &format!("task {}", tb.task_name),
            WarningLimits {
                budget_hours: tb.budget_hours,
                hours_after: Some(task_hours.add(hours)?),
                budget_money: tb.budget_amount,
                money_after: Some(task_money.add(money)?),
                threshold: tb.threshold_percent,
            },
        )?;
    }
    if !user.see_prices() {
        out.retain(|w| w.unit == "hours");
    }
    Ok(out)
}

/// Old input helpers of the old project budget form.
pub fn clean_date(value: Option<String>, field: &str) -> Result<Option<Date>> {
    match clean(value) {
        None => Ok(None),
        Some(text) => Date::parse(&text)
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a date, like 2026-03-04.")),
    }
}

/// The input of the old v1 budget alert create door.
#[derive(Debug, Clone, Deserialize)]
pub struct AlertInput {
    pub project_id: Option<i64>,
    pub alert_type: Option<String>,
    pub alert_level: Option<String>,
    pub budget_consumed_percent: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
    pub consumed_amount: Option<Dec4>,
    pub message: Option<String>,
}

pub fn new_alert_from_input(input: AlertInput) -> Result<NewAlert> {
    let mut missing = Vec::new();
    if input.project_id.is_none() {
        missing.push("project_id");
    }
    if input
        .alert_type
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        missing.push("alert_type");
    }
    if input.budget_consumed_percent.is_none() {
        missing.push("budget_consumed_percent");
    }
    if input.budget_amount.is_none() {
        missing.push("budget_amount");
    }
    if input.consumed_amount.is_none() {
        missing.push("consumed_amount");
    }
    if input.message.as_deref().is_none_or(|s| s.trim().is_empty()) {
        missing.push("message");
    }
    if !missing.is_empty() {
        return Err(Error::invalid(format!(
            "Missing required fields: {}",
            missing.join(", ")
        )));
    }
    Ok(NewAlert {
        project_id: input.project_id.unwrap_or(0),
        alert_type: input.alert_type.unwrap_or_default().trim().to_owned(),
        alert_level: input
            .alert_level
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "info".to_owned()),
        budget_consumed_percent: input.budget_consumed_percent.unwrap_or(Dec4::ZERO),
        budget_amount: input.budget_amount.unwrap_or(Dec4::ZERO),
        consumed_amount: input.consumed_amount.unwrap_or(Dec4::ZERO),
        message: input.message.unwrap_or_default().trim().to_owned(),
    })
}

// ---------------------------------------------------------------------------
// Estimates vs actuals (old EstimateActualsService.get_report)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskVariance {
    pub task_id: i64,
    pub task_name: String,
    pub project_id: i64,
    pub estimated_hours: Option<Dec4>,
    pub actual_hours: Dec4,
    pub variance_hours: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectVariance {
    pub project_id: i64,
    pub project_name: String,
    pub estimated_hours: Option<Dec4>,
    pub actual_hours: Dec4,
    pub variance_hours: Option<Dec4>,
    pub task_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EstimateActuals {
    pub projects: Vec<ProjectVariance>,
    pub tasks: Vec<TaskVariance>,
}

/// Compare the estimated hours of projects and tasks with the logged hours.
/// A person without the right to see all projects only gets the projects they may open.
pub fn estimate_actuals(r: &Reader, user: &User) -> Result<EstimateActuals> {
    let allowed: Option<Vec<i64>> = if user.is_admin {
        None
    } else {
        Some(user.scope(r)?.projects.unwrap_or_default())
    };
    let project_allowed = match &allowed {
        None => "1=1".to_owned(),
        Some(ids) if ids.is_empty() => "0=1".to_owned(),
        Some(ids) => format!(
            "p.id IN ({})",
            ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        ),
    };
    let mut project_query = r.prepare(&format!(
        "SELECT p.id, p.name, p.estimated_hours FROM projects p
         WHERE p.status <> 'cancelled' AND {project_allowed}
         ORDER BY twb_lower(p.name), p.id"
    ))?;
    let projects: Vec<(i64, String, Option<Dec4>)> = project_query
        .query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let task_allowed = match &allowed {
        None => "1=1".to_owned(),
        Some(ids) if ids.is_empty() => "0=1".to_owned(),
        Some(ids) => format!(
            "t.project_id IN ({})",
            ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        ),
    };
    let mut task_query = r.prepare(&format!(
        "SELECT t.id, t.name, t.project_id, t.estimated_hours,
                coalesce((SELECT sum(coalesce(e.duration_seconds, 0)) FROM time_entries e
                          WHERE e.task_id = t.id AND e.end_time IS NOT NULL), 0)
         FROM tasks t JOIN projects p ON p.id = t.project_id
         WHERE p.status <> 'cancelled' AND {task_allowed}
         ORDER BY t.project_id, twb_lower(t.name), t.id"
    ))?;
    let mut task_rows = Vec::new();
    for row in task_query.query_map([], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, Option<Dec4>>(3)?,
            x.get::<_, i64>(4)?,
        ))
    })? {
        let (task_id, task_name, project_id, estimated, seconds) = row?;
        let actual = hours_of(seconds)?;
        let variance = match estimated {
            Some(est) => Some(actual.sub(est)?.round_to(2)?),
            None => None,
        };
        task_rows.push(TaskVariance {
            task_id,
            task_name,
            project_id,
            estimated_hours: estimated,
            actual_hours: actual,
            variance_hours: variance,
        });
    }
    let mut project_rows = Vec::new();
    for (project_id, project_name, estimated) in projects {
        let mine: Vec<&TaskVariance> = task_rows
            .iter()
            .filter(|t| t.project_id == project_id)
            .collect();
        let task_estimated_sum =
            Dec4::sum(mine.iter().map(|t| t.estimated_hours.unwrap_or(Dec4::ZERO)))?.round_to(2)?;
        let task_actual_sum = Dec4::sum(mine.iter().map(|t| t.actual_hours))?.round_to(2)?;
        let effective = match estimated {
            Some(est) => Some(est),
            None if task_estimated_sum > Dec4::ZERO => Some(task_estimated_sum),
            None => None,
        };
        let variance = match effective {
            Some(est) => Some(task_actual_sum.sub(est)?.round_to(2)?),
            None => None,
        };
        project_rows.push(ProjectVariance {
            project_id,
            project_name,
            estimated_hours: effective,
            actual_hours: task_actual_sum,
            variance_hours: variance,
            task_count: mine.len() as i64,
        });
    }
    project_rows.sort_by(|a, b| {
        a.project_name
            .to_lowercase()
            .cmp(&b.project_name.to_lowercase())
            .then(a.project_id.cmp(&b.project_id))
    });
    Ok(EstimateActuals {
        projects: project_rows,
        tasks: task_rows,
    })
}
