//! Resource allocation by project (`analyze_resource_allocation`), the organization utilization
//! forecast (`org_utilization_forecast`) and the forecast of logged hours (`hours_forecast`).

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::{Date, Dec4, Error, Reader, Result, User};

use crate::rules;

/// The work of one person on a project in the period.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AllocationUser {
    pub user_id: i64,
    pub username: String,
    pub hours: Dec4,
    pub cost: Dec4,
    pub entry_count: i64,
    pub average_hours_per_entry: Dec4,
    pub cost_percentage: Dec4,
    pub hours_percentage: Dec4,
}

/// The reply of `GET /api/budget/resource-allocation/{project_id}`.
#[derive(Debug, Serialize, TS)]
pub struct ResourceAllocation {
    pub users: Vec<AllocationUser>,
    pub total_hours: Dec4,
    pub total_cost: Dec4,
    pub period_days: i64,
    pub start_date: Date,
    pub end_date: Date,
    pub hourly_rate: Dec4,
}

/// `analyze_resource_allocation`: billable hours and their cost for each person on a project.
/// The calculation lives in one place, the budgets area (`twb_budgets::store`); this keeps the
/// old door's access rule: the project must be visible and the person must have worked on it
/// (an admin sees every project).
pub fn resource_allocation(
    r: &Reader,
    user: &User,
    project_id: i64,
    days: i64,
) -> Result<ResourceAllocation> {
    let raw = twb_projects::store::raw_by_id(r, project_id)?
        .ok_or_else(|| Error::not_found("Project not found"))?;
    if !user.is_admin {
        let scope = user.scope(r)?;
        let worked: i64 = r.query_row(
            "SELECT EXISTS (SELECT 1 FROM time_entries WHERE user_id = ?1 AND project_id = ?2)",
            [user.id, project_id],
            |row| row.get(0),
        )?;
        if !scope.allows_project(project_id) || worked == 0 {
            return Err(Error::not_found("Project not found"));
        }
    }
    let _ = raw;
    let data = twb_budgets::store::analyze_resource_allocation(r, user, project_id, days)?
        .ok_or_else(|| Error::not_found("Project not found"))?;
    let users = data
        .users
        .into_iter()
        .map(|u| AllocationUser {
            user_id: u.user_id,
            username: u.username,
            hours: u.hours,
            cost: u.cost.unwrap_or(Dec4::ZERO),
            entry_count: u.entry_count,
            average_hours_per_entry: u.average_hours_per_entry,
            cost_percentage: u.cost_percentage.unwrap_or(Dec4::ZERO),
            hours_percentage: u.hours_percentage,
        })
        .collect();
    Ok(ResourceAllocation {
        users,
        total_hours: data.total_hours,
        total_cost: data.total_cost.unwrap_or(Dec4::ZERO),
        period_days: data.period_days,
        start_date: data.start_date,
        end_date: data.end_date,
        hourly_rate: data.hourly_rate.unwrap_or(Dec4::ZERO),
    })
}

/// `org_utilization_forecast`: the billable share of the period, projected forward.
#[derive(Debug, Clone, Serialize, TS)]
pub struct OrgUtilizationForecast {
    pub historical_billable_ratio: Dec4,
    pub avg_weekly_hours: Dec4,
    pub projected_billable_hours_per_week: Vec<Dec4>,
}

