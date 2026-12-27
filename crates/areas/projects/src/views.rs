//! What a project page, its health, its burn-down and its dashboard show.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::{Date, Dec4, Instant, Reader, Result, User};

use crate::extras::{self, Attachment, Milestone};
use crate::store::{self, Project};
use twb_prices::fees::Fee;
use twb_prices::lines::RateOverride;
use twb_prices::projectcosts::{self as price_costs, ProjectCost, Which};

#[derive(Debug, Clone, Serialize, TS)]
pub struct Pagination {
    pub page: u32,
    pub per_page: u32,
    pub total: i64,
    pub pages: i64,
    pub has_next: bool,
    pub has_prev: bool,
    pub next_page: Option<u32>,
    pub prev_page: Option<u32>,
}

impl Pagination {
    pub fn of(page: u32, per_page: u32, total: i64) -> Pagination {
        let pages = if per_page == 0 {
            0
        } else {
            (total + i64::from(per_page) - 1) / i64::from(per_page)
        };
        let page_i = i64::from(page);
        Pagination {
            page,
            per_page,
            total,
            pages,
            has_next: page_i < pages,
            has_prev: page > 1,
            next_page: (page_i < pages).then_some(page + 1),
            prev_page: (page > 1).then_some(page - 1),
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeEntryRow {
    pub id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub user_id: i64,
    pub user_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: i64,
    pub notes: Option<String>,
    pub billable: bool,
    pub billable_rate: Option<Dec4>,
    pub invoice_number: Option<String>,
    pub paid: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub estimated_hours: Option<Dec4>,
    pub hourly_rate: Option<Dec4>,
    pub due_date: Option<Date>,
    pub created_at: Instant,
    pub assignee_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CommentRow {
    pub id: i64,
    pub content: String,
    pub user_id: Option<i64>,
    pub user_name: Option<String>,
    pub is_internal: bool,
    pub is_client_comment: bool,
    pub parent_id: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserTotal {
    pub user_id: i64,
    pub name: String,
    pub total_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectDetail {
    pub project: Project,
    pub entries: Vec<TimeEntryRow>,
    pub time_entries_pagination: Pagination,
    pub tasks: Vec<TaskRow>,
    pub comments: Vec<CommentRow>,
    pub recent_costs: Vec<ProjectCost>,
    pub total_costs_count: i64,
    pub user_totals: Vec<UserTotal>,
    pub fees: Vec<Fee>,
    pub fees_total: Dec4,
    pub goods_total: Dec4,
    pub goods_billable_total: Dec4,
    pub goods_count: i64,
    pub attachments: Vec<Attachment>,
    pub milestones: Vec<Milestone>,
    pub rate_overrides: Vec<RateOverride>,
}

pub fn entries_of_project(
    r: &Reader,
    project_id: i64,
    page: u32,
    per_page: u32,
) -> Result<(Vec<TimeEntryRow>, Pagination)> {
    let per_page = per_page.clamp(1, 100);
    let total: i64 = r.query_row(
        "SELECT count(*) FROM time_entries WHERE project_id = ?1 AND end_time IS NOT NULL",
        [project_id],
        |x| x.get(0),
    )?;
    let offset = i64::from(page.max(1) - 1) * i64::from(per_page);
    let mut q = r.prepare(
        "SELECT t.id, t.project_id, p.name, t.user_id,
                coalesce(nullif(trim(u.full_name), ''), u.username), t.task_id, k.name, t.work_date,
                t.start_time, t.end_time, coalesce(t.duration_seconds, 0), t.notes, t.billable,
                t.billable_rate, t.invoice_number, t.paid, t.source
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL
         ORDER BY t.start_time DESC, t.id DESC LIMIT ?2 OFFSET ?3",
    )?;
    let rows = q.query_map(params![project_id, per_page, offset], |x| {
        Ok(TimeEntryRow {
            id: x.get(0)?,
            project_id: x.get(1)?,
            project_name: x.get(2)?,
            user_id: x.get(3)?,
            user_name: x.get(4)?,
            task_id: x.get(5)?,
            task_name: x.get(6)?,
            work_date: x.get(7)?,
            start_time: x.get(8)?,
            end_time: x.get(9)?,
            duration_seconds: x.get(10)?,
            notes: x.get(11)?,
            billable: x.get(12)?,
            billable_rate: x.get(13)?,
            invoice_number: x.get(14)?,
            paid: x.get(15)?,
            source: x.get(16)?,
        })
    })?;
    let entries = rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok((entries, Pagination::of(page.max(1), per_page, total)))
}

pub fn tasks_of_project(r: &Reader, project_id: i64) -> Result<Vec<TaskRow>> {
    let mut q = r.prepare(
        "SELECT id, name, description, status, priority, estimated_hours, hourly_rate, due_date, created_at
         FROM tasks WHERE project_id = ?1
         ORDER BY (due_date IS NULL) ASC, due_date ASC, created_at ASC, id ASC",
    )?;
    let base = q
        .query_map([project_id], |x| {
            Ok(TaskRow {
                id: x.get(0)?,
                name: x.get(1)?,
                description: x.get(2)?,
                status: x.get(3)?,
                priority: x.get(4)?,
                estimated_hours: x.get(5)?,
                hourly_rate: x.get(6)?,
                due_date: x.get(7)?,
                created_at: x.get(8)?,
                assignee_ids: Vec::new(),
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut out = Vec::with_capacity(base.len());
    let mut aq =
        r.prepare("SELECT user_id FROM task_assignees WHERE task_id = ?1 ORDER BY user_id")?;
    for mut task in base {
        task.assignee_ids = aq
            .query_map([task.id], |x| x.get(0))?
            .collect::<twb_core::rusqlite::Result<Vec<i64>>>()?;
        out.push(task);
    }
    Ok(out)
}

pub fn comments_of_project(r: &Reader, project_id: i64) -> Result<Vec<CommentRow>> {
    let mut q = r.prepare(
        "SELECT c.id, c.content, c.user_id, coalesce(nullif(trim(u.full_name), ''), u.username),
                c.is_internal, c.is_client_comment, c.parent_id, c.created_at, c.updated_at
         FROM comments c LEFT JOIN users u ON u.id = c.user_id
         WHERE c.project_id = ?1 ORDER BY c.created_at ASC, c.id ASC",
    )?;
    let rows = q.query_map([project_id], |x| {
        Ok(CommentRow {
            id: x.get(0)?,
            content: x.get(1)?,
            user_id: x.get(2)?,
            user_name: x.get(3)?,
            is_internal: x.get(4)?,
            is_client_comment: x.get(5)?,
            parent_id: x.get(6)?,
            created_at: x.get(7)?,
            updated_at: x.get(8)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn user_totals_of_project(r: &Reader, project_id: i64) -> Result<Vec<UserTotal>> {
    let mut q = r.prepare(
        "SELECT u.id, coalesce(nullif(trim(u.full_name), ''), u.username), coalesce(sum(t.duration_seconds), 0)
         FROM time_entries t JOIN users u ON u.id = t.user_id
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL
         GROUP BY u.id ORDER BY u.username",
    )?;
    let rows = q
        .query_map([project_id], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (user_id, name, seconds) in rows {
        out.push(UserTotal {
            user_id,
            name,
            total_hours: store::hours_of(seconds)?,
        });
    }
    Ok(out)
}

pub fn detail(
    r: &Reader,
    user: &User,
    project_id: i64,
    page: u32,
    per_page: u32,
) -> Result<ProjectDetail> {
    let raw = store::visible(r, user, project_id)?;
    let fixed = raw.is_fixed_fee;
    let project = store::project_view(r, raw, user)?;
    let (entries, time_entries_pagination) = entries_of_project(r, project_id, page, per_page)?;
    let tasks = tasks_of_project(r, project_id)?;
    let mut comments = comments_of_project(r, project_id)?;
    // A client portal user never sees internal staff comments.
    if user.client_portal_enabled && user.client_id.is_some() {
        comments.retain(|c| !c.is_internal || c.is_client_comment);
    }
    let costs = price_costs::of_project(r, project_id, &Which::default())?;
    let total_costs_count = costs.len() as i64;
    let recent_costs: Vec<ProjectCost> = costs.into_iter().take(5).collect();
    let user_totals = user_totals_of_project(r, project_id)?;
    let fees = if fixed {
        twb_prices::fees::of_project(r, project_id)?
    } else {
        Vec::new()
    };
    let fees_total = twb_prices::fees::total(&fees)?;
    let goods = twb_prices::goods::list(r, Some(project_id), None, false)?;
    let (goods_total, goods_billable_total) = twb_prices::goods::totals(&goods)?;
    let goods_count = goods.len() as i64;
    let attachments = extras::list_attachments(r, project_id)?;
    let milestones = extras::list_milestones(r, project_id, r.today()?)?;
    let rate_overrides =
        twb_prices::lines::lines(r, twb_prices::lines::List::Project, Some(project_id))?
            .into_iter()
            .map(RateOverride::of)
            .collect();
    Ok(ProjectDetail {
        project,
        entries,
        time_entries_pagination,
        tasks,
        comments,
        recent_costs,
        total_costs_count,
        user_totals,
        fees,
        fees_total,
        goods_total,
        goods_billable_total,
        goods_count,
        attachments,
        milestones,
        rate_overrides,
    })
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct HealthBudget {
    pub amount: Dec4,
    pub consumed: Dec4,
    pub burn_percent: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct HealthTasks {
    pub total: i64,
    pub done: i64,
    pub overdue: i64,
    pub completion_percent: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct HealthHours {
    pub tracked: Dec4,
    pub budget: Option<Dec4>,
    pub remaining: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct HealthMilestones {
    pub total: i64,
    pub upcoming: i64,
    pub missed: i64,
    pub completed: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct HealthContributor {
    pub id: i64,
    pub name: String,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OverdueTask {
    pub id: i64,
    pub name: String,
    pub due_date: Option<Date>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WeeklySpend {
    pub week: String,
    pub amount: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Health {
    pub status: String,
    pub budget: HealthBudget,
    pub tasks: HealthTasks,
    pub hours: HealthHours,
    pub milestones: HealthMilestones,
    pub contributors: Vec<HealthContributor>,
    pub overdue_tasks: Vec<OverdueTask>,
    pub weekly_spend: Vec<WeeklySpend>,
}

fn money_of_entries(
    r: &Reader,
    raw: &store::RawProject,
    budget: bool,
    filter: impl Fn(&Date) -> bool,
) -> Result<BTreeMap<String, Dec4>> {
    let places = twb_core::currency_decimals(&twb_prices::currency_for(
        r,
        Some(raw.id),
        Some(raw.client_id),
    )?);
    let mut by_day: BTreeMap<String, Dec4> = BTreeMap::new();
    for e in store::billable_entries(r, raw, budget)? {
        if !filter(&e.work_date) || !e.billable || e.duration_seconds <= 0 {
            continue;
        }
        let query = twb_prices::PriceQuery {
            user_id: e.user_id,
            project_id: Some(raw.id),
            client_id: e.client_id.or(Some(raw.client_id)),
            task_id: e.task_id,
            work_date: e.work_date,
        };
        let Some(rate) = twb_prices::entry_rate(r, e.billable_rate, &query)? else {
            continue;
        };
        let hours = store::hours_of(e.duration_seconds)?;
        let money = hours.mul_round(rate, places)?;
        let key = e.work_date.to_string();
        let old = by_day.get(&key).copied().unwrap_or(Dec4::ZERO);
        by_day.insert(key, old.add(money)?);
    }
    Ok(by_day)
}

pub fn health(r: &Reader, user: &User, project_id: i64) -> Result<Health> {
    let raw = store::visible(r, user, project_id)?;
    let project = store::project_view(r, raw.clone(), user)?;
    let today = r.today()?;

    let mut tasks =
        r.prepare("SELECT id, name, status, due_date FROM tasks WHERE project_id = ?1")?;
    let task_rows = tasks
        .query_map([project_id], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, String>(2)?,
                x.get::<_, Option<Date>>(3)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let total_tasks = task_rows.len() as i64;
    let done_tasks = task_rows.iter().filter(|t| t.2 == "done").count() as i64;
    let overdue: Vec<OverdueTask> = task_rows
        .iter()
        .filter(|t| t.3.is_some_and(|d| today > d) && t.2 != "done" && t.2 != "cancelled")
        .map(|t| OverdueTask {
            id: t.0,
            name: t.1.clone(),
            due_date: t.3,
        })
        .collect();
    let completion_percent = if total_tasks > 0 {
        Dec4::from_int(done_tasks)?.percent_of(Dec4::from_int(total_tasks)?, 1)?
    } else {
        Dec4::ZERO
    };

    let hours_tracked = project.total_hours;
    let hours_budget = raw.estimated_hours.unwrap_or(Dec4::ZERO);
    let hours_remaining = if hours_budget.is_zero() {
        None
    } else {
        Some(hours_budget.sub(hours_tracked)?.round_to(2)?)
    };

    let time_cost = store::billable_money(r, &raw, true)?;
    let extra_costs = project.total_costs;
    let (expenses_sum,): (Dec4,) = r.query_row(
        "SELECT coalesce(sum(amount + coalesce(tax_amount, 0)), 0) FROM expenses WHERE project_id = ?1",
        [project_id],
        |x| Ok((x.get(0)?,)),
    )?;
    let consumed = time_cost.add(extra_costs)?.add(expenses_sum)?.round_to(2)?;
    let budget = raw.budget_amount.unwrap_or(Dec4::ZERO);
    let burn_percent = if budget.is_zero() {
        Dec4::ZERO
    } else {
        consumed.percent_of(budget, 1)?
    };

    let milestones = extras::list_milestones(r, project_id, today)?;
    let upcoming = milestones
        .iter()
        .filter(|m| matches!(m.status.as_str(), "upcoming" | "in_progress") && !m.is_overdue)
        .count() as i64;
    let missed = milestones
        .iter()
        .filter(|m| m.status == "missed" || m.is_overdue)
        .count() as i64;
    let completed_ms = milestones
        .iter()
        .filter(|m| m.status == "completed")
        .count() as i64;

    let month_start = Date::new(today.year(), today.month(), 1)?;
    let mut cq = r.prepare(
        "SELECT u.id, coalesce(nullif(trim(u.full_name), ''), u.username), coalesce(sum(t.duration_seconds), 0)
         FROM time_entries t JOIN users u ON u.id = t.user_id
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL AND t.work_date >= ?2
         GROUP BY u.id ORDER BY sum(t.duration_seconds) DESC LIMIT 5",
    )?;
    let contributors = cq
        .query_map(params![project_id, month_start], |x| {
            let seconds: i64 = x.get(2)?;
            Ok(HealthContributor {
                id: x.get(0)?,
                name: x.get(1)?,
                hours: store::hours_of(seconds).unwrap_or(Dec4::ZERO),
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;

    let start = today.add_days(-84);
    let by_day = money_of_entries(r, &raw, true, |d| *d >= start)?;
    let mut weeks: BTreeMap<String, Dec4> = BTreeMap::new();
    for (day_text, money) in by_day {
        if let Ok(day) = Date::parse(&day_text) {
            let key = day.format("%G-W%V");
            let old = weeks.get(&key).copied().unwrap_or(Dec4::ZERO);
            weeks.insert(key, old.add(money)?);
        }
    }
    let places = twb_core::currency_decimals(&twb_prices::currency_for(
        r,
        Some(raw.id),
        Some(raw.client_id),
    )?);
    let mut weekly_spend = Vec::with_capacity(weeks.len());
    for (week, amount) in weeks {
        weekly_spend.push(WeeklySpend {
            week,
            amount: amount.round_to(places)?,
        });
    }

    let threshold = raw.budget_threshold_percent;
    let status = if !budget.is_zero() && burn_percent >= Dec4::from_int(100)? {
        "red"
    } else if !overdue.is_empty()
        || missed > 0
        || (!budget.is_zero() && burn_percent >= Dec4::from_int(threshold)?)
    {
        "amber"
    } else {
        "green"
    };
    Ok(Health {
        status: status.to_owned(),
        budget: HealthBudget {
            amount: budget,
            consumed,
            burn_percent,
        },
        tasks: HealthTasks {
            total: total_tasks,
            done: done_tasks,
            overdue: overdue.len() as i64,
            completion_percent,
        },
        hours: HealthHours {
            tracked: hours_tracked,
            budget: if hours_budget.is_zero() {
                None
            } else {
                Some(hours_budget)
            },
            remaining: hours_remaining,
        },
        milestones: HealthMilestones {
            total: milestones.len() as i64,
            upcoming,
            missed,
            completed: completed_ms,
        },
        contributors,
        overdue_tasks: overdue.into_iter().take(20).collect(),
        weekly_spend,
    })
}

// ---------------------------------------------------------------------------
// Burn-down
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Burndown {
    pub labels: Vec<Date>,
    pub actual_cumulative: Vec<Dec4>,
    pub estimated: Vec<Dec4>,
    pub estimated_hours: Dec4,
}

pub fn burndown(r: &Reader, user: &User, project_id: i64) -> Result<Burndown> {
    let raw = store::visible(r, user, project_id)?;
    let today = r.today()?;
    let start = today.add_days(-29);
    let mut q = r.prepare(
        "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE project_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3
         GROUP BY work_date",
    )?;
    let mut by_day: BTreeMap<Date, i64> = BTreeMap::new();
    for row in q.query_map(params![project_id, start, today], |x| {
        Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (d, s) = row?;
        by_day.insert(d, s);
    }
    let estimated_hours = raw.estimated_hours.unwrap_or(Dec4::ZERO);
    let mut labels = Vec::new();
    let mut actual_cumulative = Vec::new();
    let mut estimated = Vec::new();
    let mut running = 0i64;
    for i in 0..30 {
        let day = start.add_days(i);
        labels.push(day);
        running += by_day.get(&day).copied().unwrap_or(0);
        actual_cumulative.push(store::hours_of(running)?);
        estimated.push(estimated_hours);
    }
    Ok(Burndown {
        labels,
        actual_cumulative,
        estimated,
        estimated_hours,
    })
}

// ---------------------------------------------------------------------------
// Dashboard (old project_dashboard page)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct BudgetData {
    pub budget_amount: Dec4,
    pub consumed_amount: Dec4,
    pub remaining_amount: Dec4,
    pub percentage: Dec4,
    pub threshold_exceeded: bool,
    pub estimated_hours: Dec4,
    pub actual_hours: Dec4,
    pub remaining_hours: Dec4,
    pub hours_percentage: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskStats {
    pub total: i64,
    pub by_status: BTreeMap<String, i64>,
    pub completed: i64,
    pub in_progress: i64,
    pub todo: i64,
    pub completion_rate: Dec4,
    pub overdue: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TeamContribution {
    pub user_id: i64,
    pub username: String,
    pub total_hours: Dec4,
    pub entry_count: i64,
    pub task_count: i64,
    pub percentage: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimelineDay {
    pub date: Date,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CostCategory {
    pub category: String,
    pub total_amount: Dec4,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CostData {
    pub total_costs: Dec4,
    pub billable_costs: Dec4,
    pub by_category: Vec<CostCategory>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ActivityRow {
    pub id: i64,
    pub action: String,
    pub description: Option<String>,
    pub user_name: Option<String>,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Dashboard {
    pub project: Project,
    pub period: String,
    pub budget_data: BudgetData,
    pub task_stats: TaskStats,
    pub team_contributions: Vec<TeamContribution>,
    pub timeline_data: Vec<TimelineDay>,
    pub cost_data: CostData,
    pub recent_activities: Vec<ActivityRow>,
}

pub fn dashboard(r: &Reader, user: &User, project_id: i64, period: &str) -> Result<Dashboard> {
    let raw = store::visible(r, user, project_id)?;
    let project = store::project_view(r, raw.clone(), user)?;
    let today = r.today()?;
    let period = match period {
        "week" | "month" | "3months" | "year" => period,
        _ => "all",
    };
    let cutoff = match period {
        "week" => Some(today.add_days(-7)),
        "month" => Some(today.add_days(-30)),
        "3months" => Some(today.add_days(-90)),
        "year" => Some(today.add_days(-365)),
        _ => None,
    };

    let budget = raw.budget_amount.unwrap_or(Dec4::ZERO);
    let consumed = project.budget_consumed_amount;
    let estimated = raw.estimated_hours.unwrap_or(Dec4::ZERO);
    let actual = project.total_hours;
    let budget_data = BudgetData {
        budget_amount: budget,
        consumed_amount: consumed,
        remaining_amount: budget.sub(consumed)?,
        percentage: if budget.is_zero() {
            Dec4::ZERO
        } else {
            consumed.percent_of(budget, 1)?
        },
        threshold_exceeded: project.budget_threshold_exceeded,
        estimated_hours: estimated,
        actual_hours: actual,
        remaining_hours: estimated.sub(actual)?,
        hours_percentage: if estimated.is_zero() {
            Dec4::ZERO
        } else {
            actual.percent_of(estimated, 1)?
        },
    };

    let mut tq = r.prepare("SELECT status, due_date FROM tasks WHERE project_id = ?1")?;
    let rows = tq
        .query_map([project_id], |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, Option<Date>>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut by_status = BTreeMap::new();
    let (mut completed, mut in_progress, mut todo, mut overdue) = (0i64, 0i64, 0i64, 0i64);
    for (status, due) in &rows {
        *by_status.entry(status.clone()).or_insert(0) += 1;
        match status.as_str() {
            "done" => completed += 1,
            "in_progress" => in_progress += 1,
            "todo" => todo += 1,
            _ => {}
        }
        if due.is_some_and(|d| today > d) && status != "done" && status != "cancelled" {
            overdue += 1;
        }
    }
    let total_tasks = rows.len() as i64;
    let completion_rate = if total_tasks > 0 {
        Dec4::from_int(completed)?.percent_of(Dec4::from_int(total_tasks)?, 1)?
    } else {
        Dec4::ZERO
    };

    let mut uq = r.prepare(
        "SELECT t.user_id, coalesce(nullif(trim(u.full_name), ''), u.username),
                coalesce(sum(t.duration_seconds), 0), count(*)
         FROM time_entries t JOIN users u ON u.id = t.user_id
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL AND (?2 IS NULL OR t.work_date >= ?2)
         GROUP BY t.user_id ORDER BY sum(t.duration_seconds) DESC",
    )?;
    let mut team_contributions = Vec::new();
    for row in uq.query_map(params![project_id, cutoff], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, i64>(3)?,
        ))
    })? {
        let (uid, username, seconds, count) = row?;
        let hours = store::hours_of(seconds)?;
        let task_count: i64 = r.query_row(
            "SELECT count(*) FROM tasks t JOIN task_assignees a ON a.task_id = t.id
             WHERE t.project_id = ?1 AND a.user_id = ?2",
            params![project_id, uid],
            |x| x.get(0),
        )?;
        let percentage = if project.total_hours.is_zero() {
            Dec4::ZERO
        } else {
            hours.percent_of(project.total_hours, 1)?
        };
        team_contributions.push(TeamContribution {
            user_id: uid,
            username,
            total_hours: hours,
            entry_count: count,
            task_count,
            percentage,
        });
    }
    team_contributions.sort_by_key(|a| std::cmp::Reverse(a.total_hours));

    let mut timeline_data = Vec::new();
    if let Some(cutoff) = cutoff {
        let mut q = r.prepare(
            "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE project_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2
             GROUP BY work_date ORDER BY work_date",
        )?;
        for row in q.query_map(params![project_id, cutoff], |x| {
            Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
        })? {
            let (date, seconds) = row?;
            timeline_data.push(TimelineDay {
                date,
                hours: store::hours_of(seconds)?,
            });
        }
    }

    let mut cq = r.prepare(
        "SELECT coalesce(ec.name, pc.category), coalesce(sum(pc.amount), 0), count(*)
         FROM project_costs pc LEFT JOIN expense_categories ec ON ec.id = pc.category_id
         WHERE pc.project_id = ?1 AND (?2 IS NULL OR pc.cost_date >= ?2)
         GROUP BY coalesce(ec.name, pc.category) ORDER BY 2 DESC",
    )?;
    let by_category = cq
        .query_map(params![project_id, cutoff], |x| {
            Ok(CostCategory {
                category: x.get(0)?,
                total_amount: x.get(1)?,
                count: x.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let cost_data = CostData {
        total_costs: project.total_costs,
        billable_costs: project.total_billable_costs,
        by_category,
    };

    let mut aq = r.prepare(
        "SELECT a.id, a.action, a.description, coalesce(nullif(trim(u.full_name), ''), u.username), a.created_at
         FROM activities a LEFT JOIN users u ON u.id = a.user_id
         WHERE a.entity_type = 'project' AND a.entity_id = ?1
         ORDER BY a.created_at DESC, a.id DESC LIMIT 10",
    )?;
    let recent_activities = aq
        .query_map([project_id], |x| {
            Ok(ActivityRow {
                id: x.get(0)?,
                action: x.get(1)?,
                description: x.get(2)?,
                user_name: x.get(3)?,
                created_at: x.get(4)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;

    Ok(Dashboard {
        project,
        period: period.to_owned(),
        budget_data,
        task_stats: TaskStats {
            total: total_tasks,
            by_status,
            completed,
            in_progress,
            todo,
            completion_rate,
            overdue,
        },
        team_contributions,
        timeline_data,
        cost_data,
        recent_activities,
    })
}

/// Time entries of a project grouped by day, oldest first (old time-entries-overview page).
#[derive(Debug, Clone, Serialize, TS)]
pub struct DayGroup {
    pub date: Date,
    pub entries: Vec<TimeEntryRow>,
    pub total_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EntriesOverview {
    pub groups: Vec<DayGroup>,
    pub total_hours: Dec4,
    pub total_entries: i64,
}

pub fn entries_overview(
    r: &Reader,
    user: &User,
    project_id: i64,
    start_date: Option<Date>,
    end_date: Option<Date>,
) -> Result<EntriesOverview> {
    store::visible(r, user, project_id)?;
    let mut q = r.prepare(
        "SELECT t.id, t.project_id, p.name, t.user_id,
                coalesce(nullif(trim(u.full_name), ''), u.username), t.task_id, k.name, t.work_date,
                t.start_time, t.end_time, coalesce(t.duration_seconds, 0), t.notes, t.billable,
                t.billable_rate, t.invoice_number, t.paid, t.source
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL
           AND (?2 IS NULL OR t.work_date >= ?2) AND (?3 IS NULL OR t.work_date <= ?3)
         ORDER BY t.start_time ASC, t.id ASC",
    )?;
    let rows = q
        .query_map(params![project_id, start_date, end_date], |x| {
            Ok(TimeEntryRow {
                id: x.get(0)?,
                project_id: x.get(1)?,
                project_name: x.get(2)?,
                user_id: x.get(3)?,
                user_name: x.get(4)?,
                task_id: x.get(5)?,
                task_name: x.get(6)?,
                work_date: x.get(7)?,
                start_time: x.get(8)?,
                end_time: x.get(9)?,
                duration_seconds: x.get(10)?,
                notes: x.get(11)?,
                billable: x.get(12)?,
                billable_rate: x.get(13)?,
                invoice_number: x.get(14)?,
                paid: x.get(15)?,
                source: x.get(16)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut groups: Vec<DayGroup> = Vec::new();
    let mut total_seconds = 0i64;
    for entry in rows {
        total_seconds += entry.duration_seconds;
        match groups.last_mut() {
            Some(group) if group.date == entry.work_date => {
                group.total_hours = group
                    .total_hours
                    .add(store::hours_of(entry.duration_seconds)?)?;
                group.entries.push(entry);
            }
            _ => {
                let date = entry.work_date;
                let hours = store::hours_of(entry.duration_seconds)?;
                groups.push(DayGroup {
                    date,
                    entries: vec![entry],
                    total_hours: hours,
                });
            }
        }
    }
    Ok(EntriesOverview {
        total_entries: groups.iter().map(|g| g.entries.len() as i64).sum(),
        total_hours: store::hours_of(total_seconds)?,
        groups,
    })
}
