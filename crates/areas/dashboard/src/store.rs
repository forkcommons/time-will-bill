//! Reading the dashboard: statistics, sparklines, the value dashboard, the widget layout
//! preferences, top projects, the chart, recent entries, quick start, tasks, focus and overdue
//! bills. It writes only the person settings of the layout (the users columns, through settings).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, params, params_from_iter};
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, Tx, User, modules};

use crate::rules::{self, GridItem};

pub fn hours(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds.max(0))?.round_to(2)
}

fn hours_1(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds.max(0))?.round_to(1)
}

fn first_of_month(day: Date) -> Date {
    Date::new(day.year(), day.month(), 1).unwrap_or(day)
}

fn next_month(day: Date) -> Date {
    let (year, month) = if day.month() == 12 {
        (day.year() + 1, 1)
    } else {
        (day.year(), day.month() + 1)
    };
    Date::new(year, month, 1).unwrap_or(day)
}

/// The standard working hours per day of a person (`users.standard_hours_per_day`).
pub fn standard_hours_per_day(r: &Reader, user_id: i64) -> Result<Dec4> {
    let value: Option<Dec4> = r
        .query_row(
            "SELECT standard_hours_per_day FROM users WHERE id = ?1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    Ok(value.unwrap_or_else(|| Dec4::from_int(8).unwrap_or(Dec4::ZERO)))
}

fn is_module_on(r: &Reader, user: &User, id: &str) -> Result<bool> {
    let text: String = r.setting("disabled_module_ids")?;
    let disabled: BTreeSet<String> = serde_json::from_str(&text).unwrap_or_default();
    Ok(modules::is_enabled(
        id,
        &disabled,
        &modules::Who {
            is_admin: user.is_admin,
            is_super_admin: user.is_super_admin,
            hidden_by_role: &user.hidden_modules_by_role,
        },
    ))
}

// ---------------------------------------------------------------------------------------------
// Statistics and sparklines
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct DashboardStats {
    pub success: bool,
    pub today_hours: Dec4,
    pub week_hours: Dec4,
    pub month_hours: Dec4,
    pub standard_hours_per_day: Dec4,
    pub today_regular_hours: Dec4,
    pub today_overtime_hours: Dec4,
    pub week_regular_hours: Dec4,
    pub week_overtime_hours: Dec4,
    pub overtime_ytd_hours: Dec4,
}

pub fn stats(r: &Reader, user: &User) -> Result<DashboardStats> {
    let today = r.today_for(user)?;
    let week_start = today.week_start(user.week_start_day);
    let month_start = first_of_month(today);
    let month_end = next_month(today).add_days(-1);
    let hours_between = |from: Date, to: Date| -> Result<Dec4> {
        let seconds: i64 = r.query_row(
            "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3",
            params![user.id, from, to],
            |x| x.get(0),
        )?;
        hours(seconds)
    };
    let today_hours = hours_between(today, today)?;
    let week_hours = hours_between(week_start, week_start.add_days(6))?;
    let month_hours = hours_between(month_start, month_end)?;
    let today_ot = twb_timerules::store::calculate_period_overtime(r, user, today, today, None)?;
    let week_ot = twb_timerules::store::calculate_period_overtime(
        r,
        user,
        week_start,
        week_start.add_days(6),
        None,
    )?;
    let ytd = twb_timerules::store::overtime_ytd(r, user)?;
    Ok(DashboardStats {
        success: true,
        today_hours,
        week_hours,
        month_hours,
        standard_hours_per_day: standard_hours_per_day(r, user.id)?,
        today_regular_hours: today_ot.regular_hours,
        today_overtime_hours: today_ot.overtime_hours,
        week_regular_hours: week_ot.regular_hours,
        week_overtime_hours: week_ot.overtime_hours,
        overtime_ytd_hours: ytd.overtime_hours,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Sparklines {
    pub success: bool,
    pub today: Vec<Dec4>,
    pub week: Vec<Dec4>,
    pub month: Vec<Dec4>,
}

/// The last 7 days of hours, one decimal (old `/api/dashboard/sparklines`).
pub fn sparklines(r: &Reader, user: &User) -> Result<Sparklines> {
    let today = r.today_for(user)?;
    let start = today.add_days(-6);
    let mut by_day: BTreeMap<Date, i64> = BTreeMap::new();
    let mut q = r.prepare(
        "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3 GROUP BY work_date",
    )?;
    for row in q.query_map(params![user.id, start, today], |x| {
        Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (day, seconds) = row?;
        by_day.insert(day, seconds);
    }
    let mut values = Vec::new();
    for i in 0..7 {
        let day = start.add_days(i);
        values.push(hours_1(by_day.get(&day).copied().unwrap_or(0))?);
    }
    Ok(Sparklines {
        success: true,
        today: values.clone(),
        week: values.clone(),
        month: values,
    })
}

// ---------------------------------------------------------------------------------------------
// Value dashboard (old app/services/stats_service.py)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct DayHours {
    pub date: Date,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ValueDashboard {
    pub total_hours: Dec4,
    pub entries_count: i64,
    pub active_days: i64,
    pub avg_session_length: Dec4,
    pub most_productive_day: Option<String>,
    pub this_week_hours: Dec4,
    pub this_month_hours: Dec4,
    pub last_7_days: Vec<DayHours>,
    pub estimated_value_tracked: Option<Dec4>,
    pub estimated_value_currency: String,
}

const DOW_ENGLISH: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn value_dashboard(r: &Reader, user: &User) -> Result<ValueDashboard> {
    let today = r.today_for(user)?;
    let week_start = today.week_start(user.week_start_day);
    let month_start = first_of_month(today);
    let range_start = today.add_days(-6);
    let day_after_today = today.add_days(1);
    let (total_sec, entries_count, active_days): (i64, i64, i64) = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0), count(*), count(DISTINCT work_date)
         FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL",
        [user.id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    let week_sec: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2 AND work_date < ?3",
        twb_core::rusqlite::params![user.id, week_start, day_after_today],
        |x| x.get(0),
    )?;
    let month_sec: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2 AND work_date < ?3",
        twb_core::rusqlite::params![user.id, month_start, day_after_today],
        |x| x.get(0),
    )?;
    let total_hours = hours(total_sec)?;
    let avg_session_length = if entries_count > 0 {
        total_hours.div_to(Dec4::from_int(entries_count)?, 2)?
    } else {
        Dec4::ZERO
    };
    // Most productive day of the week over all finished hours.
    let mut by_dow: [i64; 7] = [0; 7];
    {
        let mut q = r.prepare(
            "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE user_id = ?1 AND end_time IS NOT NULL GROUP BY work_date",
        )?;
        for row in q.query_map([user.id], |x| {
            Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
        })? {
            let (day, seconds) = row?;
            let dow = ((day.weekday_from_monday() + 1) % 7) as usize;
            by_dow[dow] += seconds;
        }
    }
    let mut best_dow: Option<usize> = None;
    let mut best_sec = -1i64;
    for (dow, seconds) in by_dow.iter().enumerate() {
        if *seconds > best_sec {
            best_sec = *seconds;
            best_dow = Some(dow);
        }
    }
    let most_productive_day = match best_dow {
        Some(d) if best_sec > 0 => Some(DOW_ENGLISH[d].to_owned()),
        _ => None,
    };
    // The last seven days, zero days included.
    let mut day_seconds: BTreeMap<Date, i64> = BTreeMap::new();
    {
        let mut q = r.prepare(
            "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2 AND work_date < ?3
             GROUP BY work_date",
        )?;
        for row in q.query_map(
            twb_core::rusqlite::params![user.id, range_start, day_after_today],
            |x| Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?)),
        )? {
            let (day, seconds) = row?;
            day_seconds.insert(day, seconds);
        }
    }
    let mut last_7_days = Vec::new();
    for i in 0..7 {
        let day = range_start.add_days(i);
        last_7_days.push(DayHours {
            date: day,
            hours: hours(day_seconds.get(&day).copied().unwrap_or(0))?,
        });
    }
    // Billable money of the finished hours at the price each entry resolves to.
    let money_rows = twb_prices::money::billable_money(
        r,
        "t.user_id = ? AND t.end_time IS NOT NULL",
        &[Sql::Integer(user.id)],
        false,
    )?;
    let mut estimated = Dec4::ZERO;
    for row in money_rows {
        estimated = estimated.add(row.amount)?;
    }
    let estimated = estimated.round_to(2)?;
    let currency: String = r
        .setting::<String>("currency")
        .ok()
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| "EUR".to_owned());
    Ok(ValueDashboard {
        total_hours,
        entries_count,
        active_days,
        avg_session_length,
        most_productive_day,
        this_week_hours: hours(week_sec)?,
        this_month_hours: hours(month_sec)?,
        last_7_days,
        estimated_value_tracked: if estimated > Dec4::ZERO {
            Some(estimated)
        } else {
            None
        },
        estimated_value_currency: currency
            .trim()
            .chars()
            .take(3)
            .collect::<String>()
            .to_uppercase(),
    })
}

