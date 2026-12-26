//! The project forecast (`app/services/forecast_service.py`): deterministic numbers from the
//! logged time, tasks and budget, an optional AI narrative, and the short cache of the replies.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use twb_core::{Date, Dec4, Instant, Reader, Result, User};

use crate::rules::{self, DeadlineRisk};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "BurnTrend")]
pub enum BurnTrend {
    Increasing,
    Decreasing,
    Stable,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DayHours {
    pub date: Date,
    pub hours: Dec4,
}

/// Every number of the project forecast (old `ForecastService._empty_forecast` keys).
#[derive(Debug, Clone, Serialize, TS)]
pub struct Forecast {
    pub has_data: bool,
    pub total_logged_hours: Dec4,
    pub days_with_entries: i64,
    pub avg_hours_per_active_day: Dec4,
    pub first_entry_date: Option<Date>,
    pub last_entry_date: Option<Date>,
    pub elapsed_calendar_days: i64,
    pub avg_hours_per_calendar_day: Dec4,
    pub velocity_hours_per_day: Dec4,
    pub budget_hours: Dec4,
    pub budget_amount: Dec4,
    pub hourly_rate: Dec4,
    pub hours_remaining: Dec4,
    pub budget_used_percent: i64,
    pub budget_amount_used: Dec4,
    pub budget_amount_remaining: Dec4,
    pub at_risk: bool,
    pub days_to_completion: Option<i64>,
    pub projected_completion_date: Option<Date>,
    pub project_deadline: Option<Date>,
    pub days_until_deadline: Option<i64>,
    pub deadline_risk: DeadlineRisk,
    pub total_tasks: i64,
    pub completed_tasks: i64,
    pub open_tasks: i64,
    pub task_completion_percent: i64,
    pub overdue_tasks: i64,
    pub recent_hours_7d: Dec4,
    pub prior_hours_7d: Dec4,
    pub burn_rate_trend: BurnTrend,
    pub daily_hours: Vec<DayHours>,
    pub generated_at: Instant,
    pub today: Date,
}

/// `_safe_float`: a missing number is zero.
pub fn or_zero(value: Option<Dec4>) -> Dec4 {
    value.unwrap_or(Dec4::ZERO)
}

/// `_empty_forecast`: the forecast of a project without data, with its budget fields.
pub fn empty_forecast(
    project: Option<&twb_projects::store::RawProject>,
    today: Date,
    now: Instant,
) -> Forecast {
    let budget_hours = or_zero(project.and_then(|p| p.estimated_hours));
    let budget_amount = or_zero(project.and_then(|p| p.budget_amount));
    let hourly_rate = or_zero(project.and_then(|p| p.hourly_rate));
    Forecast {
        has_data: false,
        total_logged_hours: Dec4::ZERO,
        days_with_entries: 0,
        avg_hours_per_active_day: Dec4::ZERO,
        first_entry_date: None,
        last_entry_date: None,
        elapsed_calendar_days: 0,
        avg_hours_per_calendar_day: Dec4::ZERO,
        velocity_hours_per_day: Dec4::ZERO,
        budget_hours,
        budget_amount,
        hourly_rate,
        hours_remaining: budget_hours,
        budget_used_percent: 0,
        budget_amount_used: Dec4::ZERO,
        budget_amount_remaining: budget_amount,
        at_risk: false,
        days_to_completion: None,
        projected_completion_date: None,
        project_deadline: None,
        days_until_deadline: None,
        deadline_risk: DeadlineRisk::NoData,
        total_tasks: 0,
        completed_tasks: 0,
        open_tasks: 0,
        task_completion_percent: 0,
        overdue_tasks: 0,
        recent_hours_7d: Dec4::ZERO,
        prior_hours_7d: Dec4::ZERO,
        burn_rate_trend: BurnTrend::Stable,
        daily_hours: Vec::new(),
        generated_at: now,
        today,
    }
}

/// `hours * amount / budget_hours`, rounded half away to cents, exact.
fn derived_money(hours: Dec4, amount: Dec4, budget_hours: Dec4) -> Result<Dec4> {
    let n = hours.raw() as i128 * amount.raw() as i128;
    let d = budget_hours.raw() as i128;
    if d == 0 {
        return Ok(Dec4::ZERO);
    }
    let q = n / d;
    let r = n % d;
    let q = if r.unsigned_abs() * 2 >= d.unsigned_abs() {
        q + n.signum() * d.signum()
    } else {
        q
    };
    let raw = i64::try_from(q).unwrap_or(i64::MAX);
    Dec4::from_raw(raw).round_to(2)
}

/// The hours of the billable finished entries of a project, each rounded to two decimals.
fn billable_hours(r: &Reader, project_id: i64) -> Result<Dec4> {
    let mut q = r.prepare(
        "SELECT coalesce(duration_seconds, 0) FROM time_entries
         WHERE project_id = ?1 AND end_time IS NOT NULL AND billable = 1",
    )?;
    let seconds = q
        .query_map([project_id], |row| row.get::<_, i64>(0))?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut total = Dec4::ZERO;
    for value in seconds {
        total = total.add(rules::hours_of(value)?)?;
    }
    Ok(total)
}

/// `get_deterministic_forecast`: the numbers of one project, always filled.
pub fn deterministic(r: &Reader, project: &twb_projects::store::RawProject) -> Result<Forecast> {
    let today = r.today()?;
    let now = r.now();
    let mut forecast = empty_forecast(Some(project), today, now);

    let mut q = r.prepare(
        "SELECT work_date, start_time, coalesce(duration_seconds, 0) FROM time_entries
         WHERE project_id = ?1 AND end_time IS NOT NULL ORDER BY start_time, id",
    )?;
    let entries = q
        .query_map([project.id], |row| {
            Ok((
                row.get::<_, Date>(0)?,
                row.get::<_, Instant>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;

    let mut total_seconds = 0i64;
    let mut by_day: BTreeMap<Date, i64> = BTreeMap::new();
    let mut first: Option<(Instant, Date)> = None;
    let mut last: Option<(Instant, Date)> = None;
    for (work_date, start_time, seconds) in entries {
        if seconds <= 0 {
            continue;
        }
        total_seconds += seconds;
        *by_day.entry(work_date).or_insert(0) += seconds;
        if first.is_none_or(|(at, _)| start_time < at) {
            first = Some((start_time, work_date));
        }
        if last.is_none_or(|(at, _)| start_time > at) {
            last = Some((start_time, work_date));
        }
    }
    let total_logged_hours = rules::hours_of(total_seconds)?;
    let days_with_entries = by_day.len() as i64;
    let avg_hours_per_active_day = if days_with_entries > 0 {
        total_logged_hours.div_to(Dec4::from_int(days_with_entries)?, 2)?
    } else {
        Dec4::ZERO
    };
    let first_entry_date = first.map(|(_, d)| d);
    let last_entry_date = last.map(|(_, d)| d);
    let elapsed_calendar_days =
        if first_entry_date.is_some() && last_entry_date.is_some() && days_with_entries >= 2 {
            first_entry_date
                .zip(last_entry_date)
                .map(|(f, l)| l.days_since(f) + 1)
                .unwrap_or(0)
        } else if days_with_entries == 1 {
            1
        } else {
            0
        };
    let avg_hours_per_calendar_day = if elapsed_calendar_days > 0 {
        total_logged_hours.div_to(Dec4::from_int(elapsed_calendar_days)?, 2)?
    } else {
        Dec4::ZERO
    };
    let mut velocity_hours_per_day = avg_hours_per_calendar_day;
    if elapsed_calendar_days < 7 && total_logged_hours > Dec4::ZERO {
        let recent_window_start = today.add_days(-6);
        let recent_seconds: i64 = by_day
            .iter()
            .filter(|(day, _)| **day >= recent_window_start)
            .map(|(_, seconds)| *seconds)
            .sum();
        let recent_hours = Dec4::hours_from_seconds(recent_seconds)?;
        let recent_velocity = recent_hours.div_to(Dec4::from_int(7)?, 2)?;
        velocity_hours_per_day = velocity_hours_per_day.max(recent_velocity);
    }
    forecast.total_logged_hours = total_logged_hours;
    forecast.days_with_entries = days_with_entries;
    forecast.avg_hours_per_active_day = avg_hours_per_active_day;
    forecast.first_entry_date = first_entry_date;
    forecast.last_entry_date = last_entry_date;
    forecast.elapsed_calendar_days = elapsed_calendar_days;
    forecast.avg_hours_per_calendar_day = avg_hours_per_calendar_day;
    forecast.velocity_hours_per_day = velocity_hours_per_day;
    forecast.has_data = total_logged_hours > Dec4::ZERO;

    let budget_hours = or_zero(project.estimated_hours);
    let budget_amount = or_zero(project.budget_amount);
    let mut hourly_rate = or_zero(project.hourly_rate);
    let derived =
        hourly_rate <= Dec4::ZERO && budget_hours > Dec4::ZERO && budget_amount > Dec4::ZERO;
    if derived {
        hourly_rate = budget_amount.div_to(budget_hours, 4)?;
    }
    let hours_remaining = budget_hours
        .sub(total_logged_hours)?
        .max(Dec4::ZERO)
        .round_to(2)?;
    let budget_used_percent = if budget_hours > Dec4::ZERO {
        rules::clamp_percent(total_logged_hours.percent_of(budget_hours, 0)?)
    } else {
        0
    };
    let mut entered_money = twb_projects::store::billable_money(r, project, true)?;
    if derived && entered_money == Dec4::ZERO {
        let hours = billable_hours(r, project.id)?;
        if hours > Dec4::ZERO {
            entered_money = derived_money(hours, budget_amount, budget_hours)?;
        }
    }
    let budget_amount_used = entered_money.round_to(2)?;
    let budget_amount_remaining = budget_amount
        .sub(budget_amount_used)?
        .max(Dec4::ZERO)
        .round_to(2)?;
    let at_risk = budget_hours > Dec4::ZERO && budget_used_percent >= 80;

    forecast.budget_hours = budget_hours.round_to(2)?;
    forecast.budget_amount = budget_amount.round_to(2)?;
    forecast.hourly_rate = hourly_rate.round_to(2)?;
    forecast.hours_remaining = hours_remaining;
    forecast.budget_used_percent = budget_used_percent;
    forecast.budget_amount_used = budget_amount_used;
    forecast.budget_amount_remaining = budget_amount_remaining;
    forecast.at_risk = at_risk;

    let (days_to_completion, projected_completion_date) =
        if velocity_hours_per_day > Dec4::ZERO && hours_remaining > Dec4::ZERO {
            let ratio = rules::to_f64(hours_remaining) / rules::to_f64(velocity_hours_per_day);
            let days = ratio.ceil() as i64;
            (Some(days), Some(today.add_days(days)))
        } else if hours_remaining <= Dec4::ZERO && budget_hours > Dec4::ZERO {
            (Some(0), Some(today))
        } else {
            (None, None)
        };
    forecast.days_to_completion = days_to_completion;
    forecast.projected_completion_date = projected_completion_date;
    forecast.project_deadline = None;
    forecast.days_until_deadline = None;
    forecast.deadline_risk =
        rules::deadline_risk(velocity_hours_per_day, projected_completion_date, None);

    let mut tq = r.prepare("SELECT status, due_date FROM tasks WHERE project_id = ?1")?;
    let tasks = tq
        .query_map([project.id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<Date>>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let total_tasks = tasks.len() as i64;
    let completed_tasks = tasks.iter().filter(|(status, _)| status == "done").count() as i64;
    let open_tasks = tasks
        .iter()
        .filter(|(status, _)| status != "done" && status != "cancelled")
        .count() as i64;
    let overdue_tasks = tasks
        .iter()
        .filter(|(status, due)| {
            due.is_some_and(|d| d < today) && status != "done" && status != "cancelled"
        })
        .count() as i64;
    let task_completion_percent = if total_tasks > 0 {
        rules::clamp_percent(
            Dec4::from_int(completed_tasks)?.percent_of(Dec4::from_int(total_tasks)?, 0)?,
        )
    } else {
        0
    };
    forecast.total_tasks = total_tasks;
    forecast.completed_tasks = completed_tasks;
    forecast.open_tasks = open_tasks;
    forecast.task_completion_percent = task_completion_percent;
    forecast.overdue_tasks = overdue_tasks;

    let last_7_start = today.add_days(-6);
    let prior_7_start = today.add_days(-13);
    let prior_7_end = today.add_days(-7);
    let recent_seconds: i64 = by_day
        .iter()
        .filter(|(day, _)| **day >= last_7_start)
        .map(|(_, seconds)| *seconds)
        .sum();
    let prior_seconds: i64 = by_day
        .iter()
        .filter(|(day, _)| **day >= prior_7_start && **day <= prior_7_end)
        .map(|(_, seconds)| *seconds)
        .sum();
    let recent_hours_7d = rules::hours_of(recent_seconds)?;
    let prior_hours_7d = rules::hours_of(prior_seconds)?;
    let burn_rate_trend = if prior_hours_7d <= Dec4::ZERO {
        if recent_hours_7d > Dec4::ZERO {
            BurnTrend::Increasing
        } else {
            BurnTrend::Stable
        }
    } else if recent_hours_7d.raw() as i128 * 10 > prior_hours_7d.raw() as i128 * 11 {
        BurnTrend::Increasing
    } else if recent_hours_7d.raw() as i128 * 10 < prior_hours_7d.raw() as i128 * 9 {
        BurnTrend::Decreasing
    } else {
        BurnTrend::Stable
    };
    forecast.recent_hours_7d = recent_hours_7d;
    forecast.prior_hours_7d = prior_hours_7d;
    forecast.burn_rate_trend = burn_rate_trend;

    let mut daily = Vec::with_capacity(14);
    let mut cur = today.add_days(-13);
    while cur <= today {
        let seconds = by_day.get(&cur).copied().unwrap_or(0);
        daily.push(DayHours {
            date: cur,
            hours: rules::hours_of(seconds)?,
        });
        cur = cur.add_days(1);
    }
    forecast.daily_hours = daily;
    Ok(forecast)
}

/// The AI part of the forecast reply.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AiInsights {
    pub ok: bool,
    pub narrative: Option<String>,
    pub risks: Vec<String>,
    pub recommendations: Vec<String>,
    pub error: Option<String>,
    pub error_code: Option<String>,
}

/// The reply of `GET /api/projects/{project_id}/forecast`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ForecastPayload {
    pub ok: bool,
    pub project_id: i64,
    pub project_name: String,
    pub ai_enabled: bool,
    pub forecast: Forecast,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ai: Option<AiInsights>,
}

/// The forecast of a project that the person may see.
pub fn visible_forecast(
    r: &Reader,
    user: &User,
    project_id: i64,
) -> Result<(twb_projects::store::RawProject, Forecast)> {
    let raw = twb_projects::store::visible(r, user, project_id)?;
    let forecast = deterministic(r, &raw)?;
    Ok((raw, forecast))
}

// ---------------------------------------------------------------------------
// The short cache of the replies (`_forecast_cache_get`, `_forecast_cache_set`,
// `_forecast_cache_bust`). One entry for each project; ten minutes.
// ---------------------------------------------------------------------------

const CACHE_TTL_SECONDS: i64 = 600;

struct CacheEntry {
    at: i64,
    payload: Value,
    kind: &'static str,
}

fn cache() -> &'static Mutex<HashMap<i64, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<i64, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock() -> std::sync::MutexGuard<'static, HashMap<i64, CacheEntry>> {
    cache().lock().unwrap_or_else(|e| e.into_inner())
}

/// The cached reply of this kind, if it is not older than ten minutes.
pub fn cache_get(project_id: i64, kind: &str, now: i64) -> Option<Value> {
    let mut guard = lock();
    let entry = guard.get(&project_id)?;
    if entry.kind != kind {
        return None;
    }
    if now - entry.at > CACHE_TTL_SECONDS {
        guard.remove(&project_id);
        return None;
    }
    Some(entry.payload.clone())
}

/// Keeps the reply for `project_id` of this kind.
pub fn cache_set(project_id: i64, kind: &'static str, payload: Value, now: i64) {
    lock().insert(
        project_id,
        CacheEntry {
            at: now,
            payload,
            kind,
        },
    );
}

/// Forgets the reply of a project (`?refresh=true`).
pub fn cache_bust(project_id: i64) {
    lock().remove(&project_id);
}

/// Reads a project row as the old `Project.query.get`, for the AI context.
pub fn project_fields(
    r: &Reader,
    project_id: i64,
) -> Result<Option<twb_projects::store::RawProject>> {
    twb_projects::store::raw_by_id(r, project_id)
}
