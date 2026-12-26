//! Resource allocation by project (`analyze_resource_allocation`), the organization utilization
//! forecast (`org_utilization_forecast`) and the forecast of logged hours (`hours_forecast`).

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::{Date, Dec4, Error, Reader, Result, User};
use twb_prices::PriceQuery;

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

struct EntryRow {
    user_id: i64,
    username: String,
    full_name: Option<String>,
    billable_rate: Option<Dec4>,
    client_id: Option<i64>,
    task_id: Option<i64>,
    work_date: Date,
    seconds: i64,
}

struct Acc {
    username: String,
    full_name: Option<String>,
    seconds: i64,
    entries: i64,
    hours_exact: Dec4,
    cost_exact: Dec4,
}

/// The rate of one entry: the saved rate rounded to cents, else the configured rate.
fn entry_rate(r: &Reader, project_id: i64, client_id: Option<i64>, e: &EntryRow) -> Result<Dec4> {
    if let Some(rate) = e.billable_rate {
        return rate.round_to(2);
    }
    let query = PriceQuery {
        user_id: e.user_id,
        project_id: Some(project_id),
        client_id: e.client_id.or(client_id),
        task_id: e.task_id,
        work_date: e.work_date,
    };
    Ok(twb_prices::price_for(r, &query)
        .ok()
        .and_then(|price| price.rate)
        .unwrap_or(Dec4::ZERO))
}

/// `analyze_resource_allocation`: billable hours and their cost for each person on a project.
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
    let show_person_money = twb_projects::store::can_edit(user, raw.created_by);
    let end_date = r.today()?;
    let start_date = end_date.add_days(-days);
    let hourly_rate = raw.hourly_rate.unwrap_or(Dec4::ZERO).round_to(2)?;

    let mut q = r.prepare(
        "SELECT t.user_id, u.username, u.full_name, t.billable_rate, t.client_id, t.task_id,
                t.work_date, coalesce(t.duration_seconds, 0)
         FROM time_entries t JOIN users u ON u.id = t.user_id
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL AND t.billable = 1
           AND t.work_date >= ?2 AND t.work_date <= ?3
         ORDER BY t.user_id, t.id",
    )?;
    let entries = q
        .query_map(params![project_id, start_date, end_date], |row| {
            Ok(EntryRow {
                user_id: row.get(0)?,
                username: row.get(1)?,
                full_name: row.get(2)?,
                billable_rate: row.get(3)?,
                client_id: row.get(4)?,
                task_id: row.get(5)?,
                work_date: row.get(6)?,
                seconds: row.get(7)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;

    let mut by_user: BTreeMap<i64, Acc> = BTreeMap::new();
    for e in &entries {
        let hours_exact = Dec4::hours_from_seconds(e.seconds)?;
        let cost = if show_person_money {
            let rate = entry_rate(r, project_id, raw.client_id.into(), e)?;
            rules::hours_of(e.seconds)?.mul(rate)?
        } else {
            hours_exact.mul(hourly_rate)?
        };
        let acc = by_user.entry(e.user_id).or_insert_with(|| Acc {
            username: e.username.clone(),
            full_name: e.full_name.clone(),
            seconds: 0,
            entries: 0,
            hours_exact: Dec4::ZERO,
            cost_exact: Dec4::ZERO,
        });
        acc.seconds += e.seconds;
        acc.entries += 1;
        acc.hours_exact = acc.hours_exact.add(hours_exact)?;
        acc.cost_exact = acc.cost_exact.add(cost)?;
    }

    let mut list: Vec<(i64, Acc)> = by_user.into_iter().collect();
    list.sort_by(|a, b| {
        b.1.cost_exact
            .cmp(&a.1.cost_exact)
            .then_with(|| a.0.cmp(&b.0))
    });
    let total_hours_exact = Dec4::sum(list.iter().map(|(_, a)| a.hours_exact))?;
    let total_cost_exact = Dec4::sum(list.iter().map(|(_, a)| a.cost_exact))?;

    let mut users = Vec::with_capacity(list.len());
    for (user_id, acc) in &list {
        let hours = acc.hours_exact.round_to(2)?;
        let cost = acc.cost_exact.round_to(2)?;
        let average_hours_per_entry = if acc.entries > 0 {
            acc.hours_exact.div_to(Dec4::from_int(acc.entries)?, 2)?
        } else {
            Dec4::ZERO
        };
        let cost_percentage = if total_cost_exact > Dec4::ZERO {
            cost.percent_of(total_cost_exact, 1)?
        } else {
            Dec4::ZERO
        };
        let hours_percentage = if total_hours_exact > Dec4::ZERO {
            hours.percent_of(total_hours_exact, 1)?
        } else {
            Dec4::ZERO
        };
        let name = match acc.full_name.as_deref().map(str::trim) {
            Some(n) if !n.is_empty() => n.to_owned(),
            _ => acc.username.clone(),
        };
        users.push(AllocationUser {
            user_id: *user_id,
            username: name,
            hours,
            cost,
            entry_count: acc.entries,
            average_hours_per_entry,
            cost_percentage,
            hours_percentage,
        });
    }
    Ok(ResourceAllocation {
        users,
        total_hours: total_hours_exact.round_to(2)?,
        total_cost: total_cost_exact.round_to(2)?,
        period_days: days,
        start_date,
        end_date,
        hourly_rate,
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
