//! The rules of badges and leaderboards, as app/services/gamification_service.py and
//! app/routes/gamification.py: the choices, the period of a board and the words of a unit.

use chrono::NaiveTime;
use twb_core::{Date, Instant, Result, Tz};

pub const BADGE_TYPES: [&str; 4] = ["achievement", "milestone", "streak", "special"];
pub const RARITIES: [&str; 4] = ["common", "rare", "epic", "legendary"];
pub const CRITERIA_TYPES: [&str; 5] = [
    "time_tracked",
    "tasks_completed",
    "projects_completed",
    "streak",
    "milestone",
];
pub const MILESTONE_TYPES: [&str; 4] = [
    "first_time_entry",
    "first_task",
    "first_project",
    "first_invoice",
];
pub const LEADERBOARD_TYPES: [&str; 5] = [
    "time_tracked",
    "tasks_completed",
    "points",
    "streak",
    "projects_completed",
];
pub const PERIODS: [&str; 4] = ["weekly", "monthly", "daily", "all_time"];

/// `GamificationService.SCORE_UNITS`: the short word of a score.
pub fn score_unit_for(leaderboard_type: &str) -> &'static str {
    match leaderboard_type {
        "time_tracked" => "hours",
        "tasks_completed" => "tasks",
        "projects_completed" => "projects",
        "points" => "pts",
        "streak" => "days",
        _ => "pts",
    }
}

/// `_get_period_dates`: the first and last moment of the period that holds `today`, in the office
/// time zone. An unknown period is all time, as in the old program.
pub fn period_dates(today: Date, tz: Tz, now: Instant, period: &str) -> Result<(Instant, Instant)> {
    let midnight =
        |date: Date| -> Result<Instant> { Instant::from_local(date, NaiveTime::MIN, tz) };
    let day_end =
        |date: Date| -> Result<Instant> { Ok(midnight(date.add_days(1))?.add_seconds(-1)) };
    match period {
        "daily" => Ok((midnight(today)?, day_end(today)?)),
        "weekly" => {
            let monday = today.add_days(-i64::from(today.weekday_from_monday()));
            Ok((midnight(monday)?, day_end(monday.add_days(6))?))
        }
        "monthly" => {
            let first = Date::new(today.year(), today.month(), 1)?;
            let (year, month) = if today.month() == 12 {
                (today.year() + 1, 1)
            } else {
                (today.year(), today.month() + 1)
            };
            let next = Date::new(year, month, 1)?;
            Ok((midnight(first)?, midnight(next)?.add_seconds(-1)))
        }
        _ => Ok((midnight(Date::new(2000, 1, 1)?)?, now)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc() -> Tz {
        chrono_tz_utc()
    }

    fn chrono_tz_utc() -> Tz {
        "UTC".parse().expect("UTC")
    }

    #[test]
    fn units_match_the_old_service() {
        assert_eq!(score_unit_for("time_tracked"), "hours");
        assert_eq!(score_unit_for("tasks_completed"), "tasks");
        assert_eq!(score_unit_for("projects_completed"), "projects");
        assert_eq!(score_unit_for("streak"), "days");
        assert_eq!(score_unit_for("points"), "pts");
        assert_eq!(score_unit_for(""), "pts");
    }

    #[test]
    fn periods_are_in_office_time() {
        // Wednesday 2026-03-04.
        let today = Date::parse("2026-03-04").unwrap();
        let now = Instant::parse("2026-03-04T10:00:00Z").unwrap();
        let (start, end) = period_dates(today, utc(), now, "daily").unwrap();
        assert_eq!(start.to_string(), "2026-03-04T00:00:00Z");
        assert_eq!(end.to_string(), "2026-03-04T23:59:59Z");
        let (start, end) = period_dates(today, utc(), now, "weekly").unwrap();
        assert_eq!(start.to_string(), "2026-03-02T00:00:00Z");
        assert_eq!(end.to_string(), "2026-03-08T23:59:59Z");
        let (start, end) = period_dates(today, utc(), now, "monthly").unwrap();
        assert_eq!(start.to_string(), "2026-03-01T00:00:00Z");
        assert_eq!(end.to_string(), "2026-03-31T23:59:59Z");
        let (start, end) = period_dates(today, utc(), now, "all_time").unwrap();
        assert_eq!(start.to_string(), "2000-01-01T00:00:00Z");
        assert_eq!(end.to_string(), "2026-03-04T10:00:00Z");
        // December ends on 31 December, not in January of the same year.
        let december = Date::parse("2026-12-15").unwrap();
        let (start, end) = period_dates(december, utc(), now, "monthly").unwrap();
        assert_eq!(start.to_string(), "2026-12-01T00:00:00Z");
        assert_eq!(end.to_string(), "2026-12-31T23:59:59Z");
    }
}