pub fn org_utilization_forecast(
    r: &Reader,
    start: Date,
    end: Date,
    forecast_weeks: i64,
) -> Result<OrgUtilizationForecast> {
    let (total_seconds, billable_seconds): (i64, i64) = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0),
                coalesce(sum(CASE WHEN billable = 1 THEN duration_seconds ELSE 0 END), 0)
         FROM time_entries
         WHERE end_time IS NOT NULL AND work_date >= ?1 AND work_date <= ?2",
        [start, end],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let total_hours = Dec4::hours_from_seconds(total_seconds)?;
    let ratio = if total_seconds > 0 {
        Dec4::from_int(billable_seconds)?.div_to(Dec4::from_int(total_seconds)?, 4)?
    } else {
        Dec4::ZERO
    };
    let days = end.days_since(start);
    let weekly = if days < 7 {
        total_hours
    } else {
        total_hours
            .mul(Dec4::from_int(7)?)?
            .div_to(Dec4::from_int(days)?, 4)?
    };
    let mut projected = Vec::new();
    for _ in 0..forecast_weeks.max(0) {
        projected.push(weekly.mul(ratio)?.round_to(2)?);
    }
    Ok(OrgUtilizationForecast {
        historical_billable_ratio: ratio.round_to(3)?,
        avg_weekly_hours: weekly.round_to(2)?,
        projected_billable_hours_per_week: projected,
    })
}

#[derive(Debug, Serialize, TS)]
pub struct HistoricalHours {
    pub labels: Vec<Date>,
    pub data: Vec<Dec4>,
}

#[derive(Debug, Serialize, TS)]
pub struct ForecastBand {
    pub labels: Vec<Date>,
    pub data: Vec<Dec4>,
    pub lower: Vec<Dec4>,
    pub upper: Vec<Dec4>,
}

/// The reply of `GET /api/analytics/hours-forecast`.
#[derive(Debug, Serialize, TS)]
pub struct HoursForecast {
    pub historical: HistoricalHours,
    pub forecast: ForecastBand,
    pub avg_daily_hours: Dec4,
    pub method: String,
}

/// `hours_forecast`: logged hours per day, and the next days from a linear regression.
pub fn hours_forecast(
    r: &Reader,
    user: &User,
    days: i64,
    forecast_days: i64,
) -> Result<HoursForecast> {
    let end = r.today()?;
    let start = end.add_days(-days);
    let mut sums: BTreeMap<Date, i64> = BTreeMap::new();
    if user.is_admin {
        let mut q = r.prepare(
            "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE end_time IS NOT NULL AND work_date >= ?1 AND work_date <= ?2 GROUP BY work_date",
        )?;
        let rows = q.query_map([start, end], |row| {
            Ok((row.get::<_, Date>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (date, seconds) = row?;
            sums.insert(date, seconds);
        }
    } else {
        let mut q = r.prepare(
            "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE end_time IS NOT NULL AND work_date >= ?1 AND work_date <= ?2 AND user_id = ?3
             GROUP BY work_date",
        )?;
        let rows = q.query_map(params![start, end, user.id], |row| {
            Ok((row.get::<_, Date>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (date, seconds) = row?;
            sums.insert(date, seconds);
        }
    }
    let mut labels: Vec<Date> = Vec::new();
    let mut data: Vec<Dec4> = Vec::new();
    let mut day = start;
    while day <= end {
        labels.push(day);
        let seconds = sums.get(&day).copied().unwrap_or(0);
        data.push(rules::hours_of(seconds)?);
        day = day.add_days(1);
    }
    let values: Vec<f64> = data.iter().map(|d| rules::to_f64(*d)).collect();
    let n = values.len();
    let average = if n == 0 {
        0.0
    } else if n < 7 {
        values.iter().sum::<f64>() / n as f64
    } else {
        values[n - 7..].iter().sum::<f64>() / 7.0
    };
    let (forecast_data, lower, upper) = rules::linear_forecast_with_bands(&values, forecast_days);
    let mut forecast_labels = Vec::new();
    for i in 1..=forecast_days.max(0) {
        forecast_labels.push(end.add_days(i));
    }
    let convert =
        |list: Vec<f64>| -> Result<Vec<Dec4>> { list.into_iter().map(rules::dec_4dp).collect() };
    Ok(HoursForecast {
        historical: HistoricalHours { labels, data },
        forecast: ForecastBand {
            labels: forecast_labels,
            data: convert(forecast_data)?,
            lower: convert(lower)?,
            upper: convert(upper)?,
        },
        avg_daily_hours: rules::dec_2dp(average)?,
        method: "linear_regression".to_owned(),
    })
}
