//! The old report pages as data, and the saved views and share links of a report.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, params, params_from_iter};
use twb_core::{Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User, auth};

use crate::rules;
use crate::store::{self, can_view_all, restricted};

fn text(t: &str) -> Sql {
    Sql::Text(t.to_owned())
}

fn display_user(r: &Reader, id: i64) -> Result<Option<User>> {
    User::load(r, id)
}

// ---------------------------------------------------------------------------------------------
// Main reports page (old /reports)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecentEntry {
    pub id: i64,
    pub project_name: Option<String>,
    pub client_name: Option<String>,
    pub user_name: String,
    pub work_date: Date,
    pub start_time: Instant,
    pub duration_seconds: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OverviewSummary {
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub active_projects: i64,
    pub total_users: i64,
    pub total_payments: Dec4,
    pub payment_count: i64,
    pub payment_fees: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OverviewComparison {
    pub this_month_hours: Dec4,
    pub last_month_hours: Dec4,
    pub change: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Overview {
    pub summary: OverviewSummary,
    pub recent_entries: Vec<RecentEntry>,
    pub comparison: OverviewComparison,
}

/// The payment scope of a person who is not an admin: the bills they made or bills of projects
/// where they logged hours (once for each payment).
fn payment_scope(user: &User) -> (String, Vec<Sql>) {
    if user.is_admin {
        return ("1=1".to_owned(), Vec::new());
    }
    (
        "(i.created_by = ? OR EXISTS (SELECT 1 FROM time_entries te WHERE te.project_id = i.project_id AND te.user_id = ?))"
            .to_owned(),
        vec![Sql::Integer(user.id), Sql::Integer(user.id)],
    )
}

pub fn overview(r: &Reader, user: &User) -> Result<Overview> {
    let today = r.today_for(user)?;
    let all = can_view_all(user);
    let own = if all {
        "1=1".to_owned()
    } else {
        format!("t.user_id = {}", user.id)
    };
    let (total_seconds, billable_seconds): (i64, i64) = r.query_row(
        &format!(
            "SELECT coalesce(sum(t.duration_seconds), 0),
                    coalesce(sum(CASE WHEN t.billable = 1 THEN t.duration_seconds ELSE 0 END), 0)
             FROM time_entries t WHERE t.end_time IS NOT NULL AND {own}"
        ),
        [],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let active_projects: i64 = r.query_row(
        "SELECT count(*) FROM projects WHERE status = 'active'",
        [],
        |x| x.get(0),
    )?;
    let total_users: i64 = if user.is_admin {
        r.query_row("SELECT count(*) FROM users WHERE is_active = 1", [], |x| {
            x.get(0)
        })?
    } else {
        1
    };
    let (scope_sql, scope_values) = payment_scope(user);
    let from = today.add_days(-30);
    let payments: (Dec4, i64, Dec4) = r.query_row(
        &format!(
            "SELECT coalesce(sum(p.amount), 0), count(p.id), coalesce(sum(p.gateway_fee), 0)
             FROM payments p JOIN invoices i ON i.id = p.invoice_id
             WHERE p.payment_date >= ? AND p.status = 'completed' AND {scope_sql}"
        ),
        params_from_iter(
            std::iter::once(text(&from.to_string())).chain(scope_values.iter().cloned()),
        ),
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    let mut q = r.prepare(&format!(
        "SELECT t.id, p.name, c.name, coalesce(nullif(trim(u.full_name), ''), u.username),
                t.work_date, t.start_time, coalesce(t.duration_seconds, 0)
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         LEFT JOIN users u ON u.id = t.user_id
         WHERE t.end_time IS NOT NULL AND {own}
         ORDER BY t.start_time DESC, t.id DESC LIMIT 10"
    ))?;
    let recent_entries = q
        .query_map([], |x| {
            Ok(RecentEntry {
                id: x.get(0)?,
                project_name: x.get(1)?,
                client_name: x.get(2)?,
                user_name: x.get(3)?,
                work_date: x.get(4)?,
                start_time: x.get(5)?,
                duration_seconds: x.get(6)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let month_start = Date::new(today.year(), today.month(), 1)?;
    let prev = month_start.add_days(-1);
    let last_month_start = Date::new(prev.year(), prev.month(), 1)?;
    let month_seconds = |from: Date, to: Date| -> Result<i64> {
        Ok(r.query_row(
            &format!(
                "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t
                 WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
            ),
            params![from, to],
            |x| x.get(0),
        )?)
    };
    let this_seconds = month_seconds(month_start, today)?;
    let last_seconds = month_seconds(last_month_start, prev)?;
    let this_hours = rules::hours(this_seconds)?;
    let last_hours = rules::hours(last_seconds)?;
    let change = if last_seconds > 0 {
        Dec4::from_int(this_seconds)?
            .sub(Dec4::from_int(last_seconds)?)?
            .percent_of(Dec4::from_int(last_seconds)?, 1)?
    } else {
        Dec4::ZERO
    };
    Ok(Overview {
        summary: OverviewSummary {
            total_hours: rules::hours(total_seconds)?,
            billable_hours: rules::hours(billable_seconds)?,
            active_projects,
            total_users,
            total_payments: payments.0.round_to(2)?,
            payment_count: payments.1,
            payment_fees: payments.2.round_to(2)?,
        },
        recent_entries,
        comparison: OverviewComparison {
            this_month_hours: this_hours,
            last_month_hours: last_hours,
            change,
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Week in review and comparison
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectHours {
    pub name: String,
    pub hours: Dec4,
    pub billable_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WeekInReview {
    pub week_start: Date,
    pub week_end: Date,
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub non_billable_hours: Dec4,
    pub entry_count: i64,
    pub top_projects: Vec<ProjectHours>,
}

pub fn week_in_review(r: &Reader, user: &User) -> Result<WeekInReview> {
    let today = r.today_for(user)?;
    let start = today.week_start(user.week_start_day);
    let end = start.add_days(6);
    let all = can_view_all(user);
    let own = if all {
        "1=1".to_owned()
    } else {
        format!("t.user_id = {}", user.id)
    };
    let mut q = r.prepare(&format!(
        "SELECT t.project_id, coalesce(p.name, c.name, 'No project'), coalesce(t.duration_seconds, 0), t.billable
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
    ))?;
    let rows = q
        .query_map(params![start, end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
                x.get::<_, bool>(3)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total_seconds = 0i64;
    let mut billable_seconds = 0i64;
    let mut by_project: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for (_pid, name, seconds, billable) in &rows {
        total_seconds += seconds;
        let entry = by_project.entry(name.clone()).or_insert((0, 0));
        entry.0 += seconds;
        if *billable {
            billable_seconds += seconds;
            entry.1 += seconds;
        }
    }
    let mut top: Vec<ProjectHours> = by_project
        .into_iter()
        .map(|(name, (seconds, billable))| {
            Ok(ProjectHours {
                name,
                hours: rules::hours(seconds)?,
                billable_hours: rules::hours(billable)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    top.sort_by(|a, b| {
        b.hours
            .raw()
            .cmp(&a.hours.raw())
            .then_with(|| a.name.cmp(&b.name))
    });
    top.truncate(10);
    let total_hours = rules::hours(total_seconds)?;
    let billable_hours = rules::hours(billable_seconds)?;
    Ok(WeekInReview {
        week_start: start,
        week_end: end,
        total_hours,
        billable_hours,
        non_billable_hours: total_hours.sub(billable_hours)?,
        entry_count: rows.len() as i64,
        top_projects: top,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ComparisonSide {
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Comparison {
    pub current: ComparisonSide,
    pub previous: ComparisonSide,
    pub change: Dec4,
}

pub fn comparison(r: &Reader, user: &User, period: &str) -> Result<Comparison> {
    let today = r.today_for(user)?;
    let all = user.is_admin || user.can("view_all_time_entries");
    let own = if all {
        "1=1".to_owned()
    } else {
        format!("t.user_id = {}", user.id)
    };
    let (this_start, prev_start, prev_end) = if period == "month" {
        let this = Date::new(today.year(), today.month(), 1)?;
        let prev = this.add_days(-1);
        (this, Date::new(prev.year(), prev.month(), 1)?, prev)
    } else {
        let this = Date::new(today.year(), 1, 1)?;
        let prev_start = Date::new(today.year() - 1, 1, 1)?;
        let prev_end = Date::new(today.year(), 1, 1)?.add_days(-1);
        (this, prev_start, prev_end)
    };
    let sum = |from: Date, to: Date| -> Result<i64> {
        Ok(r.query_row(
            &format!(
                "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t
                 WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
            ),
            params![from, to],
            |x| x.get(0),
        )?)
    };
    let current_seconds = sum(this_start, today)?;
    let previous_seconds = sum(prev_start, prev_end)?;
    let current_hours = rules::hours(current_seconds)?;
    let previous_hours = rules::hours(previous_seconds)?;
    let change = if previous_seconds > 0 {
        Dec4::from_int(current_seconds)?
            .sub(Dec4::from_int(previous_seconds)?)?
            .percent_of(Dec4::from_int(previous_seconds)?, 1)?
    } else {
        Dec4::ZERO
    };
    Ok(Comparison {
        current: ComparisonSide {
            hours: current_hours,
        },
        previous: ComparisonSide {
            hours: previous_hours,
        },
        change,
    })
}

// ---------------------------------------------------------------------------------------------
// Summary report (old /api/v1/reports/summary and /reports/summary)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct SummaryProject {
    pub project_id: i64,
    pub project_name: String,
    pub hours: Dec4,
    pub entries: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SummaryBody {
    pub start_date: Date,
    pub end_date: Date,
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub total_entries: i64,
    pub by_project: Vec<SummaryProject>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SummaryReport {
    pub summary: SummaryBody,
}

#[derive(Debug, Clone)]
pub struct SummaryFilters {
    pub start: Date,
    pub end: Date,
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
}

pub fn summary_report(r: &Reader, user: &User, f: &SummaryFilters) -> Result<SummaryReport> {
    if let Some(id) = f.user_id
        && id != user.id
        && !user.is_admin
    {
        return Err(Error::forbidden());
    }
    let user_filter = if user.is_admin {
        f.user_id
    } else {
        Some(f.user_id.unwrap_or(user.id))
    };
    let mut sql = "SELECT t.project_id, coalesce(p.name, 'Unknown'), coalesce(t.duration_seconds, 0), t.billable
                   FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
                   WHERE t.end_time IS NOT NULL AND t.work_date BETWEEN ? AND ?"
        .to_owned();
    let mut values = vec![text(&f.start.to_string()), text(&f.end.to_string())];
    if let Some(id) = user_filter {
        sql.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.project_id {
        sql.push_str(" AND t.project_id = ?");
        values.push(Sql::Integer(id));
    }
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
                x.get::<_, bool>(3)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total_seconds = 0i64;
    let mut billable_seconds = 0i64;
    let mut by_project: BTreeMap<i64, (String, i64, i64)> = BTreeMap::new();
    for (pid, name, seconds, billable) in &rows {
        total_seconds += seconds;
        if *billable {
            billable_seconds += seconds;
        }
        if let Some(pid) = pid {
            let entry = by_project.entry(*pid).or_insert((name.clone(), 0, 0));
            entry.1 += seconds;
            entry.2 += 1;
        }
    }
    let by_project = by_project
        .into_iter()
        .map(|(project_id, (project_name, seconds, entries))| {
            Ok(SummaryProject {
                project_id,
                project_name,
                hours: rules::hours(seconds)?,
                entries,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SummaryReport {
        summary: SummaryBody {
            start_date: f.start,
            end_date: f.end,
            total_hours: rules::hours(total_seconds)?,
            billable_hours: rules::hours(billable_seconds)?,
            total_entries: rows.len() as i64,
            by_project,
        },
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DailyPoint {
    pub date: Date,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SummaryPage {
    pub today_hours: Dec4,
    pub week_hours: Dec4,
    pub month_hours: Dec4,
    pub top_projects: Vec<SummaryProject>,
    pub daily_trends: Vec<DailyPoint>,
}

pub fn summary_page(r: &Reader, user: &User) -> Result<SummaryPage> {
    let today = r.today_for(user)?;
    let all = user.is_admin;
    let own = if all {
        "1=1".to_owned()
    } else {
        format!("t.user_id = {}", user.id)
    };
    let total = |from: Date, to: Date, project: Option<i64>| -> Result<Dec4> {
        let seconds: i64 = match project {
            Some(id) => r.query_row(
                &format!(
                    "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t
                     WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2 AND t.project_id = ?3"
                ),
                params![from, to, id],
                |x| x.get(0),
            )?,
            None => r.query_row(
                &format!(
                    "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t
                     WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2"
                ),
                params![from, to],
                |x| x.get(0),
            )?,
        };
        rules::hours(seconds)
    };
    let today_hours = total(today, today, None)?;
    let week_hours = total(today.add_days(-7), today, None)?;
    let month_start = today.add_days(-30);
    let month_hours = total(month_start, today, None)?;
    let mut q = r.prepare(if all {
        "SELECT id, name FROM projects WHERE status = 'active'"
    } else {
        "SELECT id, name FROM projects WHERE status = 'active'
         AND id IN (SELECT DISTINCT project_id FROM time_entries WHERE user_id = ?1 AND project_id IS NOT NULL)"
    })?;
    let projects = if all {
        q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        q.query_map([user.id], |x| {
            Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let mut top_projects = Vec::new();
    for (id, name) in projects {
        let hours = total(month_start, today, Some(id))?;
        if hours > Dec4::ZERO {
            let entries: i64 = r.query_row(
                &format!(
                    "SELECT count(*) FROM time_entries t WHERE t.end_time IS NOT NULL AND {own}
                     AND t.work_date BETWEEN ?1 AND ?2 AND t.project_id = ?3"
                ),
                params![month_start, today, id],
                |x| x.get(0),
            )?;
            top_projects.push(SummaryProject {
                project_id: id,
                project_name: name,
                hours,
                entries,
            });
        }
    }
    top_projects.sort_by(|a, b| {
        b.hours
            .raw()
            .cmp(&a.hours.raw())
            .then_with(|| a.project_name.cmp(&b.project_name))
    });
    top_projects.truncate(10);
    let mut q = r.prepare(&format!(
        "SELECT t.work_date, coalesce(sum(t.duration_seconds), 0) FROM time_entries t
         WHERE t.end_time IS NOT NULL AND {own} AND t.work_date BETWEEN ?1 AND ?2 GROUP BY t.work_date"
    ))?;
    let start = today.add_days(-13);
    let mut map: HashMap<Date, i64> = HashMap::new();
    for row in q.query_map(params![start, today], |x| {
        Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (d, s) = row?;
        map.insert(d, s);
    }
    let mut daily_trends = Vec::new();
    for i in 0..14 {
        let date = start.add_days(i);
        daily_trends.push(DailyPoint {
            date,
            hours: rules::hours(*map.get(&date).unwrap_or(&0))?,
        });
    }
    Ok(SummaryPage {
        today_hours,
        week_hours,
        month_hours,
        top_projects,
        daily_trends,
    })
}

// ---------------------------------------------------------------------------------------------
// Project report
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ProjectFilters {
    pub start: Date,
    pub end: Date,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserHours {
    pub username: String,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectRow {
    pub id: Option<i64>,
    pub name: String,
    pub client: Option<String>,
    pub description: String,
    pub billable: bool,
    pub hourly_rate: Option<Dec4>,
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub billable_amount: Dec4,
    pub total_costs: Dec4,
    pub billable_costs: Dec4,
    pub fees: Dec4,
    pub total_value: Dec4,
    pub user_totals: Vec<UserHours>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectSummary {
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub total_billable_amount: Dec4,
    pub total_costs: Dec4,
    pub total_billable_costs: Dec4,
    pub fees: Dec4,
    pub total_project_value: Dec4,
    pub projects_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectReport {
    pub start_date: Date,
    pub end_date: Date,
    pub projects_data: Vec<ProjectRow>,
    pub summary: ProjectSummary,
}

pub fn project_report(r: &Reader, user: &User, f: &ProjectFilters) -> Result<ProjectReport> {
    let all = can_view_all(user);
    if let Some(id) = f.user_id
        && !all
        && id != user.id
    {
        return Err(Error::forbidden());
    }
    let mut cond = store::entry_scope(r, user, all)?;
    let mut values = vec![text(&f.start.to_string()), text(&f.end.to_string())];
    cond.push_str(" AND t.work_date BETWEEN ? AND ?");
    if let Some(id) = f.project_id {
        cond.push_str(" AND t.project_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.user_id {
        cond.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(id));
    }
    let sql = format!(
        "SELECT t.id, t.project_id, coalesce(t.client_id, p.client_id), p.name, p.description, p.billable,
                p.hourly_rate, coalesce(t.duration_seconds, 0), t.billable,
                coalesce(nullif(trim(u.full_name), ''), u.username), c.name
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         LEFT JOIN users u ON u.id = t.user_id
         WHERE {cond} ORDER BY t.start_time DESC, t.id DESC"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, Option<i64>>(1)?,
                x.get::<_, Option<i64>>(2)?,
                x.get::<_, Option<String>>(3)?,
                x.get::<_, Option<String>>(4)?,
                x.get::<_, Option<bool>>(5)?,
                x.get::<_, Option<Dec4>>(6)?,
                x.get::<_, i64>(7)?,
                x.get::<_, bool>(8)?,
                x.get::<_, String>(9)?,
                x.get::<_, Option<String>>(10)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let money = store::money_of_lines_pub(r, &cond, &values)?;
    let include_fees = all && f.user_id.is_none();
    let fees: BTreeMap<i64, Dec4> = if include_fees {
        twb_prices::fees::totals_by_project(r, f.start, f.end)?
    } else {
        BTreeMap::new()
    };
    struct Acc {
        id: Option<i64>,
        name: String,
        client: Option<String>,
        description: String,
        billable: bool,
        hourly_rate: Option<Dec4>,
        total_hours: Dec4,
        billable_hours: Dec4,
        billable_amount: Dec4,
        total_costs: Dec4,
        billable_costs: Dec4,
        fees: Dec4,
        total_value: Dec4,
        user_totals: BTreeMap<String, Dec4>,
    }
    let mut map: BTreeMap<(Option<i64>, Option<i64>), Acc> = BTreeMap::new();
    for (
        id,
        project_id,
        client_id,
        project_name,
        description,
        project_billable,
        hourly_rate,
        seconds,
        billable,
        username,
        client_name,
    ) in &rows
    {
        let key = (
            *project_id,
            if project_id.is_none() {
                *client_id
            } else {
                None
            },
        );
        let entry = map.entry(key).or_insert_with(|| Acc {
            id: *project_id,
            name: project_name.clone().unwrap_or_else(|| "No project".into()),
            client: client_name.clone(),
            description: description.clone().unwrap_or_default(),
            billable: project_billable.unwrap_or(true),
            hourly_rate: *hourly_rate,
            total_hours: Dec4::ZERO,
            billable_hours: Dec4::ZERO,
            billable_amount: Dec4::ZERO,
            total_costs: Dec4::ZERO,
            billable_costs: Dec4::ZERO,
            fees: Dec4::ZERO,
            total_value: Dec4::ZERO,
            user_totals: BTreeMap::new(),
        });
        let hours = rules::hours(*seconds)?;
        entry.total_hours = entry.total_hours.add(hours)?;
        if *billable && (project_id.is_none() || entry.billable) {
            entry.billable_hours = entry.billable_hours.add(hours)?;
        }
        let u = entry
            .user_totals
            .entry(username.clone())
            .or_insert(Dec4::ZERO);
        *u = u.add(hours)?;
        if let Some(amount) = money.get(id)
            && entry.billable
        {
            entry.billable_amount = entry.billable_amount.add(*amount)?;
        }
    }
    // Fee-only projects.
    let mut fee_only: Vec<(i64, Dec4)> = fees
        .iter()
        .filter(|(pid, _)| !map.contains_key(&(Some(**pid), None)))
        .map(|(pid, amount)| (*pid, *amount))
        .collect();
    fee_only.sort_by_key(|(_, amount)| std::cmp::Reverse(amount.raw()));
    for (pid, fee) in fee_only {
        if let Some((name, client, description, billable, hourly_rate)) = r
            .query_row(
                "SELECT p.name, c.name, coalesce(p.description, ''), p.billable, p.hourly_rate
                 FROM projects p LEFT JOIN clients c ON c.id = p.client_id WHERE p.id = ?1",
                [pid],
                |x| {
                    Ok((
                        x.get::<_, String>(0)?,
                        x.get::<_, Option<String>>(1)?,
                        x.get::<_, String>(2)?,
                        x.get::<_, bool>(3)?,
                        x.get::<_, Option<Dec4>>(4)?,
                    ))
                },
            )
            .optional()?
        {
            map.insert(
                (Some(pid), None),
                Acc {
                    id: Some(pid),
                    name,
                    client,
                    description,
                    billable,
                    hourly_rate,
                    total_hours: Dec4::ZERO,
                    billable_hours: Dec4::ZERO,
                    billable_amount: Dec4::ZERO,
                    total_costs: Dec4::ZERO,
                    billable_costs: Dec4::ZERO,
                    fees: fee,
                    total_value: Dec4::ZERO,
                    user_totals: BTreeMap::new(),
                },
            );
        }
    }
    let mut rows_out = Vec::new();
    let (
        mut total_hours,
        mut billable_hours,
        mut total_amount,
        mut total_costs,
        mut total_billable_costs,
        mut total_fees,
        mut total_value,
    ) = (
        Dec4::ZERO,
        Dec4::ZERO,
        Dec4::ZERO,
        Dec4::ZERO,
        Dec4::ZERO,
        Dec4::ZERO,
        Dec4::ZERO,
    );
    for ((_, _), mut acc) in map {
        let mut sql = String::from(
            "SELECT amount, billable FROM project_costs WHERE project_id = ?1 AND cost_date BETWEEN ?2 AND ?3",
        );
        let mut cvalues = vec![
            Sql::Integer(acc.id.unwrap_or(0)),
            text(&f.start.to_string()),
            text(&f.end.to_string()),
        ];
        if !all {
            sql.push_str(" AND user_id = ?");
            cvalues.push(Sql::Integer(user.id));
        } else if let Some(id) = f.user_id {
            sql.push_str(" AND user_id = ?");
            cvalues.push(Sql::Integer(id));
        }
        if acc.id.is_some() {
            let mut q = r.prepare(&sql)?;
            for row in q.query_map(params_from_iter(&cvalues), |x| {
                Ok((x.get::<_, Dec4>(0)?, x.get::<_, bool>(1)?))
            })? {
                let (amount, billable) = row?;
                acc.total_costs = acc.total_costs.add(amount)?;
                if billable {
                    acc.billable_costs = acc.billable_costs.add(amount)?;
                }
            }
        }
        if let Some(id) = acc.id
            && let Some(fee) = fees.get(&id)
        {
            acc.fees = *fee;
        }
        acc.total_value = acc.billable_amount.add(acc.billable_costs)?.add(acc.fees)?;
        total_hours = total_hours.add(acc.total_hours)?;
        billable_hours = billable_hours.add(acc.billable_hours)?;
        total_amount = total_amount.add(acc.billable_amount)?;
        total_costs = total_costs.add(acc.total_costs)?;
        total_billable_costs = total_billable_costs.add(acc.billable_costs)?;
        total_fees = total_fees.add(acc.fees)?;
        total_value = total_value.add(acc.total_value)?;
        let user_totals = acc
            .user_totals
            .into_iter()
            .map(|(username, hours)| {
                Ok(UserHours {
                    username,
                    hours: hours.round_to(1)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        rows_out.push(ProjectRow {
            id: acc.id,
            name: acc.name,
            client: acc.client,
            description: acc.description,
            billable: acc.billable,
            hourly_rate: acc.hourly_rate,
            total_hours: acc.total_hours.round_to(1)?,
            billable_hours: acc.billable_hours.round_to(1)?,
            billable_amount: acc.billable_amount.round_to(2)?,
            total_costs: acc.total_costs.round_to(2)?,
            billable_costs: acc.billable_costs.round_to(2)?,
            fees: acc.fees.round_to(2)?,
            total_value: acc.total_value.round_to(2)?,
            user_totals,
        });
    }
    rows_out.sort_by_key(|p| p.name.to_lowercase());
    let count = rows_out.len() as i64;
    Ok(ProjectReport {
        start_date: f.start,
        end_date: f.end,
        projects_data: rows_out,
        summary: ProjectSummary {
            total_hours: total_hours.round_to(1)?,
            billable_hours: billable_hours.round_to(1)?,
            total_billable_amount: total_amount.round_to(2)?,
            total_costs: total_costs.round_to(2)?,
            total_billable_costs: total_billable_costs.round_to(2)?,
            fees: total_fees.round_to(2)?,
            total_project_value: total_value.round_to(2)?,
            projects_count: count,
        },
    })
}

// ---------------------------------------------------------------------------------------------
// User report
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct UserFilters {
    pub start: Date,
    pub end: Date,
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserRow {
    pub user_id: Option<i64>,
    pub username: String,
    pub hours: Dec4,
    pub billable_hours: Dec4,
    pub regular_hours: Dec4,
    pub overtime_hours: Dec4,
    pub undertime_hours: Dec4,
    pub days_under: i64,
    pub days_with_overtime: i64,
    pub entries_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserReportSummary {
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub users_count: i64,
    pub projects_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserReport {
    pub start_date: Date,
    pub end_date: Date,
    pub rows: Vec<UserRow>,
    pub summary: UserReportSummary,
}

pub fn user_report(r: &Reader, user: &User, f: &UserFilters) -> Result<UserReport> {
    let all = can_view_all(user);
    if let Some(id) = f.user_id
        && !all
        && id != user.id
    {
        return Err(Error::forbidden());
    }
    let mut cond = store::entry_scope(r, user, all)?;
    let mut values = vec![text(&f.start.to_string()), text(&f.end.to_string())];
    cond.push_str(" AND t.work_date BETWEEN ? AND ?");
    if let Some(id) = f.user_id {
        cond.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.project_id {
        cond.push_str(" AND t.project_id = ?");
        values.push(Sql::Integer(id));
    }
    let sql = format!(
        "SELECT t.user_id, coalesce(nullif(trim(u.full_name), ''), u.username), coalesce(t.duration_seconds, 0),
                t.billable, t.project_id, coalesce(t.client_id, p.client_id)
         FROM time_entries t
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN projects p ON p.id = t.project_id
         WHERE {cond}"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
                x.get::<_, bool>(3)?,
                x.get::<_, Option<i64>>(4)?,
                x.get::<_, Option<i64>>(5)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut totals: BTreeMap<i64, UserRow> = BTreeMap::new();
    let mut projects: std::collections::BTreeSet<Option<i64>> = std::collections::BTreeSet::new();
    let mut total_seconds = 0i64;
    let mut billable_seconds = 0i64;
    for (uid, name, seconds, billable, project_id, _client) in &rows {
        total_seconds += seconds;
        if *billable {
            billable_seconds += seconds;
        }
        projects.insert(*project_id);
        let row = totals.entry(*uid).or_insert_with(|| UserRow {
            user_id: Some(*uid),
            username: name.clone(),
            hours: Dec4::ZERO,
            billable_hours: Dec4::ZERO,
            regular_hours: Dec4::ZERO,
            overtime_hours: Dec4::ZERO,
            undertime_hours: Dec4::ZERO,
            days_under: 0,
            days_with_overtime: 0,
            entries_count: 0,
        });
        let hours = rules::hours(*seconds)?;
        row.hours = row.hours.add(hours)?;
        if *billable {
            row.billable_hours = row.billable_hours.add(hours)?;
        }
        row.entries_count += 1;
    }
    let mut out = Vec::new();
    for (uid, mut row) in totals {
        match display_user(r, uid)? {
            Some(u) => {
                let overtime =
                    twb_timerules::store::calculate_period_overtime(r, &u, f.start, f.end, None)?;
                row.regular_hours = overtime.regular_hours;
                row.overtime_hours = overtime.overtime_hours;
                row.undertime_hours = overtime.undertime_hours;
                row.days_under = overtime.days_under;
                row.days_with_overtime = overtime.days_with_overtime;
            }
            None => row.regular_hours = row.hours,
        }
        row.hours = row.hours.round_to(2)?;
        row.billable_hours = row.billable_hours.round_to(2)?;
        out.push(row);
    }
    out.sort_by_key(|u| u.username.to_lowercase());
    Ok(UserReport {
        start_date: f.start,
        end_date: f.end,
        rows: out,
        summary: UserReportSummary {
            total_hours: rules::hours_1(total_seconds)?,
            billable_hours: rules::hours_1(billable_seconds)?,
            users_count: rows
                .iter()
                .map(|r| r.0)
                .collect::<std::collections::BTreeSet<_>>()
                .len() as i64,
            projects_count: projects.iter().filter(|p| p.is_some()).count() as i64,
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Task report
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TaskFilters {
    pub start: Date,
    pub end: Date,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskRow {
    pub task_id: i64,
    pub task_name: String,
    pub project_id: i64,
    pub project_name: String,
    pub status: String,
    pub completed_at: Option<Instant>,
    pub hours: Dec4,
    pub entries_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskReportSummary {
    pub tasks_count: i64,
    pub total_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskReport {
    pub start_date: Date,
    pub end_date: Date,
    pub rows: Vec<TaskRow>,
    pub summary: TaskReportSummary,
}

pub fn task_report(r: &Reader, user: &User, f: &TaskFilters) -> Result<TaskReport> {
    let all = can_view_all(user);
    if let Some(id) = f.user_id
        && !all
        && id != user.id
    {
        return Err(Error::forbidden());
    }
    let user_filter = if all { f.user_id } else { Some(user.id) };
    let mut cond = String::from("t.end_time IS NOT NULL");
    let mut values = vec![text(&f.start.to_string()), text(&f.end.to_string())];
    cond.push_str(" AND t.work_date BETWEEN ? AND ?");
    if let Some(id) = f.project_id {
        cond.push_str(" AND t.project_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = user_filter {
        cond.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(id));
    }
    if restricted(user) {
        let scope = user.scope(r)?;
        cond.push_str(" AND t.project_id IN (SELECT id FROM projects WHERE ");
        cond.push_str(&scope.projects("id"));
        cond.push(')');
    }
    if let Some(id) = f.project_id
        && restricted(user)
        && !user.scope(r)?.allows_project(id)
    {
        return Err(Error::forbidden());
    }
    let sql = format!(
        "SELECT k.id, k.name, k.project_id, p.name, k.status, k.completed_at,
                coalesce(sum(t.duration_seconds), 0), count(t.id)
         FROM tasks k
         JOIN time_entries t ON t.task_id = k.id
         JOIN projects p ON p.id = k.project_id
         WHERE {cond}
         GROUP BY k.id, k.name, k.project_id, p.name, k.status, k.completed_at
         ORDER BY CASE WHEN k.status = 'done' THEN 0 ELSE 1 END, k.name"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(&values), |x| {
            let seconds: i64 = x.get(6)?;
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
                x.get::<_, String>(3)?,
                x.get::<_, String>(4)?,
                x.get::<_, Option<Instant>>(5)?,
                seconds,
                x.get::<_, i64>(7)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total_seconds = 0i64;
    let mut out = Vec::new();
    for (task_id, task_name, project_id, project_name, status, completed_at, seconds, count) in rows
    {
        total_seconds += seconds;
        out.push(TaskRow {
            task_id,
            task_name,
            project_id,
            project_name,
            status,
            completed_at,
            hours: rules::hours(seconds)?,
            entries_count: count,
        });
    }
    Ok(TaskReport {
        start_date: f.start,
        end_date: f.end,
        summary: TaskReportSummary {
            tasks_count: out.len() as i64,
            total_hours: rules::hours(total_seconds)?,
        },
        rows: out,
    })
}

// ---------------------------------------------------------------------------------------------
// Time entries report
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TimeEntriesFilters {
    pub start: Date,
    pub end: Date,
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub billed: String,
    pub billable: Option<bool>,
    pub source: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeEntryRow {
    pub id: i64,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub user_id: i64,
    pub user_name: String,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub source: String,
    pub billable: bool,
    pub paid: bool,
    pub billed: bool,
    pub duration_seconds: i64,
    pub hours: Dec4,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeEntriesReport {
    pub start_date: Date,
    pub end_date: Date,
    pub items: Vec<TimeEntryRow>,
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub entries_count: i64,
    pub total_hours: Dec4,
}

/// All the entries of a time entries report, oldest filters; the page is cut after.
pub fn time_entries_all(
    r: &Reader,
    user: &User,
    f: &TimeEntriesFilters,
) -> Result<(Vec<TimeEntryRow>, i64)> {
    let all = can_view_all(user);
    if let Some(id) = f.user_id
        && !all
        && id != user.id
    {
        return Err(Error::forbidden());
    }
    if !["all", "yes", "no"].contains(&f.billed.as_str()) {
        return Err(Error::field("billed", "Choose all, yes or no."));
    }
    let mut cond = store::entry_scope(r, user, all)?;
    let mut values = vec![text(&f.start.to_string()), text(&f.end.to_string())];
    cond.push_str(" AND t.work_date BETWEEN ? AND ?");
    let user_filter = if all { f.user_id } else { Some(user.id) };
    if let Some(id) = user_filter {
        cond.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.project_id {
        cond.push_str(" AND t.project_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.client_id {
        cond.push_str(" AND coalesce(t.client_id, p.client_id) = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.task_id {
        cond.push_str(" AND t.task_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(b) = f.billable {
        cond.push_str(if b {
            " AND t.billable = 1"
        } else {
            " AND t.billable = 0"
        });
    }
    if let Some(source) = f
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        cond.push_str(" AND t.source = ?");
        values.push(text(source));
    }
    for tag in f.tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        cond.push_str(" AND twb_lower(coalesce(t.tags, '')) LIKE twb_lower(?)");
        values.push(text(&format!("%{tag}%")));
    }
    let billed_clause = "(t.paid = 1 OR EXISTS (SELECT 1 FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
        WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.status <> 'draft'))";
    if f.billed == "yes" {
        cond.push_str(" AND ");
        cond.push_str(billed_clause);
    } else if f.billed == "no" {
        cond.push_str(" AND NOT ");
        cond.push_str(billed_clause);
    }
    let sql = format!(
        "SELECT t.id, t.work_date, t.start_time, t.end_time, t.user_id,
                coalesce(nullif(trim(u.full_name), ''), u.username),
                t.project_id, p.name, coalesce(t.client_id, p.client_id), c.name,
                t.task_id, k.name, t.notes, t.tags, t.source, t.billable, t.paid,
                {billed_clause}, coalesce(t.duration_seconds, 0), t.created_at, t.updated_at
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         LEFT JOIN tasks k ON k.id = t.task_id
         LEFT JOIN users u ON u.id = t.user_id
         WHERE {cond} ORDER BY t.start_time DESC, t.id DESC"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(&values), |x| {
            let seconds: i64 = x.get(18)?;
            Ok((
                TimeEntryRow {
                    id: x.get(0)?,
                    work_date: x.get(1)?,
                    start_time: x.get(2)?,
                    end_time: x.get(3)?,
                    user_id: x.get(4)?,
                    user_name: x.get(5)?,
                    project_id: x.get(6)?,
                    project_name: x.get(7)?,
                    client_id: x.get(8)?,
                    client_name: x.get(9)?,
                    task_id: x.get(10)?,
                    task_name: x.get(11)?,
                    notes: x.get(12)?,
                    tags: x.get(13)?,
                    source: x.get(14)?,
                    billable: x.get(15)?,
                    paid: x.get(16)?,
                    billed: x.get(17)?,
                    duration_seconds: seconds,
                    hours: Dec4::ZERO,
                    created_at: x.get(19)?,
                    updated_at: x.get(20)?,
                },
                seconds,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    let mut total_seconds = 0i64;
    for (mut row, seconds) in rows {
        row.hours = rules::hours(seconds)?;
        total_seconds += seconds;
        out.push(row);
    }
    Ok((out, total_seconds))
}

pub fn time_entries_page(
    r: &Reader,
    user: &User,
    f: &TimeEntriesFilters,
    page: u32,
    per_page: u32,
) -> Result<TimeEntriesReport> {
    let (rows, seconds) = time_entries_all(r, user, f)?;
    let page = page.max(1);
    let per_page = per_page.clamp(1, 100);
    let total = rows.len() as i64;
    let start = ((page - 1) as usize * per_page as usize).min(rows.len());
    let end = (start + per_page as usize).min(rows.len());
    let items = rows[start..end].to_vec();
    Ok(TimeEntriesReport {
        start_date: f.start,
        end_date: f.end,
        items,
        total,
        page,
        per_page,
        entries_count: total,
        total_hours: rules::hours(seconds)?,
    })
}

// ---------------------------------------------------------------------------------------------
// Unpaid hours report
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct UnpaidFilters {
    pub start: Date,
    pub end: Date,
    pub client_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnpaidEntry {
    pub id: i64,
    pub user_name: String,
    pub project_name: String,
    pub task_name: Option<String>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub hours: Dec4,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnpaidProject {
    pub project_id: Option<i64>,
    pub project_name: String,
    pub hours: Dec4,
    pub amount: Dec4,
    pub show_rate: bool,
    pub rate: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnpaidClient {
    pub client_id: i64,
    pub client_name: String,
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub estimated_amount: Dec4,
    pub projects: Vec<UnpaidProject>,
    pub entries: Vec<UnpaidEntry>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnpaidSummary {
    pub total_unpaid_hours: Dec4,
    pub total_estimated_amount: Dec4,
    pub clients_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnpaidReport {
    pub start_date: Date,
    pub end_date: Date,
    pub client_data: Vec<UnpaidClient>,
    pub summary: UnpaidSummary,
}

pub fn unpaid_hours_report(r: &Reader, user: &User, f: &UnpaidFilters) -> Result<UnpaidReport> {
    let all = can_view_all(user);
    let mut cond = String::from(
        "t.billable = 1 AND t.end_time IS NOT NULL AND t.work_date BETWEEN ? AND ?
         AND NOT EXISTS (SELECT 1 FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
             WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.payment_status = 'fully_paid')
         AND (t.project_id IS NULL
              OR NOT EXISTS (SELECT 1 FROM projects fp WHERE fp.id = t.project_id AND fp.is_fixed_fee = 1)
              OR EXISTS (SELECT 1 FROM invoice_time_links l WHERE l.time_entry_id = t.id AND l.released_at IS NULL))",
    );
    let mut values = vec![text(&f.start.to_string()), text(&f.end.to_string())];
    if !all {
        cond.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(user.id));
    }
    if let Some(id) = f.client_id {
        cond.push_str(" AND coalesce(t.client_id, (SELECT client_id FROM projects WHERE id = t.project_id)) = ?");
        values.push(Sql::Integer(id));
    }
    let sql = format!(
        "SELECT t.id, t.project_id, p.name, coalesce(t.client_id, p.client_id), c.name,
                coalesce(nullif(trim(u.full_name), ''), u.username), k.name, t.work_date, t.start_time,
                t.end_time, coalesce(t.duration_seconds, 0), t.notes
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         LEFT JOIN tasks k ON k.id = t.task_id
         LEFT JOIN users u ON u.id = t.user_id
         WHERE {cond} ORDER BY t.start_time, t.id"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, Option<i64>>(1)?,
                x.get::<_, Option<String>>(2)?,
                x.get::<_, Option<i64>>(3)?,
                x.get::<_, Option<String>>(4)?,
                x.get::<_, String>(5)?,
                x.get::<_, Option<String>>(6)?,
                x.get::<_, Date>(7)?,
                x.get::<_, Instant>(8)?,
                x.get::<_, Option<Instant>>(9)?,
                x.get::<_, i64>(10)?,
                x.get::<_, Option<String>>(11)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let money = store::money_of_lines_pub(r, &cond, &values)?;
    // Client default rates and project rates for show_rate.
    struct ClientAcc {
        client_id: i64,
        client_name: String,
        default_rate: Option<Dec4>,
        seconds: i64,
        hours: Dec4,
        amount: Dec4,
        projects: BTreeMap<Option<i64>, (String, Dec4, Dec4, Dec4)>,
        entries: Vec<UnpaidEntry>,
    }
    let mut clients: BTreeMap<i64, ClientAcc> = BTreeMap::new();
    for (
        id,
        project_id,
        project_name,
        client_id,
        client_name,
        user_name,
        task_name,
        work_date,
        start_time,
        end_time,
        seconds,
        notes,
    ) in rows
    {
        let Some(cid) = client_id else { continue };
        let client_name = client_name.unwrap_or_else(|| "Unknown".into());
        let default_rate = r
            .query_row(
                "SELECT default_hourly_rate FROM clients WHERE id = ?1",
                [cid],
                |x| x.get(0),
            )
            .optional()?
            .flatten();
        let entry = clients.entry(cid).or_insert_with(|| ClientAcc {
            client_id: cid,
            client_name: client_name.clone(),
            default_rate,
            seconds: 0,
            hours: Dec4::ZERO,
            amount: Dec4::ZERO,
            projects: BTreeMap::new(),
            entries: Vec::new(),
        });
        let hours = rules::hours(seconds)?;
        entry.seconds += seconds;
        entry.hours = entry.hours.add(hours)?;
        let project_rate: Option<Dec4> = match project_id {
            Some(pid) => r
                .query_row(
                    "SELECT hourly_rate FROM projects WHERE id = ?1",
                    [pid],
                    |x| x.get::<_, Option<Dec4>>(0),
                )
                .optional()?
                .flatten(),
            None => None,
        };
        let rate = project_rate.or(entry.default_rate).unwrap_or(Dec4::ZERO);
        let amount = money.get(&id).copied().unwrap_or(Dec4::ZERO);
        entry.amount = entry.amount.add(amount)?;
        let p = entry.projects.entry(project_id).or_insert_with(|| {
            (
                project_name.unwrap_or_else(|| "No project".into()),
                Dec4::ZERO,
                Dec4::ZERO,
                rate,
            )
        });
        p.1 = p.1.add(hours)?;
        p.2 = p.2.add(amount)?;
        let pname = p.0.clone();
        entry.entries.push(UnpaidEntry {
            id,
            user_name,
            project_name: pname,
            task_name,
            work_date,
            start_time,
            end_time,
            hours,
            notes,
        });
    }
    let mut client_data = Vec::new();
    let mut total_hours = Dec4::ZERO;
    let mut total_amount = Dec4::ZERO;
    for (_, acc) in clients {
        let projects = acc
            .projects
            .into_iter()
            .map(|(project_id, (project_name, hours, amount, rate))| {
                let hours = hours.round_to(2)?;
                let amount = amount.round_to(2)?;
                let show_rate = if rate > Dec4::ZERO {
                    hours.mul_round(rate, 2)? == amount
                } else {
                    false
                };
                Ok(UnpaidProject {
                    project_id,
                    project_name,
                    hours,
                    amount,
                    show_rate,
                    rate,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let total_h = acc.hours.round_to(2)?;
        let total_a = acc.amount.round_to(2)?;
        total_hours = total_hours.add(total_h)?;
        total_amount = total_amount.add(total_a)?;
        client_data.push(UnpaidClient {
            client_id: acc.client_id,
            client_name: acc.client_name,
            total_hours: total_h,
            billable_hours: total_h,
            estimated_amount: total_a,
            projects,
            entries: acc.entries,
        });
    }
    client_data.sort_by(|a, b| {
        b.total_hours
            .raw()
            .cmp(&a.total_hours.raw())
            .then_with(|| a.client_name.cmp(&b.client_name))
    });
    let count = client_data.len() as i64;
    Ok(UnpaidReport {
        start_date: f.start,
        end_date: f.end,
        client_data,
        summary: UnpaidSummary {
            total_unpaid_hours: total_hours.round_to(2)?,
            total_estimated_amount: total_amount.round_to(2)?,
            clients_count: count,
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Estimates vs actuals
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct EstimateProject {
    pub project_id: i64,
    pub project_name: String,
    pub estimated_hours: Option<Dec4>,
    pub actual_hours: Dec4,
    pub variance_hours: Option<Dec4>,
    pub task_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EstimateTask {
    pub task_id: i64,
    pub task_name: String,
    pub project_id: i64,
    pub estimated_hours: Option<Dec4>,
    pub actual_hours: Dec4,
    pub variance_hours: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EstimatesReport {
    pub projects: Vec<EstimateProject>,
    pub tasks: Vec<EstimateTask>,
}

pub fn estimates_vs_actuals(
    r: &Reader,
    user: &User,
    project_id: Option<i64>,
) -> Result<EstimatesReport> {
    let scope = user.scope(r)?;
    let mut cond = String::from("1=1");
    if project_id.is_some() {
        cond = "project_id = ?".into();
    }
    if !user.is_admin {
        let allowed = scope.projects("project_id");
        cond = format!("({cond}) AND {allowed}");
    }
    let mut values = Vec::new();
    if let Some(id) = project_id {
        values.push(Sql::Integer(id));
    }
    let sql_tasks = format!(
        "SELECT id, name, project_id, estimated_hours FROM tasks WHERE {cond} ORDER BY project_id, name"
    );
    let mut q = r.prepare(&sql_tasks)?;
    let tasks = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
                x.get::<_, Option<Dec4>>(3)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut actual: HashMap<i64, i64> = HashMap::new();
    if !tasks.is_empty() {
        let ids: Vec<String> = tasks.iter().map(|t| t.0.to_string()).collect();
        let mut q = r.prepare(&format!(
            "SELECT task_id, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE end_time IS NOT NULL AND task_id IN ({}) GROUP BY task_id",
            ids.join(",")
        ))?;
        for row in q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?)))? {
            let (tid, seconds) = row?;
            actual.insert(tid, seconds);
        }
    }
    let mut task_rows = Vec::new();
    for (task_id, task_name, pid, estimated) in &tasks {
        let seconds = *actual.get(task_id).unwrap_or(&0);
        let actual_hours = rules::hours(seconds)?;
        let variance = match estimated {
            Some(e) => Some(actual_hours.sub(*e)?.round_to(2)?),
            None => None,
        };
        task_rows.push(EstimateTask {
            task_id: *task_id,
            task_name: task_name.clone(),
            project_id: *pid,
            estimated_hours: *estimated,
            actual_hours,
            variance_hours: variance,
        });
    }
    let project_cond = if project_id.is_some() {
        if user.is_admin {
            "id = ?".to_owned()
        } else {
            format!("id = ? AND {}", scope.projects("id"))
        }
    } else if user.is_admin {
        "1=1".to_owned()
    } else {
        scope.projects("id")
    };
    let sql_projects = format!(
        "SELECT id, name, estimated_hours FROM projects WHERE status <> 'cancelled' AND {project_cond} ORDER BY name"
    );
    let mut q = r.prepare(&sql_projects)?;
    let projects = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, Option<Dec4>>(2)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut project_rows = Vec::new();
    for (pid, name, estimated) in projects {
        let rows: Vec<&EstimateTask> = task_rows.iter().filter(|t| t.project_id == pid).collect();
        let task_estimate: Dec4 = rows
            .iter()
            .filter_map(|t| t.estimated_hours)
            .try_fold(Dec4::ZERO, |a, b| a.add(b))?;
        let task_actual: Dec4 = rows
            .iter()
            .try_fold(Dec4::ZERO, |a, b| a.add(b.actual_hours))?;
        let effective = estimated.or(if task_estimate > Dec4::ZERO {
            Some(task_estimate.round_to(2)?)
        } else {
            None
        });
        let variance = match effective {
            Some(e) => Some(task_actual.sub(e)?.round_to(2)?),
            None => None,
        };
        project_rows.push(EstimateProject {
            project_id: pid,
            project_name: name,
            estimated_hours: effective,
            actual_hours: task_actual.round_to(2)?,
            variance_hours: variance,
            task_count: rows.len() as i64,
        });
    }
    project_rows.sort_by(|a, b| {
        a.project_name
            .to_lowercase()
            .cmp(&b.project_name.to_lowercase())
    });
    task_rows.sort_by(|a, b| {
        a.project_id
            .cmp(&b.project_id)
            .then_with(|| a.task_name.to_lowercase().cmp(&b.task_name.to_lowercase()))
    });
    Ok(EstimatesReport {
        projects: project_rows,
        tasks: task_rows,
    })
}

// ---------------------------------------------------------------------------------------------
// Missing hours
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct MissingHoursRow {
    pub user_id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub standard_hours_per_day: Dec4,
    pub weekdays: i64,
    pub expected_hours: Dec4,
    pub logged_hours: Dec4,
    pub missing_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MissingHoursReport {
    pub start_date: Date,
    pub end_date: Date,
    pub weekdays: i64,
    pub users: Vec<MissingHoursRow>,
}

pub fn missing_hours(
    r: &Reader,
    start: Date,
    end: Date,
    only_missing: bool,
) -> Result<MissingHoursReport> {
    if end < start {
        return Err(Error::field(
            "end_date",
            "The end date must be on or after the start date.",
        ));
    }
    let mut weekdays = 0i64;
    let mut cursor = start;
    while cursor <= end {
        if !cursor.is_weekend() {
            weekdays += 1;
        }
        cursor = cursor.add_days(1);
    }
    let mut q = r.prepare(
        "SELECT id, username, full_name, standard_hours_per_day FROM users WHERE is_active = 1 ORDER BY username",
    )?;
    let people = q
        .query_map([], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, Option<String>>(2)?,
                x.get::<_, Dec4>(3)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut rows = Vec::new();
    for (user_id, username, full_name, standard) in people {
        let days = Dec4::from_int(weekdays)?;
        let expected = standard.mul_round(days, 2)?;
        let seconds: i64 = r.query_row(
            "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3",
            params![user_id, start, end],
            |x| x.get(0),
        )?;
        let logged = rules::hours(seconds)?;
        let missing = expected.sub(logged)?.max(Dec4::ZERO).round_to(2)?;
        if only_missing && missing <= Dec4::ZERO {
            continue;
        }
        rows.push(MissingHoursRow {
            user_id,
            username,
            full_name,
            standard_hours_per_day: standard,
            weekdays,
            expected_hours: expected,
            logged_hours: logged,
            missing_hours: missing,
        });
    }
    Ok(MissingHoursReport {
        start_date: start,
        end_date: end,
        weekdays,
        users: rows,
    })
}

// ---------------------------------------------------------------------------------------------
// Old unbilled report (/api/v1/reports/unbilled)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnbilledProject {
    pub project_id: Option<i64>,
    pub project_name: String,
    pub client_id: Option<i64>,
    pub entry_count: i64,
    pub hours: Dec4,
    pub hourly_rate: Dec4,
    pub amount: Dec4,
    pub entry_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnbilledReport {
    pub projects: Vec<UnbilledProject>,
    pub total_hours: Dec4,
    pub total_amount: Dec4,
    pub currency: String,
    pub pending_approval_entry_ids: Vec<i64>,
    pub warning: Option<String>,
}

pub fn unbilled_report(r: &Reader, f: &store::UninvoicedFilters) -> Result<UnbilledReport> {
    let report = store::uninvoiced(r, f)?;
    Ok(UnbilledReport {
        projects: report
            .projects
            .into_iter()
            .map(|p| UnbilledProject {
                project_id: p.project_id,
                project_name: p.project_name,
                client_id: p.client_id,
                entry_count: p.entry_count,
                hours: p.hours,
                hourly_rate: p.hourly_rate,
                amount: p.amount,
                entry_ids: p.entry_ids,
            })
            .collect(),
        total_hours: report.total_hours,
        total_amount: report.total_amount,
        currency: report.currency,
        pending_approval_entry_ids: report.pending_approval_entry_ids,
        warning: report.warning,
    })
}

// ---------------------------------------------------------------------------------------------
// Saved views
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct SavedView {
    pub id: i64,
    pub name: String,
    pub owner_id: i64,
    pub scope: String,
    pub report: String,
    pub filters: BTreeMap<String, String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct SavedViewInput {
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<i64>,
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub scope: Option<String>,
    pub report: String,
    #[serde(default)]
    pub filters: BTreeMap<String, String>,
}

const VIEW_SCOPES: [&str; 3] = ["private", "team", "public"];

fn parse_view(row: &twb_core::rusqlite::Row<'_>) -> twb_core::rusqlite::Result<SavedView> {
    let config_json: String = row.get(4)?;
    let config: serde_json::Value =
        serde_json::from_str(&config_json).unwrap_or_else(|_| serde_json::json!({}));
    let report = config
        .get("report")
        .or_else(|| config.get("report_type"))
        .and_then(|v| v.as_str())
        .unwrap_or("custom")
        .to_owned();
    let mut filters = BTreeMap::new();
    if let Some(map) = config.get("filters").and_then(|v| v.as_object()) {
        for (k, v) in map {
            let text = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Null => continue,
                other => other.to_string(),
            };
            filters.insert(k.clone(), text);
        }
    }
    Ok(SavedView {
        id: row.get(0)?,
        name: row.get(1)?,
        owner_id: row.get(2)?,
        scope: row.get(3)?,
        report,
        filters,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

const VIEW_COLUMNS: &str = "id, name, owner_id, scope, config_json, created_at, updated_at";

pub fn list_views(r: &Reader, user: &User, report: Option<&str>) -> Result<Vec<SavedView>> {
    let mut q = r.prepare(&format!(
        "SELECT {VIEW_COLUMNS} FROM saved_report_views
         WHERE owner_id = ?1 OR scope IN ('team', 'public') ORDER BY updated_at DESC, id DESC"
    ))?;
    let rows = q
        .query_map([user.id], parse_view)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(match report.filter(|r| !r.trim().is_empty()) {
        Some(name) => rows
            .into_iter()
            .filter(|v| v.report == name.trim())
            .collect(),
        None => rows,
    })
}

pub fn get_view(r: &Reader, user: &User, id: i64) -> Result<SavedView> {
    let view = r
        .query_row(
            &format!("SELECT {VIEW_COLUMNS} FROM saved_report_views WHERE id = ?1"),
            [id],
            parse_view,
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Report view not found"))?;
    if view.owner_id != user.id && view.scope == "private" && !user.is_admin {
        return Err(Error::not_found("Report view not found"));
    }
    Ok(view)
}

pub fn save_view(tx: &Tx, user: &User, input: &SavedViewInput) -> Result<SavedView> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Report name is required"));
    }
    let scope = input.scope.as_deref().unwrap_or("private").trim();
    if !VIEW_SCOPES.contains(&scope) {
        return Err(Error::field("scope", "Choose private, team or public."));
    }
    let report = input.report.trim();
    if report.is_empty() {
        return Err(Error::field("report", "Choose the report of this view."));
    }
    let config = serde_json::json!({"report": report, "filters": input.filters});
    let config_json = serde_json::to_string(&config)?;
    let now = tx.now();
    let existing = match input.id {
        Some(id) => Some(get_view(tx, user, id)?),
        None => tx
            .query_row(
                &format!("SELECT {VIEW_COLUMNS} FROM saved_report_views WHERE owner_id = ?1 AND name = ?2"),
                params![user.id, name],
                parse_view,
            )
            .optional()?,
    };
    let id = match existing {
        Some(old) => {
            if old.owner_id != user.id && old.scope == "private" && !user.is_admin {
                return Err(Error::forbidden());
            }
            tx.execute(
                "UPDATE saved_report_views SET name = ?1, scope = ?2, config_json = ?3, updated_at = ?4 WHERE id = ?5",
                params![name, scope, config_json, now, old.id],
            )?;
            tx.log(
                Change::updated("saved_report_view", old.id, name)
                    .before(&old)
                    .after(
                        &serde_json::json!({"name": name, "scope": scope, "config_json": config}),
                    ),
            )?;
            old.id
        }
        None => {
            tx.execute(
                "INSERT INTO saved_report_views (name, owner_id, scope, config_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![name, user.id, scope, config_json, now],
            )?;
            let id = tx.last_insert_rowid();
            tx.log(
                Change::created("saved_report_view", id, name)
                    .after(&serde_json::json!({"name": name, "scope": scope, "report": report})),
            )?;
            id
        }
    };
    get_view(tx, user, id)
}

pub fn delete_view(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let view = tx
        .query_row(
            &format!("SELECT {VIEW_COLUMNS} FROM saved_report_views WHERE id = ?1"),
            [id],
            parse_view,
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Report view not found"))?;
    if view.owner_id != user.id && !user.is_admin {
        if view.scope == "private" {
            return Err(Error::not_found("Report view not found"));
        }
        return Err(Error::forbidden());
    }
    let used: i64 = tx.query_row(
        "SELECT count(*) FROM report_email_schedules WHERE saved_view_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if used > 0 {
        return Err(Error::conflict(format!(
            "Cannot delete report view: it is used in {used} scheduled report(s)."
        )));
    }
    tx.execute(
        "DELETE FROM shared_report_links WHERE saved_view_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM saved_report_views WHERE id = ?1", [id])?;
    tx.log(Change::deleted("saved_report_view", id, &view.name).before(&view))?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ShareLinkView {
    pub token: String,
    pub saved_view_id: i64,
    pub report_name: Option<String>,
    pub created_by_id: i64,
    pub expires_at: Option<Instant>,
    pub requires_password: bool,
    pub view_count: i64,
    pub last_accessed_at: Option<Instant>,
    pub is_active: bool,
    pub created_at: Instant,
    pub url: String,
}

fn parse_link(row: &twb_core::rusqlite::Row<'_>) -> twb_core::rusqlite::Result<rules::SharedLink> {
    Ok(rules::SharedLink {
        id: row.get(0)?,
        token: row.get(1)?,
        saved_view_id: row.get(2)?,
        report_name: row.get(3)?,
        report_config_snapshot: row.get(4)?,
        created_by_id: row.get(5)?,
        expires_at: row.get(6)?,
        password_hash: row.get(7)?,
        view_count: row.get(8)?,
        last_accessed_at: row.get(9)?,
        is_active: row.get(10)?,
        created_at: row.get(11)?,
    })
}

const LINK_COLUMNS: &str =
    "id, token, saved_view_id, report_name, report_config_snapshot, created_by_id,
    expires_at, password_hash, view_count, last_accessed_at, is_active, created_at";

/// Create a public share link for a saved report view (old `/api/v1/reports/saved/{id}/share`).
pub fn create_share_link(
    tx: &Tx,
    user: &User,
    view_id: i64,
    expiry: Option<&str>,
    password: Option<&str>,
    base_url: Option<&str>,
) -> Result<ShareLinkView> {
    let view = get_view(tx, user, view_id)?;
    if view.owner_id != user.id && !user.is_admin {
        return Err(Error::forbidden());
    }
    let days = rules::expiry_days(expiry)?;
    let now = tx.now();
    let expires_at = days.map(|d| now.add_seconds(d * 86_400));
    let password_hash = rules::password_hash(password)?;
    let snapshot = tx.query_row(
        "SELECT config_json FROM saved_report_views WHERE id = ?1",
        [view_id],
        |x| x.get::<_, String>(0),
    )?;
    let mut token = String::new();
    for _ in 0..5 {
        let candidate: String = auth::random_token().chars().take(32).collect();
        let exists: i64 = tx.query_row(
            "SELECT count(*) FROM shared_report_links WHERE token = ?1",
            [&candidate],
            |x| x.get(0),
        )?;
        if exists == 0 {
            token = candidate;
            break;
        }
    }
    if token.is_empty() {
        return Err(Error::internal("could not make a share token"));
    }
    tx.execute(
        "INSERT INTO shared_report_links (token, saved_view_id, report_name, report_config_snapshot,
             created_by_id, expires_at, password_hash, view_count, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 1, ?8, ?8)",
        params![token, view_id, view.name, snapshot, user.id, expires_at, password_hash, now],
    )?;
    let id = tx.last_insert_rowid();
    let link = tx.query_row(
        &format!("SELECT {LINK_COLUMNS} FROM shared_report_links WHERE id = ?1"),
        [id],
        parse_link,
    )?;
    tx.log(
        Change::created("shared_report_link", id, &link.token).after(&link_view(&link, base_url)),
    )?;
    Ok(link_view(&link, base_url))
}

fn public_url(base_url: Option<&str>, token: &str) -> String {
    let base = base_url.unwrap_or("").trim().trim_end_matches('/');
    if base.is_empty() {
        format!("/reports/shared/{token}")
    } else {
        format!("{base}/reports/shared/{token}")
    }
}

fn link_view(link: &rules::SharedLink, base_url: Option<&str>) -> ShareLinkView {
    ShareLinkView {
        token: link.token.clone(),
        saved_view_id: link.saved_view_id,
        report_name: link.report_name.clone(),
        created_by_id: link.created_by_id,
        expires_at: link.expires_at,
        requires_password: link.requires_password(),
        view_count: link.view_count,
        last_accessed_at: link.last_accessed_at,
        is_active: link.is_active,
        created_at: link.created_at,
        url: public_url(base_url, &link.token),
    }
}

/// Revoke a share link (old `/api/v1/reports/saved/{id}/share/{token}`).
pub fn revoke_share_link(tx: &Tx, user: &User, view_id: i64, token: &str) -> Result<()> {
    let view = get_view(tx, user, view_id)?;
    if view.owner_id != user.id && !user.is_admin {
        return Err(Error::forbidden());
    }
    let link = tx
        .query_row(
            &format!("SELECT {LINK_COLUMNS} FROM shared_report_links WHERE saved_view_id = ?1 AND token = ?2"),
            params![view_id, token],
            parse_link,
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Share link not found"))?;
    let now = tx.now();
    tx.execute(
        "UPDATE shared_report_links SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![now, link.id],
    )?;
    tx.log(
        Change::updated("shared_report_link", link.id, &link.token)
            .before(&link_view(&link, None))
            .after(&serde_json::json!({"is_active": false})),
    )?;
    Ok(())
}

/// Active share links of a view (old `list_active_links_for_view`).
pub fn list_active_links(r: &Reader, view_id: i64) -> Result<Vec<rules::SharedLink>> {
    let mut q = r.prepare(&format!(
        "SELECT {LINK_COLUMNS} FROM shared_report_links WHERE saved_view_id = ?1 AND is_active = 1 ORDER BY created_at DESC"
    ))?;
    let rows = q
        .query_map([view_id], parse_link)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// The link of a token, for the public view (old `resolve_token`).
pub fn resolve_token(r: &Reader, token: &str) -> Result<Option<rules::SharedLink>> {
    Ok(r.query_row(
        &format!("SELECT {LINK_COLUMNS} FROM shared_report_links WHERE token = ?1"),
        [token],
        parse_link,
    )
    .optional()?)
}

/// Count one look at a shared report link (old `record_access`).
pub fn record_link_access(tx: &Tx, link: &mut rules::SharedLink) -> Result<()> {
    link.record_access(tx.now());
    tx.execute(
        "UPDATE shared_report_links SET view_count = ?1, last_accessed_at = ?2, updated_at = ?2 WHERE id = ?3",
        params![link.view_count, link.last_accessed_at, link.id],
    )?;
    Ok(())
}
