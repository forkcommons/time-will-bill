//! The old analytics and productivity doors: charts over the hours, insights, revenue metrics,
//! the profitability rows, and the personal productivity statistics.

use std::collections::{BTreeMap, HashMap};

use chrono::Timelike;
use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, params, params_from_iter};
use twb_core::{Date, Dec4, Instant, Reader, Result, User};

use crate::rules;
use crate::store::{self, ProfitFilters};

const PALETTE: [&str; 10] = [
    "#4F46E5", "#10b981", "#f59e0b", "#ef4444", "#8b5cf6", "#06b6d4", "#84cc16", "#f97316",
    "#ec4899", "#6366f1",
];
const DOW: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn text(t: &str) -> Sql {
    Sql::Text(t.to_owned())
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChartDataset {
    pub label: String,
    pub data: Vec<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChartData {
    pub labels: Vec<String>,
    pub datasets: Vec<ChartDataset>,
}

fn range(today: Date, days: i64) -> (Date, Date) {
    (today.add_days(-days), today)
}

fn scope_own(r: &Reader, user: &User, all: bool) -> Result<String> {
    let mut sql = if all {
        "1=1".to_owned()
    } else {
        format!("t.user_id = {}", user.id)
    };
    if store::restricted(user) {
        sql.push_str(" AND ");
        sql.push_str(&user.scope(r)?.projects("t.project_id"));
    }
    Ok(sql)
}

/// The project condition for a restricted person, when there is one.
fn restricted_sql(r: &Reader, user: &User, column: &'static str) -> Result<Option<String>> {
    if store::restricted(user) {
        Ok(Some(user.scope(r)?.projects(column)))
    } else {
        Ok(None)
    }
}

/// `AND <project condition>` or nothing.
fn and_cond(r: &Reader, user: &User, column: &'static str) -> Result<String> {
    Ok(restricted_sql(r, user, column)?
        .map(|cond| format!(" AND {cond}"))
        .unwrap_or_default())
}

/// Hours per day for the last `days` days (old `/api/analytics/hours-by-day`).
pub fn hours_by_day(r: &Reader, user: &User, days: i64) -> Result<ChartData> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let own = scope_own(r, user, user.is_admin)?;
    let mut q = r.prepare(&format!(
        "SELECT t.work_date, coalesce(sum(t.duration_seconds), 0) FROM time_entries t
         WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2 GROUP BY t.work_date"
    ))?;
    let mut map: HashMap<Date, i64> = HashMap::new();
    for row in q.query_map(params![start, end], |x| {
        Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (d, s) = row?;
        map.insert(d, s);
    }
    let mut labels = Vec::new();
    let mut data = Vec::new();
    let mut date = start;
    while date <= end {
        labels.push(date.to_string());
        data.push(rules::hours(*map.get(&date).unwrap_or(&0))?);
        date = date.add_days(1);
    }
    Ok(ChartData {
        labels,
        datasets: vec![ChartDataset {
            label: "Hours Worked".into(),
            data,
        }],
    })
}

/// Hours by hour of day (24 bars), in the time zone of the person (old `/api/analytics/hours-by-hour`).
pub fn hours_by_hour(r: &Reader, user: &User, days: i64) -> Result<ChartData> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let own = scope_own(r, user, user.is_admin)?;
    let zone = r.zone_of(user)?;
    let mut q = r.prepare(&format!(
        "SELECT t.start_time, coalesce(t.duration_seconds, 0) FROM time_entries t
         WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
    ))?;
    let mut seconds = [0i64; 24];
    for row in q.query_map(params![start, end], |x| {
        Ok((x.get::<_, Instant>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (at, sec) = row?;
        let hour = at.local(zone).hour() as usize % 24;
        seconds[hour] += sec;
    }
    let data = (0..24)
        .map(|h| rules::hours(seconds[h]))
        .collect::<Result<Vec<_>>>()?;
    Ok(ChartData {
        labels: (0..24).map(|h| format!("{h:02}:00")).collect(),
        datasets: vec![ChartDataset {
            label: "Hours Worked".into(),
            data,
        }],
    })
}

/// Top 10 active projects by hours (old `/api/analytics/hours-by-project`).
pub fn hours_by_project(r: &Reader, user: &User, days: i64) -> Result<ChartData> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let own = scope_own(r, user, user.is_admin)?;
    let mut q = r.prepare(&format!(
        "SELECT p.name, coalesce(sum(t.duration_seconds), 0) FROM projects p JOIN time_entries t ON t.project_id = p.id
         WHERE t.end_time IS NOT NULL AND {own} AND p.status = 'active' AND t.work_date BETWEEN ?1 AND ?2
         GROUP BY p.name ORDER BY sum(t.duration_seconds) DESC LIMIT 10"
    ))?;
    let rows = q
        .query_map(params![start, end], |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(ChartData {
        labels: rows.iter().map(|(n, _)| n.clone()).collect(),
        datasets: vec![ChartDataset {
            label: "Hours".into(),
            data: rows
                .iter()
                .map(|(_, s)| rules::hours(*s))
                .collect::<Result<Vec<_>>>()?,
        }],
    })
}

/// Hours per active person (admin only, old `/api/analytics/hours-by-user`).
pub fn hours_by_user(r: &Reader, days: i64) -> Result<ChartData> {
    let today = r.today()?;
    let (start, end) = range(today, days);
    let mut q = r.prepare(
        "SELECT u.username, coalesce(sum(t.duration_seconds), 0) FROM users u JOIN time_entries t ON t.user_id = u.id
         WHERE t.end_time IS NOT NULL AND u.is_active = 1 AND t.work_date BETWEEN ?1 AND ?2
         GROUP BY u.username ORDER BY sum(t.duration_seconds) DESC",
    )?;
    let rows = q
        .query_map(params![start, end], |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(ChartData {
        labels: rows.iter().map(|(n, _)| n.clone()).collect(),
        datasets: vec![ChartDataset {
            label: "Hours".into(),
            data: rows
                .iter()
                .map(|(_, s)| rules::hours(*s))
                .collect::<Result<Vec<_>>>()?,
        }],
    })
}

/// Billable vs non-billable hours (old `/api/analytics/billable-vs-nonbillable`).
pub fn billable_vs_nonbillable(r: &Reader, user: &User, days: i64) -> Result<ChartData> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let own = scope_own(r, user, user.is_admin)?;
    let mut q = r.prepare(&format!(
        "SELECT t.billable, coalesce(sum(t.duration_seconds), 0) FROM time_entries t
         WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2 GROUP BY t.billable"
    ))?;
    let (mut billable, mut other) = (0i64, 0i64);
    for row in q.query_map(params![start, end], |x| {
        Ok((x.get::<_, bool>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (b, sec) = row?;
        if b {
            billable = sec;
        } else {
            other = sec;
        }
    }
    Ok(ChartData {
        labels: vec!["Billable".into(), "Non-Billable".into()],
        datasets: vec![ChartDataset {
            label: "Hours".into(),
            data: vec![rules::hours(billable)?, rules::hours(other)?],
        }],
    })
}

/// Hours per week (Monday start) for the last `weeks` weeks (old `/api/analytics/weekly-trends`).
pub fn weekly_trends(r: &Reader, user: &User, weeks: i64) -> Result<ChartData> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, weeks.saturating_mul(7));
    let own = scope_own(r, user, user.is_admin)?;
    let mut q = r.prepare(&format!(
        "SELECT t.work_date, coalesce(t.duration_seconds, 0) FROM time_entries t
         WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
    ))?;
    let mut by_week: BTreeMap<Date, i64> = BTreeMap::new();
    for row in q.query_map(params![start, end], |x| {
        Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (date, sec) = row?;
        let monday = date.add_days(-i64::from(date.weekday_from_monday()));
        *by_week.entry(monday).or_insert(0) += sec;
    }
    let mut labels = Vec::new();
    let mut data = Vec::new();
    for (week, sec) in by_week {
        labels.push(week.format("%b %d"));
        data.push(rules::hours(sec)?);
    }
    Ok(ChartData {
        labels,
        datasets: vec![ChartDataset {
            label: "Weekly Hours".into(),
            data,
        }],
    })
}

// ---------------------------------------------------------------------------------------------
// Project efficiency, today by task, summary, tasks, revenue, insights, profitability
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct EfficiencyDataset {
    pub label: String,
    /// `None` when the person may not see prices.
    pub data: Vec<Option<Dec4>>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EfficiencyData {
    pub labels: Vec<String>,
    pub datasets: Vec<EfficiencyDataset>,
}

/// Fee totals of fixed fee projects in the period (only a person who sees all time may see them).
fn fee_totals(r: &Reader, user: &User, start: Date, end: Date) -> Result<BTreeMap<i64, Dec4>> {
    if !user.is_admin {
        return Ok(BTreeMap::new());
    }
    twb_prices::fees::totals_by_project(r, start, end)
}

/// Project efficiency: hours and revenue of the 8 busiest active projects.
pub fn project_efficiency(r: &Reader, user: &User, days: i64) -> Result<EfficiencyData> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let own = scope_own(r, user, user.is_admin)?;
    let mut q = r.prepare(&format!(
        "SELECT t.project_id, p.name, coalesce(sum(t.duration_seconds), 0)
         FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2
           AND ((p.status = 'active' AND p.billable = 1) OR t.project_id IS NULL)
         GROUP BY t.project_id, p.name ORDER BY sum(t.duration_seconds) DESC LIMIT 8"
    ))?;
    let mut rows = q
        .query_map(params![start, end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, Option<String>>(1)?,
                x.get::<_, i64>(2)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let fees = fee_totals(r, user, start, end)?;
    let known: std::collections::HashSet<Option<i64>> = rows.iter().map(|r| r.0).collect();
    let mut fee_only: Vec<(i64, Dec4)> = fees
        .iter()
        .filter(|(pid, _)| !known.contains(&Some(**pid)))
        .map(|(pid, amount)| (*pid, *amount))
        .collect();
    fee_only.sort_by_key(|(_, amount)| std::cmp::Reverse(amount.raw()));
    for (pid, _) in fee_only {
        let has_hours: i64 = r.query_row(
            "SELECT count(*) FROM time_entries t WHERE t.project_id = ?1 AND t.end_time IS NOT NULL
             AND t.work_date BETWEEN ?2 AND ?3",
            params![pid, start, end],
            |x| x.get(0),
        )?;
        if has_hours == 0 {
            let name: Option<String> = r
                .query_row("SELECT name FROM projects WHERE id = ?1", [pid], |x| {
                    x.get(0)
                })
                .optional()?;
            rows.push((
                Some(pid),
                name.or_else(|| Some(format!("Project {pid}"))),
                0,
            ));
        }
    }
    let filter = "t.end_time IS NOT NULL AND t.billable = 1 AND t.work_date BETWEEN ? AND ?
         AND ((t.project_id IS NULL) OR EXISTS (SELECT 1 FROM projects bp WHERE bp.id = t.project_id AND bp.status = 'active' AND bp.billable = 1))"
        .to_owned();
    let mut values = vec![text(&start.to_string()), text(&end.to_string())];
    if !user.is_admin {
        values.push(Sql::Integer(user.id));
    }
    let mut filter = if user.is_admin {
        filter
    } else {
        format!("{filter} AND t.user_id = ?")
    };
    if let Some(cond) = restricted_sql(r, user, "t.project_id")? {
        filter.push_str(" AND ");
        filter.push_str(&cond);
    }
    let money_rows = twb_prices::money::billable_money(r, &filter, &values, false)?;
    let mut by_project: HashMap<Option<i64>, Dec4> = HashMap::new();
    for e in money_rows {
        let acc = by_project.entry(e.project_id).or_insert(Dec4::ZERO);
        *acc = acc.add(e.amount)?;
    }
    for (pid, amount) in &fees {
        let acc = by_project.entry(Some(*pid)).or_insert(Dec4::ZERO);
        *acc = acc.add(*amount)?;
    }
    let labels = rows
        .iter()
        .map(|(_, name, _)| name.clone().unwrap_or_else(|| "No project".into()))
        .collect();
    let hours = rows
        .iter()
        .map(|(_, _, sec)| rules::hours(*sec).map(Some))
        .collect::<Result<Vec<_>>>()?;
    let revenue = if user.see_prices() {
        rows.iter()
            .map(|(pid, _, _)| {
                Ok(Some(
                    by_project
                        .get(pid)
                        .copied()
                        .unwrap_or(Dec4::ZERO)
                        .round_to(2)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        rows.iter().map(|_| None).collect()
    };
    Ok(EfficiencyData {
        labels,
        datasets: vec![
            EfficiencyDataset {
                label: "Hours".into(),
                data: hours,
            },
            EfficiencyDataset {
                label: "Revenue".into(),
                data: revenue,
            },
        ],
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TodayTaskRow {
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub project_id: Option<i64>,
    pub project_name: String,
    pub total_seconds: i64,
    pub total_hours: Dec4,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TodayByTask {
    pub date: Date,
    pub rows: Vec<TodayTaskRow>,
}

pub fn today_by_task(
    r: &Reader,
    user: &User,
    date: Date,
    user_id: Option<i64>,
) -> Result<TodayByTask> {
    let mut sql = String::from(
        "SELECT t.task_id, k.name, t.project_id, p.name, coalesce(sum(t.duration_seconds), 0)
         FROM time_entries t LEFT JOIN tasks k ON k.id = t.task_id LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.end_time IS NOT NULL AND t.work_date = ?",
    );
    let mut values = vec![text(&date.to_string())];
    if !user.is_admin {
        sql.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(user.id));
    } else if let Some(id) = user_id {
        sql.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(cond) = restricted_sql(r, user, "t.project_id")? {
        sql.push_str(" AND ");
        sql.push_str(&cond);
    }
    sql.push_str(
        " GROUP BY t.task_id, k.name, t.project_id, p.name ORDER BY sum(t.duration_seconds) DESC",
    );
    let mut q = r.prepare(&sql)?;
    let mut rows = Vec::new();
    for row in q.query_map(params_from_iter(&values), |x| {
        Ok((
            x.get::<_, Option<i64>>(0)?,
            x.get::<_, Option<String>>(1)?,
            x.get::<_, Option<i64>>(2)?,
            x.get::<_, Option<String>>(3)?,
            x.get::<_, i64>(4)?,
        ))
    })? {
        let (task_id, task_name, project_id, project_name, seconds) = row?;
        let project_name = project_name.unwrap_or_else(|| "No project".into());
        let label = match &task_name {
            Some(name) => format!("{project_name} • {name}"),
            None => format!("{project_name} • No task"),
        };
        rows.push(TodayTaskRow {
            task_id,
            task_name,
            project_id,
            project_name,
            total_seconds: seconds,
            total_hours: rules::hours(seconds)?,
            label,
        });
    }
    Ok(TodayByTask { date, rows })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SummaryWithComparison {
    pub total_hours: Dec4,
    pub total_hours_change: Dec4,
    pub billable_hours: Dec4,
    pub billable_hours_change: Dec4,
    pub total_entries: i64,
    pub entries_change: Dec4,
    pub active_projects: i64,
    pub avg_daily_hours: Dec4,
    pub billable_percentage: Dec4,
    pub total_payments: Dec4,
    pub payment_count: i64,
}

pub fn summary_with_comparison(
    r: &Reader,
    user: &User,
    days: i64,
) -> Result<SummaryWithComparison> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let prev_end = start.add_days(-1);
    let prev_start = prev_end.add_days(-days);
    let own = scope_own(r, user, user.is_admin)?;
    let metrics = |from: Date, to: Date| -> Result<(i64, i64, i64)> {
        Ok(r.query_row(
            &format!(
                "SELECT coalesce(sum(t.duration_seconds), 0), count(t.id),
                        coalesce(sum(CASE WHEN t.billable = 1 THEN t.duration_seconds ELSE 0 END), 0)
                 FROM time_entries t WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
            ),
            params![from, to],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )?)
    };
    let (cur_sec, cur_entries, cur_billable) = metrics(start, end)?;
    let (prev_sec, prev_entries, prev_billable) = metrics(prev_start, prev_end)?;
    let cur_hours = rules::hours_1(cur_sec)?;
    let prev_hours = rules::hours_1(prev_sec)?;
    let cur_billable = rules::hours_1(cur_billable)?;
    let prev_billable = rules::hours_1(prev_billable)?;
    let change =
        |after: Dec4, before: Dec4| -> Result<Dec4> { rules::change_percent(after, before) };
    let project_scope = user.scope(r)?.projects("id");
    let active_projects: i64 = r.query_row(
        &format!(
            "SELECT count(*) FROM projects WHERE status = 'active' AND {project_scope}"
        ),
        [],
        |x| x.get(0),
    )?;
    let avg_daily = if days > 0 {
        cur_hours.div_to(Dec4::from_int(days)?, 1)?
    } else {
        Dec4::ZERO
    };
    let billable_percentage = rules::percent(cur_billable, cur_hours, 1)?;
    let (mut payment_sql, mut payment_values) = if user.is_admin {
        ("1=1".to_owned(), Vec::new())
    } else {
        (
            "(i.created_by = ? OR EXISTS (SELECT 1 FROM time_entries te WHERE te.project_id = i.project_id AND te.user_id = ?))".to_owned(),
            vec![Sql::Integer(user.id), Sql::Integer(user.id)],
        )
    };
    if let Some(cond) = restricted_sql(r, user, "i.project_id")? {
        payment_sql.push_str(" AND ");
        payment_sql.push_str(&cond);
    }
    payment_values.insert(0, text(&end.to_string()));
    payment_values.insert(0, text(&start.to_string()));
    let (payments, payment_count): (Dec4, i64) = r.query_row(
        &format!(
            "SELECT coalesce(sum(p.amount), 0), count(p.id) FROM payments p JOIN invoices i ON i.id = p.invoice_id
             WHERE p.payment_date BETWEEN ? AND ? AND p.status = 'completed' AND {payment_sql}"
        ),
        params_from_iter(&payment_values),
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let cur_entries_d = Dec4::from_int(cur_entries)?;
    let prev_entries_d = Dec4::from_int(prev_entries)?;
    Ok(SummaryWithComparison {
        total_hours: cur_hours,
        total_hours_change: change(cur_hours, prev_hours)?,
        billable_hours: cur_billable,
        billable_hours_change: change(cur_billable, prev_billable)?,
        total_entries: cur_entries,
        entries_change: change(cur_entries_d, prev_entries_d)?,
        active_projects,
        avg_daily_hours: avg_daily,
        billable_percentage,
        total_payments: payments.round_to(2)?,
        payment_count,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct StatusBreakdown {
    pub todo: i64,
    pub in_progress: i64,
    pub review: i64,
    pub done: i64,
    pub cancelled: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskCompletion {
    pub completed_count: i64,
    pub status_breakdown: StatusBreakdown,
    pub project_labels: Vec<String>,
    pub project_completion_rates: Vec<Dec4>,
}

fn task_assigned(user_id: i64) -> String {
    format!("k.id IN (SELECT task_id FROM task_assignees WHERE user_id = {user_id})")
}

pub fn task_completion(r: &Reader, user: &User, days: i64) -> Result<TaskCompletion> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let assigned = if user.is_admin {
        "1=1".to_owned()
    } else {
        task_assigned(user.id)
    };
    let completed_count: i64 = r.query_row(
        &format!(
            "SELECT count(*) FROM tasks k WHERE k.status = 'done'
             AND substr(k.completed_at, 1, 10) BETWEEN ?1 AND ?2 AND {assigned}"
        ),
        params![start, end],
        |x| x.get(0),
    )?;
    let mut breakdown = StatusBreakdown {
        todo: 0,
        in_progress: 0,
        review: 0,
        done: 0,
        cancelled: 0,
    };
    let mut q = r.prepare(&format!(
        "SELECT k.status, count(*) FROM tasks k WHERE substr(k.created_at, 1, 10) >= ?1 AND {assigned} GROUP BY k.status"
    ))?;
    for row in q.query_map([start], |x| {
        Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (status, count) = row?;
        match status.as_str() {
            "todo" => breakdown.todo = count,
            "in_progress" => breakdown.in_progress = count,
            "review" => breakdown.review = count,
            "done" => breakdown.done = count,
            "cancelled" => breakdown.cancelled = count,
            _ => {}
        }
    }
    let mut q = r.prepare(&format!(
        "SELECT p.name, count(k.id), coalesce(sum(CASE WHEN k.status = 'done' THEN 1 ELSE 0 END), 0)
         FROM projects p JOIN tasks k ON k.project_id = p.id
         WHERE p.status = 'active' AND substr(k.created_at, 1, 10) >= ?1 AND {assigned}
         GROUP BY p.name ORDER BY count(k.id) DESC LIMIT 10"
    ))?;
    let mut project_labels = Vec::new();
    let mut project_completion_rates = Vec::new();
    for row in q.query_map([start], |x| {
        Ok((
            x.get::<_, String>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, i64>(2)?,
        ))
    })? {
        let (name, total, done) = row?;
        project_labels.push(name);
        project_completion_rates.push(rules::percent(
            Dec4::from_int(done)?,
            Dec4::from_int(total)?,
            1,
        )?);
    }
    Ok(TaskCompletion {
        completed_count,
        status_breakdown: breakdown,
        project_labels,
        project_completion_rates,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RevenueMetrics {
    pub total_revenue: Dec4,
    pub billable_hours: Dec4,
    pub avg_hourly_rate: Dec4,
    pub currency: String,
    pub project_labels: Vec<String>,
    pub project_revenue: Vec<Dec4>,
}

pub fn revenue_metrics(r: &Reader, user: &User, days: i64) -> Result<RevenueMetrics> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let fees = fee_totals(r, user, start, end)?;
    let mut filter = "t.end_time IS NOT NULL AND t.billable = 1 AND t.work_date BETWEEN ? AND ?
         AND (t.project_id IS NULL OR EXISTS (SELECT 1 FROM projects bp WHERE bp.id = t.project_id AND bp.billable = 1))"
        .to_owned();
    let mut values = vec![text(&start.to_string()), text(&end.to_string())];
    if !user.is_admin {
        filter.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(user.id));
    }
    if let Some(cond) = restricted_sql(r, user, "t.project_id")? {
        filter.push_str(" AND ");
        filter.push_str(&cond);
    }
    let money_rows = twb_prices::money::billable_money(r, &filter, &values, false)?;
    let mut total_revenue = Dec4::ZERO;
    let mut by_project: HashMap<Option<i64>, Dec4> = HashMap::new();
    for e in &money_rows {
        total_revenue = total_revenue.add(e.amount)?;
        let acc = by_project.entry(e.project_id).or_insert(Dec4::ZERO);
        *acc = acc.add(e.amount)?;
    }
    for (pid, fee) in &fees {
        total_revenue = total_revenue.add(*fee)?;
        let acc = by_project.entry(Some(*pid)).or_insert(Dec4::ZERO);
        *acc = acc.add(*fee)?;
    }
    let own = scope_own(r, user, user.is_admin)?;
    let billable_seconds: i64 = r.query_row(
        &format!(
            "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t
             WHERE t.end_time IS NOT NULL AND t.billable = 1 AND {own} AND t.work_date BETWEEN ?1 AND ?2"
        ),
        params![start, end],
        |x| x.get(0),
    )?;
    let billable_hours = rules::hours_1(billable_seconds)?;
    let avg_hourly_rate = if billable_hours > Dec4::ZERO {
        total_revenue.div_to(billable_hours, 2)?
    } else {
        Dec4::ZERO
    };
    let mut q = r.prepare(&format!(
        "SELECT t.project_id, p.name, coalesce(sum(t.duration_seconds), 0)
         FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.end_time IS NOT NULL AND {own} AND t.billable = 1 AND t.work_date BETWEEN ?1 AND ?2
           AND (t.project_id IS NULL OR p.billable = 1)
         GROUP BY t.project_id, p.name ORDER BY sum(t.duration_seconds) DESC LIMIT 8"
    ))?;
    let mut rows = q
        .query_map(params![start, end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, Option<String>>(1)?,
                x.get::<_, i64>(2)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let known: std::collections::HashSet<Option<i64>> = rows.iter().map(|r| r.0).collect();
    let mut fee_only: Vec<(i64, Dec4)> = fees
        .iter()
        .filter(|(pid, _)| !known.contains(&Some(**pid)))
        .map(|(pid, amount)| (*pid, *amount))
        .collect();
    fee_only.sort_by_key(|(_, amount)| std::cmp::Reverse(amount.raw()));
    for (pid, _) in fee_only {
        let has_hours: i64 = r.query_row(
            "SELECT count(*) FROM time_entries t WHERE t.project_id = ?1 AND t.end_time IS NOT NULL AND t.billable = 1
             AND t.work_date BETWEEN ?2 AND ?3",
            params![pid, start, end],
            |x| x.get(0),
        )?;
        if has_hours == 0 {
            let name: Option<String> = r
                .query_row("SELECT name FROM projects WHERE id = ?1", [pid], |x| {
                    x.get(0)
                })
                .optional()?;
            rows.push((
                Some(pid),
                name.or_else(|| Some(format!("Project {pid}"))),
                0,
            ));
        }
    }
    Ok(RevenueMetrics {
        total_revenue: total_revenue.round_to(2)?,
        billable_hours,
        avg_hourly_rate,
        currency: twb_prices::office_currency(r)?,
        project_labels: rows
            .iter()
            .map(|(_, name, _)| name.clone().unwrap_or_else(|| "No project".into()))
            .collect(),
        project_revenue: rows
            .iter()
            .map(|(pid, _, _)| {
                by_project
                    .get(pid)
                    .copied()
                    .unwrap_or(Dec4::ZERO)
                    .round_to(2)
            })
            .collect::<Result<Vec<_>>>()?,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Insight {
    #[serde(rename = "type")]
    pub kind: String,
    pub icon: String,
    pub title: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct InsightsReply {
    pub insights: Vec<Insight>,
}

pub fn insights(r: &Reader, user: &User, days: i64) -> Result<InsightsReply> {
    let today = r.today_for(user)?;
    let (start, end) = range(today, days);
    let own = scope_own(r, user, user.is_admin)?;
    let (total_seconds, billable_seconds): (i64, i64) = r.query_row(
        &format!(
            "SELECT coalesce(sum(t.duration_seconds), 0),
                    coalesce(sum(CASE WHEN t.billable = 1 THEN t.duration_seconds ELSE 0 END), 0)
             FROM time_entries t WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
        ),
        params![start, end],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let total_hours = Dec4::hours_from_seconds(total_seconds)?;
    let billable_hours = Dec4::hours_from_seconds(billable_seconds)?;
    let mut list = Vec::new();
    if total_seconds > 0 {
        let ratio = rules::percent(billable_hours, total_hours, 1)?;
        if ratio < Dec4::from_int(60)? {
            list.push(Insight {
                kind: "warning".into(),
                icon: "fas fa-exclamation-triangle".into(),
                title: "Low Billable Ratio".into(),
                message: format!(
                    "Only {}% of your time is billable. Consider focusing on billable projects.",
                    ratio.format(1)?
                ),
            });
        } else if ratio > Dec4::from_int(85)? {
            list.push(Insight {
                kind: "success".into(),
                icon: "fas fa-trophy".into(),
                title: "Excellent Billable Ratio".into(),
                message: format!("You have {}% billable time. Great work!", ratio.format(1)?),
            });
        }
        let avg_daily = if days > 0 {
            total_hours.div_to(Dec4::from_int(days)?, 1)?
        } else {
            Dec4::ZERO
        };
        if avg_daily < Dec4::from_int(4)? {
            list.push(Insight {
                kind: "info".into(),
                icon: "fas fa-chart-line".into(),
                title: "Low Activity".into(),
                message: format!(
                    "Average of {}h per day. Consider tracking more consistently.",
                    avg_daily.format(1)?
                ),
            });
        } else if avg_daily > Dec4::from_int(10)? {
            list.push(Insight {
                kind: "warning".into(),
                icon: "fas fa-battery-empty".into(),
                title: "High Workload".into(),
                message: format!(
                    "Averaging {}h per day. Remember to take breaks!",
                    avg_daily.format(1)?
                ),
            });
        }
    }
    let num_projects: i64 = r.query_row(
        &format!(
            "SELECT count(DISTINCT t.project_id) FROM time_entries t
             WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
        ),
        params![start, end],
        |x| x.get(0),
    )?;
    if num_projects > 8 {
        list.push(Insight {
            kind: "info".into(),
            icon: "fas fa-tasks".into(),
            title: "Multiple Projects".into(),
            message: format!("Working on {num_projects} projects. Consider consolidating focus."),
        });
    }
    let weekend_seconds: i64 = r.query_row(
        &format!(
            "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t
             WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2
               AND CAST(strftime('%w', t.work_date) AS INTEGER) IN (0, 6)"
        ),
        params![start, end],
        |x| x.get(0),
    )?;
    if weekend_seconds > 5 * 3600 && total_seconds > 0 {
        let weekend_hours = Dec4::hours_from_seconds(weekend_seconds)?;
        let pct = rules::percent(weekend_hours, total_hours, 0)?;
        list.push(Insight {
            kind: "warning".into(),
            icon: "fas fa-calendar-times".into(),
            title: "Weekend Work".into(),
            message: format!(
                "{}% of work done on weekends ({}h). Consider work-life balance.",
                pct.format(0)?,
                weekend_hours.format(1)?
            ),
        });
    }
    Ok(InsightsReply { insights: list })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProfitabilityReply {
    pub start_date: Date,
    pub end_date: Date,
    pub projects: Vec<crate::store::ProfitRow>,
}

/// Project profitability for the last `days` days (admin only, old `/api/analytics/profitability`).
pub fn profitability(r: &Reader, days: i64) -> Result<ProfitabilityReply> {
    let today = r.today()?;
    let (start, end) = range(today, days);
    let report = store::profitability(r, &ProfitFilters { start, end })?;
    Ok(ProfitabilityReply {
        start_date: start,
        end_date: end,
        projects: report.rows,
    })
}

// ---------------------------------------------------------------------------------------------
// Personal productivity stats (old /api/productivity/stats)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ActiveTimer {
    pub id: i64,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
    pub start_time: Instant,
    pub duration_seconds: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TopProjectWeek {
    pub name: String,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProductivitySummary {
    pub today_hours: Dec4,
    pub week_hours: Dec4,
    pub workday_today_hours: Dec4,
    pub workday_week_hours: Dec4,
    pub week_goal_hours: Dec4,
    pub week_goal_percent: i64,
    pub active_timer: Option<ActiveTimer>,
    pub billable_percent_week: i64,
    pub top_project_week: Option<TopProjectWeek>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DailyBreakdown {
    pub date: Date,
    pub hours: Dec4,
    pub billable_hours: Dec4,
    pub entry_count: i64,
    pub goal_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DayProjectMap {
    pub dates: Vec<Date>,
    pub projects: Vec<ProjectColor>,
    pub hours_by_day_project: BTreeMap<String, BTreeMap<String, Dec4>>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectColor {
    pub id: Option<i64>,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Streak {
    pub current_streak: i64,
    pub longest_streak: i64,
    pub tracked_days_this_month: i64,
    pub total_days_this_month: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct FocusStats {
    pub avg_session_length_minutes: Dec4,
    pub longest_session_hours: Dec4,
    pub entries_per_day: Dec4,
    pub most_productive_hour: Option<i64>,
    pub most_productive_day: Option<String>,
    pub hour_distribution: Vec<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectBreakdown {
    pub project_id: i64,
    pub name: String,
    pub hours: Dec4,
    pub billable_hours: Dec4,
    pub entry_count: i64,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct HeatCell {
    pub date: Date,
    pub hours: Dec4,
    pub level: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProductivityStats {
    pub ok: bool,
    pub period: i64,
    pub summary: ProductivitySummary,
    pub daily_breakdown: Vec<DailyBreakdown>,
    pub daily_project_breakdown: DayProjectMap,
    pub streak: Streak,
    pub focus: FocusStats,
    pub projects: Vec<ProjectBreakdown>,
    pub heatmap: Vec<HeatCell>,
    pub insights: Vec<String>,
}

fn standard_hours(r: &Reader, user_id: i64) -> Result<Dec4> {
    Ok(r.query_row(
        "SELECT standard_hours_per_day FROM users WHERE id = ?1",
        [user_id],
        |x| x.get(0),
    )?)
}

fn hours_in_workday_sessions(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<Dec4> {
    let seconds: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM workday_sessions
         WHERE user_id = ?1 AND substr(coalesce(start_time, ''), 1, 10) BETWEEN ?2 AND ?3",
        params![user_id, start, end],
        |x| x.get(0),
    )?;
    Dec4::hours_from_seconds(seconds).and_then(|h| h.round_to(2))
}

pub fn productivity_stats(r: &Reader, user: &User, period: i64) -> Result<ProductivityStats> {
    let period = period.clamp(1, 90);
    let today = r.today_for(user)?;
    let week_start = today.week_start(user.week_start_day);
    let zone = r.zone_of(user)?;
    let goal = match r.query_row(
        "SELECT target_hours FROM weekly_time_goals WHERE user_id = ?1 AND status <> 'cancelled'
         AND week_start_date <= ?2 AND week_end_date >= ?2 ORDER BY id DESC LIMIT 1",
        params![user.id, today],
        |x| x.get::<_, Dec4>(0),
    ) {
        Ok(target) => target,
        Err(twb_core::rusqlite::Error::QueryReturnedNoRows) => Dec4::ZERO,
        Err(e) => return Err(e.into()),
    };
    let standard = standard_hours(r, user.id)?;
    let week_goal = if goal > Dec4::ZERO {
        goal
    } else if standard > Dec4::ZERO {
        standard.mul_round(Dec4::from_int(5)?, 2)?
    } else {
        Dec4::from_int(40)?
    };

    let project_cond = and_cond(r, user, "project_id")?;
    let t_project_cond = and_cond(r, user, "t.project_id")?;
    let range_sum = |from: Date, to: Date| -> Result<(i64, i64)> {
        Ok(r.query_row(
            &format!(
                "SELECT coalesce(sum(duration_seconds), 0),
                        coalesce(sum(CASE WHEN billable = 1 THEN duration_seconds ELSE 0 END), 0)
                 FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3{project_cond}"
            ),
            params![user.id, from, to],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )?)
    };
    let (today_seconds, _) = range_sum(today, today)?;
    let (week_seconds, week_billable) = range_sum(week_start, today)?;
    let today_hours = rules::hours(today_seconds)?;
    let week_hours = rules::hours(week_seconds)?;
    let week_goal_percent = if week_goal > Dec4::ZERO {
        let pct = week_hours.percent_of(week_goal, 0)?;
        (pct.raw() / 10_000).clamp(0, 100)
    } else {
        0
    };
    let billable_percent_week = if week_seconds > 0 {
        let pct = rules::percent(
            Dec4::from_int(week_billable)?,
            Dec4::from_int(week_seconds)?,
            0,
        )?;
        pct.raw() / 10_000
    } else {
        0
    };
    let active_timer: Option<ActiveTimer> = r
        .query_row(
            &format!(
                "SELECT t.id, p.name, k.name, t.start_time, coalesce(t.duration_seconds, 0)
                 FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id LEFT JOIN tasks k ON k.id = t.task_id
                 WHERE t.user_id = ?1 AND t.end_time IS NULL{t_project_cond} ORDER BY t.start_time DESC LIMIT 1"
            ),
            [user.id],
            |x| {
                Ok(ActiveTimer {
                    id: x.get(0)?,
                    project_name: x.get(1)?,
                    task_name: x.get(2)?,
                    start_time: x.get(3)?,
                    duration_seconds: x.get(4)?,
                })
            },
        )
        .optional()?;
    let top_row = r
        .query_row(
            &format!(
                "SELECT p.name, coalesce(sum(t.duration_seconds), 0) FROM time_entries t JOIN projects p ON p.id = t.project_id
                 WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.work_date BETWEEN ?2 AND ?3{t_project_cond}
                 GROUP BY p.id, p.name ORDER BY sum(t.duration_seconds) DESC LIMIT 1"
            ),
            params![user.id, week_start, today],
            |x| {
                let sec: i64 = x.get(1)?;
                Ok((x.get::<_, String>(0)?, sec))
            },
        )
        .optional()?;
    let top_project_week = match top_row {
        Some((name, sec)) if sec > 0 => Some(TopProjectWeek {
            name,
            hours: rules::hours(sec)?,
        }),
        _ => None,
    };
    let workday_today = hours_in_workday_sessions(r, user.id, today, today)?;
    let workday_week = hours_in_workday_sessions(r, user.id, week_start, today)?;

    let daily_breakdown = daily_breakdown(r, user, today, standard)?;
    let daily_project_breakdown = daily_project_breakdown(r, user, today, zone)?;
    let streak = streak(r, user, today, zone)?;
    let focus = focus_stats(r, user, today, zone, period)?;
    let projects = project_breakdown(r, user, today, period)?;
    let heatmap = heatmap(r, user, today, zone)?;
    let summary = ProductivitySummary {
        today_hours,
        week_hours,
        workday_today_hours: workday_today,
        workday_week_hours: workday_week,
        week_goal_hours: week_goal.round_to(2)?,
        week_goal_percent,
        active_timer,
        billable_percent_week,
        top_project_week,
    };
    let insights = build_insights(&summary, &daily_breakdown, &streak, &focus, &projects)?;
    Ok(ProductivityStats {
        ok: true,
        period,
        summary,
        daily_breakdown,
        daily_project_breakdown,
        streak,
        focus,
        projects,
        heatmap,
        insights,
    })
}

fn daily_breakdown(
    r: &Reader,
    user: &User,
    today: Date,
    standard: Dec4,
) -> Result<Vec<DailyBreakdown>> {
    let start = today.add_days(-13);
    let project_cond = and_cond(r, user, "project_id")?;
    let mut q = r.prepare(&format!(
        "SELECT work_date, coalesce(sum(duration_seconds), 0),
                coalesce(sum(CASE WHEN billable = 1 THEN duration_seconds ELSE 0 END), 0), count(*)
         FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3{project_cond}
         GROUP BY work_date"
    ))?;
    let mut map: HashMap<Date, (i64, i64, i64)> = HashMap::new();
    for row in q.query_map(params![user.id, start, today], |x| {
        Ok((
            x.get::<_, Date>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, i64>(3)?,
        ))
    })? {
        let (d, t, b, c) = row?;
        map.insert(d, (t, b, c));
    }
    let mut out = Vec::new();
    for i in 0..14 {
        let date = start.add_days(i);
        let (t, b, c) = map.get(&date).copied().unwrap_or((0, 0, 0));
        out.push(DailyBreakdown {
            date,
            hours: rules::hours(t)?,
            billable_hours: rules::hours(b)?,
            entry_count: c,
            goal_hours: standard.round_to(2)?,
        });
    }
    Ok(out)
}

fn daily_project_breakdown(
    r: &Reader,
    user: &User,
    today: Date,
    zone: twb_core::Tz,
) -> Result<DayProjectMap> {
    let start = today.add_days(-13);
    let t_project_cond = and_cond(r, user, "t.project_id")?;
    let mut q = r.prepare(&format!(
        "SELECT t.start_time, t.duration_seconds, t.project_id, p.name
         FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.work_date BETWEEN ?2 AND ?3{t_project_cond}"
    ))?;
    let mut by_day: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    let mut meta: BTreeMap<String, ProjectColor> = BTreeMap::new();
    for row in q.query_map(params![user.id, start, today], |x| {
        Ok((
            x.get::<_, Instant>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, Option<i64>>(2)?,
            x.get::<_, Option<String>>(3)?,
        ))
    })? {
        let (at, sec, pid, name) = row?;
        let day = at.date_in(zone).to_string();
        let key = pid.unwrap_or(0).to_string();
        let entry = by_day
            .entry(day)
            .or_default()
            .entry(key.clone())
            .or_insert(0);
        *entry += sec;
        meta.entry(key).or_insert_with(|| ProjectColor {
            id: pid,
            name: name.unwrap_or_else(|| "No project".into()),
            color: PALETTE[(pid.unwrap_or(0).unsigned_abs() as usize) % PALETTE.len()].to_owned(),
        });
    }
    let mut dates = Vec::new();
    let mut hours_by_day_project = BTreeMap::new();
    for i in 0..14 {
        let date = start.add_days(i);
        let key = date.to_string();
        let day = by_day.get(&key).cloned().unwrap_or_default();
        let mut out = BTreeMap::new();
        for (pid, sec) in day {
            if sec > 0 {
                out.insert(pid, rules::hours(sec)?);
            }
        }
        hours_by_day_project.insert(key, out);
        dates.push(date);
    }
    let mut totals: BTreeMap<String, i64> = BTreeMap::new();
    for day in by_day.values() {
        for (pid, sec) in day {
            *totals.entry(pid.clone()).or_insert(0) += sec;
        }
    }
    let mut top: Vec<(String, i64)> = totals.into_iter().collect();
    top.sort_by_key(|(_, sec)| std::cmp::Reverse(*sec));
    let projects = top
        .into_iter()
        .take(8)
        .filter_map(|(pid, _)| meta.get(&pid).cloned())
        .collect();
    Ok(DayProjectMap {
        dates,
        projects,
        hours_by_day_project,
    })
}

fn streak(r: &Reader, user: &User, today: Date, zone: twb_core::Tz) -> Result<Streak> {
    let cutoff = today.add_days(-365 * 3);
    let project_cond = and_cond(r, user, "project_id")?;
    let mut q = r.prepare(&format!(
        "SELECT start_time FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2{project_cond}"
    ))?;
    let mut days: std::collections::BTreeSet<Date> = std::collections::BTreeSet::new();
    for row in q.query_map(params![user.id, cutoff], |x| x.get::<_, Instant>(0))? {
        let at = row?;
        days.insert(at.date_in(zone));
    }
    let anchor = if days.contains(&today) {
        today
    } else {
        today.add_days(-1)
    };
    let mut cursor = anchor;
    let mut current = 0i64;
    while days.contains(&cursor) {
        current += 1;
        cursor = cursor.add_days(-1);
    }
    let mut longest = 0i64;
    let mut run = 0i64;
    let mut prev: Option<Date> = None;
    for d in &days {
        if prev.is_some_and(|p| p.add_days(1) == *d) {
            run += 1;
        } else {
            run = 1;
        }
        longest = longest.max(run);
        prev = Some(*d);
    }
    let month_start = Date::new(today.year(), today.month(), 1)?;
    let tracked_this_month = days
        .iter()
        .filter(|d| **d >= month_start && **d <= today)
        .count() as i64;
    let total_days = today.days_since(month_start) + 1;
    Ok(Streak {
        current_streak: current,
        longest_streak: longest,
        tracked_days_this_month: tracked_this_month,
        total_days_this_month: total_days.max(1),
    })
}

fn focus_stats(
    r: &Reader,
    user: &User,
    today: Date,
    zone: twb_core::Tz,
    period: i64,
) -> Result<FocusStats> {
    let start = today.add_days(-(period - 1));
    let project_cond = and_cond(r, user, "project_id")?;
    let mut q = r.prepare(&format!(
        "SELECT start_time, duration_seconds FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3{project_cond}"
    ))?;
    let mut qualifying: Vec<i64> = Vec::new();
    let mut longest = 0i64;
    let mut tracked_days: std::collections::BTreeSet<Date> = std::collections::BTreeSet::new();
    let mut hour_seconds: HashMap<i64, i64> = HashMap::new();
    let mut dow_seconds: HashMap<i64, i64> = HashMap::new();
    let mut entries = 0i64;
    for row in q.query_map(params![user.id, start, today], |x| {
        Ok((x.get::<_, Instant>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (at, sec) = row?;
        let local = at.local(zone);
        let date = at.date_in(zone);
        tracked_days.insert(date);
        entries += 1;
        *hour_seconds.entry(i64::from(local.hour())).or_insert(0) += sec;
        let dow = i64::from(date.weekday_from_monday());
        *dow_seconds.entry(dow).or_insert(0) += sec;
        if sec >= 300 {
            qualifying.push(sec);
        }
        longest = longest.max(sec);
    }
    let avg_minutes = if qualifying.is_empty() {
        Dec4::ZERO
    } else {
        let sum: i64 = qualifying.iter().sum();
        Dec4::from_int(sum)?.div_to(Dec4::from_int(qualifying.len() as i64 * 60)?, 1)?
    };
    let entries_per_day = if tracked_days.is_empty() {
        Dec4::ZERO
    } else {
        Dec4::from_int(entries)?.div_to(Dec4::from_int(tracked_days.len() as i64)?, 2)?
    };
    let most_productive_hour = hour_seconds
        .iter()
        .max_by_key(|(hour, sec)| (**sec, std::cmp::Reverse(**hour)))
        .map(|(h, _)| *h);
    let most_productive_day = dow_seconds
        .iter()
        .max_by_key(|(dow, sec)| (**sec, std::cmp::Reverse(**dow)))
        .and_then(|(d, _)| DOW.get(*d as usize).map(|s| (*s).to_owned()));
    let hour_distribution = (0..24)
        .map(|h| rules::hours(*hour_seconds.get(&h).unwrap_or(&0)))
        .collect::<Result<Vec<_>>>()?;
    Ok(FocusStats {
        avg_session_length_minutes: avg_minutes,
        longest_session_hours: rules::hours(longest)?,
        entries_per_day,
        most_productive_hour,
        most_productive_day,
        hour_distribution,
    })
}

fn project_breakdown(
    r: &Reader,
    user: &User,
    today: Date,
    period: i64,
) -> Result<Vec<ProjectBreakdown>> {
    let start = today.add_days(-(period - 1));
    let t_project_cond = and_cond(r, user, "t.project_id")?;
    let mut q = r.prepare(&format!(
        "SELECT p.id, p.name, coalesce(sum(t.duration_seconds), 0),
                coalesce(sum(CASE WHEN t.billable = 1 THEN t.duration_seconds ELSE 0 END), 0), count(t.id)
         FROM time_entries t JOIN projects p ON p.id = t.project_id
         WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.work_date BETWEEN ?2 AND ?3{t_project_cond}
         GROUP BY p.id, p.name ORDER BY sum(t.duration_seconds) DESC LIMIT 8"
    ))?;
    let mut out = Vec::new();
    for row in q.query_map(params![user.id, start, today], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, i64>(3)?,
            x.get::<_, i64>(4)?,
        ))
    })? {
        let (pid, name, sec, billable, count) = row?;
        if sec <= 0 {
            continue;
        }
        out.push(ProjectBreakdown {
            project_id: pid,
            name,
            hours: rules::hours(sec)?,
            billable_hours: rules::hours(billable)?,
            entry_count: count,
            color: PALETTE[(pid.unsigned_abs() as usize) % PALETTE.len()].to_owned(),
        });
    }
    Ok(out)
}

fn heatmap(r: &Reader, user: &User, today: Date, zone: twb_core::Tz) -> Result<Vec<HeatCell>> {
    let start = today.add_days(-(12 * 7 - 1));
    let project_cond = and_cond(r, user, "project_id")?;
    let mut q = r.prepare(&format!(
        "SELECT start_time, duration_seconds FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3{project_cond}"
    ))?;
    let mut by_day: HashMap<Date, i64> = HashMap::new();
    for row in q.query_map(params![user.id, start, today], |x| {
        Ok((x.get::<_, Instant>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (at, sec) = row?;
        *by_day.entry(at.date_in(zone)).or_insert(0) += sec;
    }
    let mut out = Vec::new();
    let mut cur = start;
    while cur <= today {
        let hours = rules::hours(*by_day.get(&cur).unwrap_or(&0))?;
        let level = if hours <= Dec4::ZERO {
            0
        } else if hours < Dec4::from_int(2)? {
            1
        } else if hours < Dec4::from_int(4)? {
            2
        } else if hours < Dec4::from_int(6)? {
            3
        } else {
            4
        };
        out.push(HeatCell {
            date: cur,
            hours,
            level,
        });
        cur = cur.add_days(1);
    }
    Ok(out)
}

fn build_insights(
    summary: &ProductivitySummary,
    daily: &[DailyBreakdown],
    streak: &Streak,
    focus: &FocusStats,
    projects: &[ProjectBreakdown],
) -> Result<Vec<String>> {
    let mut insights = Vec::new();
    if daily.len() >= 14 {
        let last_week: Dec4 = daily[7..]
            .iter()
            .try_fold(Dec4::ZERO, |a, d| a.add(d.hours))?;
        let week_before: Dec4 = daily[..7]
            .iter()
            .try_fold(Dec4::ZERO, |a, d| a.add(d.hours))?;
        if week_before > Dec4::ZERO && summary.week_hours != week_before {
            let diff = summary.week_hours.sub(week_before)?;
            let abs = if diff.is_negative() {
                diff.neg()?
            } else {
                diff
            };
            let pct = abs.percent_of(week_before, 0)?;
            if pct >= Dec4::from_int(1)? {
                let direction = if diff > Dec4::ZERO { "more" } else { "less" };
                insights.push(format!(
                    "You logged {}% {direction} this week than last week",
                    pct.format(0)?
                ));
            }
        }
        let _ = last_week;
    }
    if streak.current_streak >= 3 {
        insights.push(format!(
            "You've tracked time {} days in a row — keep it up!",
            streak.current_streak
        ));
    }
    if let Some(hour) = focus.most_productive_hour
        && (0..=23).contains(&hour)
    {
        insights.push(format!(
            "Your most productive time is {hour:02}:00–{:02}:00",
            (hour + 1) % 24
        ));
    }
    if let Some(top) = projects.first() {
        let total: Dec4 = projects
            .iter()
            .try_fold(Dec4::ZERO, |a, p| a.add(p.hours))?;
        if total > Dec4::ZERO && top.hours > Dec4::ZERO {
            let pct = top.hours.percent_of(total, 0)?;
            if pct > Dec4::ZERO {
                insights.push(format!(
                    "{} accounted for {}% of your tracked time",
                    top.name,
                    pct.format(0)?
                ));
            }
        }
    }
    if summary.billable_percent_week > 0 {
        insights.push(format!(
            "Your billable rate this week is {}%",
            summary.billable_percent_week
        ));
    }
    insights.truncate(4);
    Ok(insights)
}

// ---------------------------------------------------------------------------------------------
// /api/stats and /api/reports/week-comparison
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct StatsReply {
    pub today_hours: Dec4,
    pub week_hours: Dec4,
    pub month_hours: Dec4,
    pub total_hours: Dec4,
    pub standard_hours_per_day: Dec4,
    pub today_regular_hours: Dec4,
    pub today_overtime_hours: Dec4,
    pub week_regular_hours: Dec4,
    pub week_overtime_hours: Dec4,
    pub overtime_ytd_hours: Dec4,
}

pub fn stats(r: &Reader, user: &User) -> Result<StatsReply> {
    let today = r.today_for(user)?;
    let week_start = today.week_start(user.week_start_day);
    let own = if user.is_admin { None } else { Some(user.id) };
    let project_cond = and_cond(r, user, "project_id")?;
    let hours_between = |from: Date, to: Date| -> Result<Dec4> {
        let seconds: i64 = match own {
            Some(id) => r.query_row(
                &format!(
                    "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
                     WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3{project_cond}"
                ),
                params![id, from, to],
                |x| x.get(0),
            )?,
            None => r.query_row(
                &format!(
                    "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
                     WHERE end_time IS NOT NULL AND work_date BETWEEN ?1 AND ?2{project_cond}"
                ),
                params![from, to],
                |x| x.get(0),
            )?,
        };
        rules::hours(seconds)
    };
    let today_hours = hours_between(today, today)?;
    let week_hours = hours_between(week_start, today)?;
    let month_hours = hours_between(today.add_days(-30), today)?;
    let total_seconds: i64 = r.query_row(
        &format!(
            "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL{project_cond}"
        ),
        [user.id],
        |x| x.get(0),
    )?;
    let today_ot = twb_timerules::store::calculate_period_overtime(r, user, today, today, None)?;
    let week_ot =
        twb_timerules::store::calculate_period_overtime(r, user, week_start, today, None)?;
    let ytd = twb_timerules::store::overtime_ytd(r, user)?;
    Ok(StatsReply {
        today_hours,
        week_hours,
        month_hours,
        total_hours: rules::hours(total_seconds)?,
        standard_hours_per_day: standard_hours(r, user.id)?,
        today_regular_hours: today_ot.regular_hours,
        today_overtime_hours: today_ot.overtime_hours,
        week_regular_hours: week_ot.regular_hours,
        week_overtime_hours: week_ot.overtime_hours,
        overtime_ytd_hours: ytd.overtime_hours,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WeekDayHours {
    pub day: Date,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WeekSide {
    pub total_hours: Dec4,
    pub by_day: Vec<WeekDayHours>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WeekComparison {
    pub current_week: WeekSide,
    pub last_week: WeekSide,
    /// `None` when last week had no hours.
    pub change_percent: Option<Dec4>,
}

pub fn week_comparison(r: &Reader, user: &User) -> Result<WeekComparison> {
    let today = r.today_for(user)?;
    let today_start = today.week_start(user.week_start_day);
    let week_start = today_start;
    let last_start = week_start.add_days(-7);
    let last_end = today.add_days(-7);
    let project_cond = and_cond(r, user, "project_id")?;
    let load = |from: Date, to: Date| -> Result<BTreeMap<Date, Dec4>> {
        let mut q = r.prepare(&format!(
            "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3{project_cond} GROUP BY work_date"
        ))?;
        let mut map = BTreeMap::new();
        for row in q.query_map(params![user.id, from, to], |x| {
            Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
        })? {
            let (d, s) = row?;
            map.insert(d, rules::hours(s)?);
        }
        Ok(map)
    };
    let current_map = load(week_start, today)?;
    let last_map = load(last_start, last_end)?;
    let dense =
        |from: Date, to: Date, map: &BTreeMap<Date, Dec4>| -> Result<(Vec<WeekDayHours>, Dec4)> {
            let mut series = Vec::new();
            let mut total = Dec4::ZERO;
            let mut d = from;
            while d <= to {
                let h = map.get(&d).copied().unwrap_or(Dec4::ZERO);
                total = total.add(h)?;
                series.push(WeekDayHours { day: d, hours: h });
                d = d.add_days(1);
            }
            Ok((series, total))
        };
    let (current_days, current_total) = dense(week_start, today, &current_map)?;
    let (last_days, last_total) = dense(last_start, last_end, &last_map)?;
    Ok(WeekComparison {
        current_week: WeekSide {
            total_hours: current_total.round_to(2)?,
            by_day: current_days,
        },
        last_week: WeekSide {
            total_hours: last_total.round_to(2)?,
            by_day: last_days,
        },
        change_percent: rules::change_percent_or_none(current_total, last_total)?,
    })
}

// The old report pages use the report functions of `store` and `pages`; the handlers are in api.rs.