// ---------------------------------------------------------------------------------------------
// Preferences (the users columns through the person settings)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PreferencesReply {
    pub widget_ids: Vec<String>,
    pub widget_order: Vec<String>,
    pub grid: Vec<GridItem>,
}

fn json_setting(r: &Reader, user_id: i64, key: &str) -> Option<serde_json::Value> {
    let text: String = r.person_setting(user_id, key).ok()?;
    if text.trim().is_empty() {
        None
    } else {
        serde_json::from_str(&text).ok()
    }
}

pub fn preferences(r: &Reader, user: &User) -> Result<PreferencesReply> {
    let grid = json_setting(r, user.id, "dashboard_grid");
    let ids = json_setting(r, user.id, "dashboard_widget_ids");
    let order = json_setting(r, user.id, "dashboard_widget_order");
    let (widget_ids, widget_order, grid) =
        rules::effective_layout(grid.as_ref(), ids.as_ref(), order.as_ref());
    Ok(PreferencesReply {
        widget_ids,
        widget_order,
        grid,
    })
}

fn store_grid(
    tx: &Tx,
    user_id: i64,
    widget_ids: &[String],
    widget_order: &[String],
    grid: &[GridItem],
) -> Result<()> {
    tx.set_person_setting(user_id, "dashboard_grid", &serde_json::to_string(grid)?)?;
    tx.set_person_setting(
        user_id,
        "dashboard_widget_ids",
        &serde_json::to_string(widget_ids)?,
    )?;
    tx.set_person_setting(
        user_id,
        "dashboard_widget_order",
        &serde_json::to_string(widget_order)?,
    )?;
    Ok(())
}

