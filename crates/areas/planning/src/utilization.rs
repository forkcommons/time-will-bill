//! The utilization report (`app/services/utilization_service.py`) and the capacity report
//! (`WorkforceGovernanceService.capacity_report`).

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params_from_iter;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::{Date, Dec4, Reader, Result, User};

use crate::rules;

/// One row of the utilization report: billable hours as a share of the tracked hours.
#[derive(Debug, Clone, Serialize, TS)]
pub struct UtilizationRow {
    pub id: Option<i64>,
    pub name: String,
    pub billable_hours: Dec4,
    pub non_billable_hours: Dec4,
    pub total_hours: Dec4,
    pub utilization_rate: Dec4,
}

/// One person in a choice list.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PersonChoice {
    pub id: i64,
    pub name: String,
}

/// The reply of the utilization report (old `/reports/utilization`).
#[derive(Debug, Serialize, TS)]
pub struct UtilizationReport {
    pub rows: Vec<UtilizationRow>,
    pub start_date: Date,
    pub end_date: Date,
    pub group_by: String,
    pub avg_rate: Dec4,
    pub billable_hours: Dec4,
    pub non_billable_hours: Dec4,
    pub total_hours: Dec4,
    pub can_view_all: bool,
    pub users: Vec<PersonChoice>,
    pub selected_user_ids: Vec<i64>,
}

fn in_list(column: &str, len: usize) -> String {
    let marks = vec!["?"; len].join(",");
    format!("{column} IN ({marks})")
}

