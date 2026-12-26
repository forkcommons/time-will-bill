//! The rules of a weekly goal, as app/models/weekly_time_goal.py, on exact numbers.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Dec4, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "GoalStatus")]
pub enum Status {
    Active,
    Completed,
    Failed,
    Cancelled,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Completed => "completed",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        }
    }

    pub fn parse(text: &str) -> Result<Status> {
        Ok(match text {
            "active" => Status::Active,
            "completed" => Status::Completed,
            "failed" => Status::Failed,
            "cancelled" => Status::Cancelled,
            _ => {
                return Err(Error::field(
                    "status",
                    "Choose active, completed, failed or cancelled.",
                ));
            }
        })
    }
}

impl ToSql for Status {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for Status {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        Status::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// Monday to Friday, or a whole week.
pub fn week_end(start: Date, exclude_weekends: bool) -> Date {
    start.add_days(if exclude_weekends { 4 } else { 6 })
}

pub fn week_label(start: Date, end: Date, exclude_weekends: bool) -> String {
    let weekdays = if exclude_weekends {
        " (Weekdays only)"
    } else {
        ""
    };
    format!(
        "{} - {}{weekdays}",
        start.format("%b %d"),
        end.format("%b %d, %Y")
    )
}

/// Hours with two decimals.
pub fn hours(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// Days from today to the end of the week, both counted.
pub fn days_remaining(today: Date, end: Date, exclude_weekends: bool) -> i64 {
    if today > end {
        return 0;
    }
    let all = end.days_since(today) + 1;
    if exclude_weekends {
        (0..all)
            .filter(|i| !today.add_days(*i).is_weekend())
            .count() as i64
    } else {
        all
    }
}

#[derive(Debug, PartialEq)]
pub struct Progress {
    pub percentage: Dec4,
    pub remaining: Dec4,
    pub completed: bool,
    pub per_day: Dec4,
}

pub fn progress(actual: Dec4, target: Dec4, days_left: i64) -> Result<Progress> {
    let hundred = Dec4::from_int(100)?;
    let percentage = if target <= Dec4::ZERO {
        Dec4::ZERO
    } else {
        actual.percent_of(target, 1)?.min(hundred)
    };
    let remaining = target.sub(actual)?.round_to(2)?.max(Dec4::ZERO);
    let per_day = if days_left <= 0 {
        Dec4::ZERO
    } else {
        remaining.div_to(Dec4::from_int(days_left)?, 2)?
    };
    Ok(Progress {
        percentage,
        remaining,
        completed: actual >= target,
        per_day,
    })
}

/// The status that follows from the date and the hours. A cancelled goal stays cancelled.
pub fn next_status(status: Status, completed: bool, today: Date, end: Date) -> Status {
    match status {
        Status::Cancelled => status,
        _ if today > end && completed => Status::Completed,
        _ if today > end => Status::Failed,
        Status::Active if completed => Status::Completed,
        _ => status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec4 {
        Dec4::parse(s).unwrap()
    }

    fn day(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn progress_is_capped_and_rounded_as_before() {
        let p = progress(d("13.5"), d("40"), 3).unwrap();
        assert_eq!(
            p,
            Progress {
                percentage: d("33.8"),
                remaining: d("26.5"),
                completed: false,
                per_day: d("8.83")
            }
        );
        let over = progress(d("45"), d("40"), 0).unwrap();
        assert_eq!(
            over,
            Progress {
                percentage: d("100"),
                remaining: Dec4::ZERO,
                completed: true,
                per_day: Dec4::ZERO
            }
        );
        assert_eq!(hours(5400).unwrap(), d("1.5"));
        assert_eq!(hours(1000).unwrap(), d("0.28"));
    }

    #[test]
    fn a_weekday_goal_counts_only_weekdays() {
        let start = day("2026-03-02");
        assert_eq!(week_end(start, true), day("2026-03-06"));
        assert_eq!(week_end(start, false), day("2026-03-08"));
        assert_eq!(
            days_remaining(day("2026-03-04"), day("2026-03-06"), true),
            3
        );
        assert_eq!(
            days_remaining(day("2026-03-04"), day("2026-03-08"), false),
            5
        );
        assert_eq!(
            days_remaining(day("2026-03-09"), day("2026-03-08"), false),
            0
        );
        assert_eq!(
            week_label(start, day("2026-03-06"), true),
            "Mar 02 - Mar 06, 2026 (Weekdays only)"
        );
    }

    #[test]
    fn a_status_follows_the_week() {
        let (in_week, after, end) = (day("2026-03-04"), day("2026-03-09"), day("2026-03-08"));
        assert_eq!(
            next_status(Status::Active, false, in_week, end),
            Status::Active
        );
        assert_eq!(
            next_status(Status::Active, true, in_week, end),
            Status::Completed
        );
        assert_eq!(
            next_status(Status::Active, false, after, end),
            Status::Failed
        );
        assert_eq!(
            next_status(Status::Failed, true, after, end),
            Status::Completed
        );
        assert_eq!(
            next_status(Status::Cancelled, true, after, end),
            Status::Cancelled
        );
    }
}