/// Save a freeform grid.
pub fn save_grid(tx: &Tx, user: &User, raw_grid: &serde_json::Value) -> Result<PreferencesReply> {
    let grid = rules::normalize_grid(raw_grid)
        .ok_or_else(|| Error::invalid("Select at least one widget."))?;
    let ids = rules::grid_to_order(&grid);
    store_grid(tx, user.id, &ids, &ids, &grid)?;
    Ok(PreferencesReply {
        widget_ids: ids.clone(),
        widget_order: ids,
        grid,
    })
}

/// Save the legacy ids and order list; they are packed into a grid.
pub fn save_legacy(
    tx: &Tx,
    user: &User,
    widget_ids: &[String],
    widget_order: Option<&[String]>,
) -> Result<PreferencesReply> {
    let (cleaned_ids, cleaned_order) = rules::clean_legacy_preferences(widget_ids, widget_order)?;
    let grid = rules::pack_grid_from_ids(&cleaned_order);
    store_grid(tx, user.id, &cleaned_ids, &cleaned_order, &grid)?;
    Ok(PreferencesReply {
        widget_ids: cleaned_ids,
        widget_order: cleaned_order,
        grid,
    })
}

/// Reset to the default layout.
pub fn reset(tx: &Tx, user: &User) -> Result<PreferencesReply> {
    for key in [
        "dashboard_widget_ids",
        "dashboard_widget_order",
        "dashboard_grid",
    ] {
        tx.set_person_setting(user.id, key, "")?;
    }
    preferences(tx, user)
}

// ---------------------------------------------------------------------------------------------
// Top projects and time by project (old app/services/analytics_service.py)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct TopProject {
    pub project_id: i64,
    pub project_name: String,
    pub hours: Dec4,
    pub billable_hours: Dec4,
}