/// `_aggregate`: by user or by project, between two days, both included.
pub fn aggregate(
    r: &Reader,
    start: Date,
    end: Date,
    user_ids: Option<&[i64]>,
    group_by: &str,
) -> Result<Vec<UtilizationRow>> {
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    let filter = match user_ids {
        Some(ids) if !ids.is_empty() => {
            values.extend(ids.iter().map(|id| Sql::Integer(*id)));
            format!(" AND {}", in_list("t.user_id", ids.len()))
        }
        _ => String::new(),
    };
    let sums = "coalesce(sum(CASE WHEN t.billable = 1 THEN t.duration_seconds ELSE 0 END), 0),
                coalesce(sum(t.duration_seconds), 0)";
    let sql = if group_by == "project" {
        format!(
            "SELECT t.project_id, coalesce(p.name, ''), '', {sums}
             FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
             WHERE t.end_time IS NOT NULL AND t.work_date >= ?1 AND t.work_date <= ?2{filter}
             GROUP BY t.project_id, p.name"
        )
    } else {
        format!(
            "SELECT t.user_id, u.username, u.full_name, {sums}
             FROM time_entries t JOIN users u ON u.id = t.user_id
             WHERE t.end_time IS NOT NULL AND t.work_date >= ?1 AND t.work_date <= ?2{filter}
             GROUP BY t.user_id, u.username, u.full_name"
        )
    };
    let mut q = r.prepare(&sql)?;
    let raw = q
        .query_map(params_from_iter(values.iter()), |row| {
            Ok((
                row.get::<_, Option<i64>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut rows = Vec::with_capacity(raw.len());
    for (id, first, second, billable_seconds, total_seconds) in raw {
        let total_hours = rules::hours_of(total_seconds)?;
        let billable_hours = rules::hours_of(billable_seconds)?;
        let non_billable = total_hours.sub(billable_hours)?.round_to(2)?;
        let rate = rules::utilization_rate(billable_hours, total_hours)?;
        let name = if group_by == "project" {
            if first.is_empty() {
                "Unassigned".to_owned()
            } else {
                first
            }
        } else {
            match second {
                Some(full_name) if !full_name.is_empty() => full_name,
                _ => first,
            }
        };
        rows.push(UtilizationRow {
            id,
            name,
            billable_hours,
            non_billable_hours: non_billable,
            total_hours,
            utilization_rate: rate,
        });
    }
    rows.sort_by(|a, b| {
        b.utilization_rate
            .cmp(&a.utilization_rate)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(rows)
}

/// What the dashboard shows of a month: `AnalyticsService._month_utilization`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct MonthUtilization {
    pub rate: Dec4,
    pub billable_hours: Dec4,
    pub total_hours: Dec4,
}

/// The billable share of one person between two days (`UtilizationService.for_user_period`).
pub fn for_user_period(
    r: &Reader,
    user_id: i64,
    start: Date,
    end: Date,
) -> Result<MonthUtilization> {
    let rows = aggregate(r, start, end, Some(&[user_id]), "user")?;
    match rows.first() {
        Some(row) => Ok(MonthUtilization {
            rate: row.utilization_rate,
            billable_hours: row.billable_hours,
            total_hours: row.total_hours,
        }),
        None => Ok(MonthUtilization {
            rate: Dec4::ZERO,
            billable_hours: Dec4::ZERO,
            total_hours: Dec4::ZERO,
        }),
    }
}

/// Utilisation of a person from the first day of a month until today.
pub fn month_utilization(r: &Reader, user_id: i64, month_start: Date) -> Result<MonthUtilization> {
    let today = r.today()?;
    for_user_period(r, user_id, month_start, today)
}

fn display_name(full_name: Option<&str>, username: &str) -> String {
    match full_name.map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => username.to_owned(),
    }
}

/// Both kinds of people who may see all time entries.
pub fn can_view_all(user: &User) -> bool {
    user.is_admin || user.can("view_all_time_entries")
}

/// The report behind the utilization screen.
pub fn report(
    r: &Reader,
    user: &User,
    start: Date,
    end: Date,
    group_by: &str,
    requested_ids: &[i64],
) -> Result<UtilizationReport> {
    let can_all = can_view_all(user);
    let selected: Vec<i64> = if can_all {
        requested_ids.to_vec()
    } else {
        vec![user.id]
    };
    let filter: Option<&[i64]> = if can_all && selected.is_empty() {
        None
    } else {
        Some(selected.as_slice())
    };
    let rows = aggregate(r, start, end, filter, group_by)?;
    let total_hours = Dec4::sum(rows.iter().map(|row| row.total_hours))?.round_to(2)?;
    let billable_hours = Dec4::sum(rows.iter().map(|row| row.billable_hours))?.round_to(2)?;
    let non_billable_hours = total_hours.sub(billable_hours)?.round_to(2)?;
    let avg_rate = rules::utilization_rate(billable_hours, total_hours)?;
    let users = if can_all {
        let mut q = r.prepare(
            "SELECT id, username, full_name FROM users WHERE is_active = 1 ORDER BY username",
        )?;
        q.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let username: String = row.get(1)?;
            let full_name: Option<String> = row.get(2)?;
            Ok(PersonChoice {
                id,
                name: display_name(full_name.as_deref(), &username),
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        vec![PersonChoice {
            id: user.id,
            name: display_name(user.full_name.as_deref(), &user.username),
        }]
    };
    Ok(UtilizationReport {
        rows,
        start_date: start,
        end_date: end,
        group_by: if group_by == "project" {
            "project"
        } else {
            "user"
        }
        .to_owned(),
        avg_rate,
        billable_hours,
        non_billable_hours,
        total_hours,
        can_view_all: can_all,
        users,
        selected_user_ids: if can_all {
            requested_ids.to_vec()
        } else {
            vec![user.id]
        },
    })
}

/// One row of the capacity report (`WorkforceGovernanceService.capacity_report`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct CapacityRow {
    pub user_id: i64,
    pub username: String,
    pub expected_hours: Dec4,
    pub allocated_hours: Dec4,
    pub time_off_hours: Dec4,
    pub available_hours: Dec4,
    pub utilization_pct: Dec4,
}

/// A day off the office: `company_holidays`, enabled and inside its dates.
pub fn is_holiday(r: &Reader, day: Date) -> Result<bool> {
    let found: i64 = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM company_holidays WHERE enabled = 1 AND start_date <= ?1 AND end_date >= ?1)",
        [day],
        |row| row.get(0),
    )?;
    Ok(found != 0)
}

/// Is this a working day: Monday to Friday, and not an office holiday.
pub fn is_working_day(r: &Reader, day: Date) -> Result<bool> {
    if day.weekday_from_monday() >= 5 {
        return Ok(false);
    }
    Ok(!is_holiday(r, day)?)
}

/// The capacity of each person between two days, both included.
pub fn capacity_rows(
    r: &Reader,
    start: Date,
    end: Date,
    user_ids: Option<&[i64]>,
) -> Result<Vec<CapacityRow>> {
    let mut values: Vec<Sql> = Vec::new();
    let filter = match user_ids {
        Some(ids) if !ids.is_empty() => {
            values.extend(ids.iter().map(|id| Sql::Integer(*id)));
            format!(" WHERE id IN ({})", vec!["?"; ids.len()].join(","))
        }
        _ => String::new(),
    };
    let mut q = r.prepare(&format!(
        "SELECT id, username FROM users{filter} ORDER BY username ASC"
    ))?;
    let people = q
        .query_map(params_from_iter(values.iter()), |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;

    let mut holiday = r.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM company_holidays WHERE enabled = 1 AND start_date <= ?1 AND end_date >= ?1)",
    )?;
    let mut entries = r.prepare_cached(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2 AND work_date <= ?3",
    )?;
    let mut leave = r.prepare_cached(
        "SELECT coalesce(sum(requested_hours), 0) FROM time_off_requests
         WHERE user_id = ?1 AND status = 'approved' AND start_date <= ?3 AND end_date >= ?2
           AND requested_hours IS NOT NULL",
    )?;

    let mut rows = Vec::with_capacity(people.len());
    for (user_id, username) in people {
        // The old capacity report took the daily hours of the office: 8.
        let working_days = {
            let mut count = 0i64;
            let mut day = start;
            while day <= end {
                let off: i64 = holiday.query_row([day], |row| row.get(0))?;
                if day.weekday_from_monday() < 5 && off == 0 {
                    count += 1;
                }
                day = day.add_days(1);
            }
            count
        };
        let expected_hours = Dec4::from_int(working_days * 8)?.round_to(2)?;
        let seconds: i64 = entries
            .query_row(twb_core::rusqlite::params![user_id, start, end], |row| {
                row.get(0)
            })?;
        let allocated_hours = rules::hours_of(seconds)?;
        let leave_rows: Dec4 = leave
            .query_row(twb_core::rusqlite::params![user_id, start, end], |row| {
                row.get(0)
            })?;
        let time_off_hours = leave_rows.round_to(2)?;
        let available_hours = expected_hours
            .sub(time_off_hours)?
            .sub(allocated_hours)?
            .max(Dec4::ZERO)
            .round_to(2)?;
        let utilization_pct = if expected_hours > Dec4::ZERO {
            allocated_hours.percent_of(expected_hours, 2)?
        } else {
            Dec4::ZERO
        };
        rows.push(CapacityRow {
            user_id,
            username,
            expected_hours,
            allocated_hours,
            time_off_hours,
            available_hours,
            utilization_pct,
        });
    }
    Ok(rows)
}

/// The CSV delimiter of the office settings.
pub fn export_delimiter(r: &Reader) -> char {
    let found: Option<String> = r
        .query_row(
            "SELECT export_delimiter FROM settings ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .ok()
        .flatten();
    found.and_then(|d| d.chars().next()).unwrap_or(',')
}

#[cfg(test)]
mod tests {
    use super::*;
    use twb_core::testing::TestApp;

    #[tokio::test]
    async fn a_month_gives_the_utilization_of_the_person() {
        let app = TestApp::new(vec![crate::area()]).await;
        let ann = app.member().await;
        app.write(move |tx| {
            let now = tx.now();
            for (date, seconds, billable) in [("2026-03-02", 14400, 1), ("2026-03-03", 7200, 0)] {
                tx.execute(
                    "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds,
                         billable, created_at, updated_at)
                     VALUES (?1, ?2, ?2 || 'T08:00:00Z', ?2 || 'T10:00:00Z', ?3, ?4, ?5, ?5)",
                    twb_core::rusqlite::params![ann.user_id, date, seconds, billable, now],
                )?;
            }
            Ok(())
        })
        .await;
        let month = app
            .read(move |r| month_utilization(r, ann.user_id, Date::parse("2026-03-01")?))
            .await;
        assert_eq!(month.billable_hours, Dec4::parse("4").unwrap());
        assert_eq!(month.total_hours, Dec4::parse("6").unwrap());
        assert_eq!(month.rate, Dec4::parse("66.7").unwrap());
        let empty = app
            .read(move |r| {
                for_user_period(
                    r,
                    ann.user_id,
                    Date::parse("2026-04-01")?,
                    Date::parse("2026-04-30")?,
                )
            })
            .await;
        assert_eq!(empty.rate, Dec4::ZERO);
        assert_eq!(empty.total_hours, Dec4::ZERO);
    }
}