pub fn top_projects(r: &Reader, user: &User, days: i64, limit: i64) -> Result<Vec<TopProject>> {
    let days = days.clamp(1, 3650);
    let limit = limit.clamp(1, 100);
    let today = r.today_for(user)?;
    let start = today.add_days(-days);
    let mut q = r.prepare(
        "SELECT t.project_id, p.name,
                coalesce(sum(t.duration_seconds), 0),
                coalesce(sum(CASE WHEN t.billable = 1 AND p.billable = 1 THEN t.duration_seconds ELSE 0 END), 0)
         FROM time_entries t JOIN projects p ON p.id = t.project_id
         WHERE t.end_time IS NOT NULL AND t.work_date >= ?1 AND t.user_id = ?2 AND t.project_id IS NOT NULL
         GROUP BY t.project_id, p.name
         ORDER BY sum(t.duration_seconds) DESC, p.name LIMIT ?3",
    )?;
    let rows = q
        .query_map(params![start, user.id, limit], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
                x.get::<_, i64>(3)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (project_id, project_name, seconds, billable_seconds) in rows {
        out.push(TopProject {
            project_id,
            project_name,
            hours: hours(seconds)?,
            billable_hours: hours(billable_seconds)?,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChartPoint {
    pub label: String,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeByProject {
    pub series: Vec<ChartPoint>,
    pub chart_labels: Vec<String>,
    pub chart_hours: Vec<Dec4>,
}

pub fn time_by_project(r: &Reader, user: &User, days: i64, limit: i64) -> Result<TimeByProject> {
    let days = days.clamp(1, 3650);
    let limit = limit.clamp(1, 100);
    let today = r.today_for(user)?;
    let start = today.add_days(-days);
    let mut q = r.prepare(
        "SELECT p.name, coalesce(sum(t.duration_seconds), 0)
         FROM time_entries t JOIN projects p ON p.id = t.project_id
         WHERE t.end_time IS NOT NULL AND t.work_date >= ?1 AND t.user_id = ?2
         GROUP BY t.project_id, p.name ORDER BY sum(t.duration_seconds) DESC, p.name LIMIT ?3",
    )?;
    let rows = q
        .query_map(params![start, user.id, limit], |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut series = Vec::new();
    for (label, seconds) in rows {
        series.push(ChartPoint {
            label,
            hours: hours(seconds)?,
        });
    }
    let chart_labels = series.iter().map(|p| p.label.clone()).collect();
    let chart_hours = series.iter().map(|p| p.hours).collect();
    Ok(TimeByProject {
        series,
        chart_labels,
        chart_hours,
    })
}

// ---------------------------------------------------------------------------------------------
// Recent entries, quick start, tasks, deadlines, focus, overdue bills
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecentEntry {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: i64,
    pub notes: Option<String>,
}

/// The last 7 days of entries of the person, newest first (old dashboard `recent_entries`).
pub fn recent_entries(r: &Reader, user: &User, limit: i64) -> Result<Vec<RecentEntry>> {
    let now = r.now();
    let start = now.add_seconds(-7 * 86_400);
    let mut q = r.prepare(
        "SELECT t.id, t.user_id, t.project_id, p.name, coalesce(t.client_id, p.client_id), c.name,
                t.task_id, k.name, t.work_date, t.start_time, t.end_time,
                coalesce(t.duration_seconds, 0), t.notes
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.user_id = ?1 AND t.start_time >= ?2 AND t.start_time <= ?3
         ORDER BY t.start_time DESC, t.id DESC LIMIT ?4",
    )?;
    let rows = q
        .query_map(params![user.id, start, now, limit.clamp(1, 50)], |x| {
            Ok(RecentEntry {
                id: x.get(0)?,
                user_id: x.get(1)?,
                project_id: x.get(2)?,
                project_name: x.get(3)?,
                client_id: x.get(4)?,
                client_name: x.get(5)?,
                task_id: x.get(6)?,
                task_name: x.get(7)?,
                work_date: x.get(8)?,
                start_time: x.get(9)?,
                end_time: x.get(10)?,
                duration_seconds: x.get(11)?,
                notes: x.get(12)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LastTimerContext {
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub client_id: Option<i64>,
    pub notes: String,
    pub tags: String,
    pub project_name: Option<String>,
    pub client_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecentCombo {
    pub project_id: i64,
    pub task_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct QuickStart {
    pub last_timer_context: Option<LastTimerContext>,
    pub recent_combos: Vec<RecentCombo>,
}

pub fn quick_start(r: &Reader, user: &User) -> Result<QuickStart> {
    type LastRow = (
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let last: Option<LastRow> = r.query_row(
            "SELECT t.project_id, t.task_id, t.client_id, t.notes, t.tags, p.name, c.name
             FROM time_entries t
             LEFT JOIN projects p ON p.id = t.project_id
             LEFT JOIN clients c ON c.id = t.client_id
             WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND (t.project_id IS NOT NULL OR t.client_id IS NOT NULL)
             ORDER BY t.end_time DESC, t.id DESC LIMIT 1",
            [user.id],
            |x| {
                Ok((
                    x.get(0)?,
                    x.get(1)?,
                    x.get(2)?,
                    x.get(3)?,
                    x.get(4)?,
                    x.get(5)?,
                    x.get(6)?,
                ))
            },
        )
        .optional()?;
    let last_timer_context = last.map(
        |(project_id, task_id, client_id, notes, tags, project_name, client_name)| {
            LastTimerContext {
                project_id,
                task_id,
                client_id,
                notes: notes.unwrap_or_default().trim().to_owned(),
                tags: tags.unwrap_or_default().trim().to_owned(),
                project_name,
                client_name,
            }
        },
    );
    let mut combos: Vec<RecentCombo> = Vec::new();
    let mut seen: BTreeSet<(i64, Option<i64>)> = BTreeSet::new();
    let mut q = r.prepare(
        "SELECT t.project_id, t.task_id, p.name, k.name
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.project_id IS NOT NULL
         ORDER BY t.end_time DESC, t.id DESC LIMIT 50",
    )?;
    for row in q.query_map([user.id], |x| {
        Ok(RecentCombo {
            project_id: x.get::<_, i64>(0)?,
            task_id: x.get(1)?,
            project_name: x.get(2)?,
            task_name: x.get(3)?,
        })
    })? {
        let combo = row?;
        if seen.insert((combo.project_id, combo.task_id)) {
            combos.push(combo);
            if combos.len() >= 5 {
                break;
            }
        }
    }
    Ok(QuickStart {
        last_timer_context,
        recent_combos: combos,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DashboardTask {
    pub id: i64,
    pub name: String,
    pub project_id: i64,
    pub project_name: Option<String>,
    pub due_date: Date,
    pub status: String,
    pub priority: String,
    pub is_overdue: bool,
}

const PRIORITY_WEIGHT: &str = "CASE t.priority WHEN 'urgent' THEN 4 WHEN 'high' THEN 3 WHEN 'medium' THEN 2 WHEN 'low' THEN 1 ELSE 0 END";

/// Tasks due today or overdue (old dashboard `tasks_due_today`, limit 5).
pub fn tasks_due_today(r: &Reader, user: &User, limit: i64) -> Result<Vec<DashboardTask>> {
    let today = r.today_for(user)?;
    let sql = format!(
        "SELECT t.id, t.name, t.project_id, p.name, t.due_date, t.status, t.priority
         FROM tasks t LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.due_date IS NOT NULL AND t.due_date <= ?1 AND t.status NOT IN ('done', 'cancelled')
           AND (
             ?2 = 1 OR t.created_by = ?3
             OR EXISTS (SELECT 1 FROM task_assignees ta WHERE ta.task_id = t.id AND ta.user_id = ?3)
           )
         ORDER BY t.due_date ASC, {PRIORITY_WEIGHT} DESC, t.id ASC LIMIT ?4"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(
            params![today, user.is_admin, user.id, limit.clamp(1, 50)],
            |x| {
                let due: Date = x.get(4)?;
                Ok(DashboardTask {
                    id: x.get(0)?,
                    name: x.get(1)?,
                    project_id: x.get(2)?,
                    project_name: x.get(3)?,
                    due_date: due,
                    status: x.get(5)?,
                    priority: x.get(6)?,
                    is_overdue: due < today,
                })
            },
        )?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DashboardDeadline {
    pub kind: String,
    pub name: String,
    pub due_date: Date,
    pub project_name: Option<String>,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub milestone_id: Option<i64>,
}

/// Tasks and milestones due in the next seven days (old dashboard `upcoming_deadlines`).
pub fn upcoming_deadlines(r: &Reader, user: &User, limit: i64) -> Result<Vec<DashboardDeadline>> {
    let today = r.today_for(user)?;
    let horizon = today.add_days(7);
    let task_sql = format!(
        "SELECT t.id, t.name, t.due_date, p.name, t.project_id
         FROM tasks t LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.due_date IS NOT NULL AND t.due_date > ?1 AND t.due_date <= ?2
           AND t.status NOT IN ('done', 'cancelled')
           AND (
             ?3 = 1 OR t.created_by = ?4
             OR EXISTS (SELECT 1 FROM task_assignees ta WHERE ta.task_id = t.id AND ta.user_id = ?4)
           )
         ORDER BY t.due_date ASC, {PRIORITY_WEIGHT} DESC, t.id ASC LIMIT 8"
    );
    let mut out = Vec::new();
    {
        let mut q = r.prepare(&task_sql)?;
        for row in q.query_map(params![today, horizon, user.is_admin, user.id], |x| {
            Ok(DashboardDeadline {
                kind: "task".to_owned(),
                name: x.get(1)?,
                due_date: x.get(2)?,
                project_name: x.get(3)?,
                project_id: Some(x.get(4)?),
                task_id: Some(x.get(0)?),
                milestone_id: None,
            })
        })? {
            out.push(row?);
        }
    }
    let scope = user.project_ids(r)?;
    let scope_sql = match &scope {
        None => "1=1".to_owned(),
        Some(ids) if ids.is_empty() => "0=1".to_owned(),
        Some(ids) => format!(
            "m.project_id IN ({})",
            ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        ),
    };
    let milestone_sql = format!(
        "SELECT m.id, m.name, m.due_date, p.name, m.project_id
         FROM milestones m LEFT JOIN projects p ON p.id = m.project_id
         WHERE m.due_date IS NOT NULL AND m.due_date > ?1 AND m.due_date <= ?2
           AND m.status <> 'completed' AND {scope_sql}
         ORDER BY m.due_date ASC, m.id ASC LIMIT 8"
    );
    {
        let mut q = r.prepare(&milestone_sql)?;
        for row in q.query_map(params![today, horizon], |x| {
            Ok(DashboardDeadline {
                kind: "milestone".to_owned(),
                name: x.get(1)?,
                due_date: x.get(2)?,
                project_name: x.get(3)?,
                project_id: Some(x.get(4)?),
                task_id: None,
                milestone_id: Some(x.get(0)?),
            })
        })? {
            out.push(row?);
        }
    }
    out.sort_by_key(|d| d.due_date);
    out.truncate(limit.clamp(1, 50) as usize);
    Ok(out)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct FocusToday {
    pub sessions: i64,
    pub cycles: i64,
    pub minutes: i64,
}

pub fn focus_today(r: &Reader, user: &User) -> Result<FocusToday> {
    let today = r.today_for(user)?;
    let (start, _) = twb_workday::store::day_bounds(r, user.id, today)?;
    let now = r.now();
    let mut q = r.prepare(
        "SELECT started_at, ended_at, cycles_completed FROM focus_sessions
         WHERE user_id = ?1 AND started_at >= ?2",
    )?;
    let mut sessions = 0i64;
    let mut cycles = 0i64;
    let mut minutes = 0i64;
    for row in q.query_map(params![user.id, start], |x| {
        Ok((
            x.get::<_, Instant>(0)?,
            x.get::<_, Option<Instant>>(1)?,
            x.get::<_, i64>(2)?,
        ))
    })? {
        let (started, ended, done_cycles) = row?;
        sessions += 1;
        cycles += done_cycles;
        let end = ended.unwrap_or(now);
        minutes += end.seconds_since(started).max(0) / 60;
    }
    Ok(FocusToday {
        sessions,
        cycles,
        minutes,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OverdueSummary {
    pub count: i64,
    pub total_outstanding: Dec4,
    pub url: String,
}

/// The overdue bills the person may see (old dashboard `overdue_invoices_summary`).
pub fn overdue_invoices(r: &Reader, user: &User) -> Result<Option<OverdueSummary>> {
    if !is_module_on(r, user, "invoices")? {
        return Ok(None);
    }
    if !(user.is_admin || user.can("create_invoices")) {
        return Ok(None);
    }
    let today = r.today_for(user)?;
    let mut sql = "SELECT i.id, i.total_amount, coalesce(i.late_fee_amount, 0),
                          coalesce(i.amount_paid, 0),
                          (SELECT coalesce(sum(coalesce(cn.total_amount, cn.amount, 0)), 0)
                           FROM credit_notes cn WHERE cn.invoice_id = i.id)
                   FROM invoices i
                   WHERE i.status IN ('sent', 'issued', 'overdue') AND i.due_date < ?1
                     AND i.payment_status IN ('unpaid', 'partially_paid')"
        .to_owned();
    let mut values = vec![Sql::Text(today.to_string())];
    if !user.is_admin {
        sql.push_str(" AND i.created_by = ?2");
        values.push(Sql::Integer(user.id));
    }
    sql.push_str(" ORDER BY i.due_date ASC, i.id ASC");
    let mut q = r.prepare(&sql)?;
    let mut count = 0i64;
    let mut total = Dec4::ZERO;
    for row in q.query_map(params_from_iter(values.iter()), |x| {
        Ok((
            x.get::<_, Dec4>(1)?,
            x.get::<_, Dec4>(2)?,
            x.get::<_, Dec4>(3)?,
            x.get::<_, Dec4>(4)?,
        ))
    })? {
        let (amount, late, paid, credited) = row?;
        let outstanding = amount.add(late)?.sub(paid)?.sub(credited)?;
        if outstanding > Dec4::ZERO {
            count += 1;
            total = total.add(outstanding)?;
        }
    }
    if count == 0 {
        Ok(None)
    } else {
        Ok(Some(OverdueSummary {
            count,
            total_outstanding: total.round_to(2)?,
            url: "/invoices?status=overdue".to_owned(),
        }))
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WorkdayHours {
    pub today: Dec4,
    pub week: Dec4,
    pub month: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Utilization {
    pub billable_hours: Dec4,
    pub total_hours: Dec4,
    pub rate: Dec4,
}

pub fn utilization(r: &Reader, user_id: i64, from: Date, to: Date) -> Result<Utilization> {
    let (total_seconds, billable_seconds): (i64, i64) = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0),
                coalesce(sum(CASE WHEN billable = 1 THEN duration_seconds ELSE 0 END), 0)
         FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3",
        params![user_id, from, to],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let billable_hours = hours(billable_seconds)?;
    let total_hours = hours(total_seconds)?;
    let rate = if total_hours > Dec4::ZERO {
        billable_hours.percent_of(total_hours, 1)?
    } else {
        Dec4::ZERO
    };
    Ok(Utilization {
        billable_hours,
        total_hours,
        rate,
    })
}

pub fn workday_hours(
    r: &Reader,
    user: &User,
    today: Date,
    week_start: Date,
    month_start: Date,
) -> Result<WorkdayHours> {
    let today_hours = twb_workday::store::session_hours_for_period(r, user.id, today, today)?;
    let week_hours = twb_workday::store::session_hours_for_period(r, user.id, week_start, today)?;
    let month_hours = twb_workday::store::session_hours_for_period(r, user.id, month_start, today)?;
    Ok(WorkdayHours {
        today: today_hours,
        week: week_hours,
        month: month_hours,
    })
}

/// Everything the dashboard landing page shows in one read.
#[derive(Debug, Clone, Serialize, TS)]
pub struct DashboardOverview {
    pub stats: DashboardStats,
    pub standard_hours_per_day: Dec4,
    pub workday_hours: WorkdayHours,
    pub week_utilization: Utilization,
    pub month_utilization: Utilization,
    pub recent_entries: Vec<RecentEntry>,
    pub last_timer_context: Option<LastTimerContext>,
    pub recent_combos: Vec<RecentCombo>,
    pub tasks_due_today: Vec<DashboardTask>,
    pub upcoming_deadlines: Vec<DashboardDeadline>,
    pub top_projects: Vec<TopProject>,
    pub time_by_project: TimeByProject,
    pub focus_today: FocusToday,
    pub overdue_invoices: Option<OverdueSummary>,
}

pub fn overview(r: &Reader, user: &User) -> Result<DashboardOverview> {
    let today = r.today_for(user)?;
    let week_start = today.week_start(user.week_start_day);
    let month_start = first_of_month(today);
    let quick = quick_start(r, user)?;
    Ok(DashboardOverview {
        stats: stats(r, user)?,
        standard_hours_per_day: standard_hours_per_day(r, user.id)?,
        workday_hours: workday_hours(r, user, today, week_start, month_start)?,
        week_utilization: utilization(r, user.id, week_start, today)?,
        month_utilization: utilization(r, user.id, month_start, today)?,
        recent_entries: recent_entries(r, user, 5)?,
        last_timer_context: quick.last_timer_context,
        recent_combos: quick.recent_combos,
        tasks_due_today: tasks_due_today(r, user, 5)?,
        upcoming_deadlines: upcoming_deadlines(r, user, 10)?,
        top_projects: top_projects(r, user, 30, 5)?,
        time_by_project: time_by_project(r, user, 7, 10)?,
        focus_today: focus_today(r, user)?,
        overdue_invoices: overdue_invoices(r, user)?,
    })
}

// ---------------------------------------------------------------------------------------------
// Client portal dashboard preferences (old client_portal.py helpers)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientPortalLayout {
    pub widget_ids: Vec<String>,
    pub widget_order: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PortalPrefsInput {
    pub widget_ids: Option<Vec<String>>,
    pub widget_order: Option<Vec<String>>,
}

fn portal_widget_list(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The stored preference row of a client (and optional user), or `None` for the default layout.
pub fn client_portal_preferences(
    r: &Reader,
    client_id: i64,
    user_id: Option<i64>,
) -> Result<Option<(String, Option<String>)>> {
    let row = match user_id {
        Some(uid) => r
            .query_row(
                "SELECT widget_ids, widget_order FROM client_portal_dashboard_preferences
                 WHERE client_id = ?1 AND user_id = ?2 LIMIT 1",
                params![client_id, uid],
                |x| Ok((x.get::<_, String>(0)?, x.get::<_, Option<String>>(1)?)),
            )
            .optional()?,
        None => r
            .query_row(
                "SELECT widget_ids, widget_order FROM client_portal_dashboard_preferences
                 WHERE client_id = ?1 AND user_id IS NULL LIMIT 1",
                params![client_id],
                |x| Ok((x.get::<_, String>(0)?, x.get::<_, Option<String>>(1)?)),
            )
            .optional()?,
    };
    Ok(row)
}

/// The effective widget layout of a client portal dashboard: saved preference or the default.
pub fn client_portal_layout(
    r: &Reader,
    client_id: i64,
    user_id: Option<i64>,
) -> Result<ClientPortalLayout> {
    if let Some((ids_json, order_json)) = client_portal_preferences(r, client_id, user_id)? {
        let ids: Vec<String> = serde_json::from_str(&ids_json).unwrap_or_default();
        if !ids.is_empty() {
            let order = order_json
                .as_deref()
                .and_then(|text| serde_json::from_str::<Vec<String>>(text).ok())
                .unwrap_or_else(|| ids.clone());
            return Ok(ClientPortalLayout {
                widget_ids: ids,
                widget_order: order,
            });
        }
    }
    let default: Vec<String> = rules::CLIENT_PORTAL_DEFAULT_WIDGET_ORDER
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    Ok(ClientPortalLayout {
        widget_ids: default.clone(),
        widget_order: default,
    })
}

/// Save the client portal widget preferences (old `dashboard_preferences_post` of the portal).
pub fn save_client_portal_preferences(
    tx: &Tx,
    client_id: i64,
    user_id: Option<i64>,
    input: &PortalPrefsInput,
) -> Result<ClientPortalLayout> {
    let widget_ids = input
        .widget_ids
        .clone()
        .ok_or_else(|| Error::invalid("widget_ids must be a list"))?;
    rules::valid_portal_widgets(&widget_ids)?;
    if let Some(order) = &input.widget_order {
        let bad: Vec<&str> = order
            .iter()
            .filter(|w| !rules::CLIENT_PORTAL_DEFAULT_WIDGET_ORDER.contains(&w.as_str()))
            .map(String::as_str)
            .collect();
        if !bad.is_empty() {
            return Err(Error::invalid(format!(
                "Invalid widget id(s) in order: {}",
                bad.join(", ")
            )));
        }
    }
    let order = input
        .widget_order
        .clone()
        .unwrap_or_else(|| widget_ids.clone());
    let ids_json = serde_json::to_string(&widget_ids)?;
    let order_json = serde_json::to_string(&order)?;
    let existing = client_portal_preferences(tx, client_id, user_id)?;
    match existing {
        Some(_) => {
            let now = tx.now();
            match user_id {
                Some(uid) => {
                    tx.execute(
                        "UPDATE client_portal_dashboard_preferences SET widget_ids = ?1, widget_order = ?2,
                             updated_at = ?3 WHERE client_id = ?4 AND user_id = ?5",
                        params![ids_json, order_json, now, client_id, uid],
                    )?;
                }
                None => {
                    tx.execute(
                        "UPDATE client_portal_dashboard_preferences SET widget_ids = ?1, widget_order = ?2,
                             updated_at = ?3 WHERE client_id = ?4 AND user_id IS NULL",
                        params![ids_json, order_json, now, client_id],
                    )?;
                }
            }
        }
        None => {
            let now = tx.now();
            tx.execute(
                "INSERT INTO client_portal_dashboard_preferences (client_id, user_id, widget_ids, widget_order,
                     created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![client_id, user_id, ids_json, order_json, now],
            )?;
        }
    }
    Ok(ClientPortalLayout {
        widget_ids,
        widget_order: order,
    })
}

/// Read a JSON list or its absence as the old helper did.
pub fn list_of(value: Option<&serde_json::Value>) -> Vec<String> {
    value.map(portal_widget_list).unwrap_or_default()
}
