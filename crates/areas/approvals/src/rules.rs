//! The rules of timesheet approval and locks, as the old models and services, without the database.
//!
//! Old code: app/models/timesheet_period.py, app/models/timesheet_policy.py,
//! app/models/time_entry_approval.py, app/services/workforce_governance_service.py,
//! app/services/time_approval_service.py.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Dec4, Error, Result};

/// Status of a time entry approval request (old ApprovalStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ApprovalStatus")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
    Cancelled,
}

impl ApprovalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalStatus::Pending => "pending",
            ApprovalStatus::Approved => "approved",
            ApprovalStatus::Rejected => "rejected",
            ApprovalStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "pending" => Ok(ApprovalStatus::Pending),
            "approved" => Ok(ApprovalStatus::Approved),
            "rejected" => Ok(ApprovalStatus::Rejected),
            "cancelled" => Ok(ApprovalStatus::Cancelled),
            _ => Err(Error::field(
                "status",
                "Choose pending, approved, rejected or cancelled.",
            )),
        }
    }
}

impl ToSql for ApprovalStatus {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for ApprovalStatus {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        ApprovalStatus::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// Status of a timesheet period (old TimesheetPeriodStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "TimesheetPeriodStatus")]
pub enum PeriodStatus {
    Draft,
    Submitted,
    Approved,
    Rejected,
    Closed,
}

impl PeriodStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            PeriodStatus::Draft => "draft",
            PeriodStatus::Submitted => "submitted",
            PeriodStatus::Approved => "approved",
            PeriodStatus::Rejected => "rejected",
            PeriodStatus::Closed => "closed",
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "draft" => Ok(PeriodStatus::Draft),
            "submitted" => Ok(PeriodStatus::Submitted),
            "approved" => Ok(PeriodStatus::Approved),
            "rejected" => Ok(PeriodStatus::Rejected),
            "closed" => Ok(PeriodStatus::Closed),
            _ => Err(Error::field(
                "status",
                "Choose draft, submitted, approved, rejected or closed.",
            )),
        }
    }
}

impl ToSql for PeriodStatus {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for PeriodStatus {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        PeriodStatus::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// A timesheet period is locked only when it is closed.
pub fn period_is_locked(status: PeriodStatus) -> bool {
    status == PeriodStatus::Closed
}

/// Does a period hold this day, both ends counted?
pub fn contains_date(start: Date, end: Date, day: Date) -> bool {
    start <= day && day <= end
}

/// The Monday and the Sunday of the week of `reference`.
///
/// The old `WorkforceGovernanceService.resolve_period_range` always counts a week from Monday,
/// whatever `period_type` says.
pub fn period_range(reference: Date) -> (Date, Date) {
    let start = reference.week_start(1);
    (start, start.add_days(6))
}

/// The text a person sees when a day is locked.
pub fn lock_reason(start: Date, end: Date) -> String {
    format!(
        "The timesheet period {} - {} is closed.",
        start.format("%b %d"),
        end.format("%b %d, %Y")
    )
}

/// A list of user ids stored as "1,2,3" (old TimesheetPolicy.get_approver_ids skips what is not a number).
pub fn parse_id_list(text: Option<&str>) -> Vec<i64> {
    text.unwrap_or("")
        .split(',')
        .filter_map(|part| part.trim().parse::<i64>().ok())
        .collect()
}

/// The stored form of a list of user ids.
pub fn join_id_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// Two approvals: the policy has two levels and two approvers.
pub fn is_multi_level(enable_multi_level_approval: bool, approver_ids: &[i64]) -> bool {
    enable_multi_level_approval && approver_ids.len() >= 2
}

/// Is an auto-lock due for this period? `days` is the policy value; `None` turns the lock off.
/// The old `apply_auto_lock` compares the end of the period with today minus the days.
pub fn auto_lock_due(
    period_end: Date,
    status: PeriodStatus,
    today: Date,
    days: Option<i64>,
) -> bool {
    let Some(days) = days else {
        return false;
    };
    matches!(status, PeriodStatus::Approved | PeriodStatus::Submitted)
        && period_end <= today.add_days(-days)
}

/// What one approval policy says. Old `ApprovalPolicy.applies_to_entry`.
#[derive(Debug, Clone, Copy)]
pub struct PolicyFacts {
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    pub enabled: bool,
    pub requires_approval: bool,
    pub billable_only: bool,
    pub min_hours: Option<Dec4>,
}

/// Does this policy ask for approval of this time entry?
pub fn policy_applies(
    policy: &PolicyFacts,
    entry_project_id: Option<i64>,
    entry_user_id: i64,
    entry_billable: bool,
    duration_seconds: Option<i64>,
) -> bool {
    if !policy.enabled || !policy.requires_approval {
        return false;
    }
    if let Some(project_id) = policy.project_id
        && Some(project_id) != entry_project_id
    {
        return false;
    }
    if let Some(user_id) = policy.user_id
        && user_id != entry_user_id
    {
        return false;
    }
    if policy.billable_only && !entry_billable {
        return false;
    }
    // As the old code: a minimum of zero hours or a missing duration does not filter.
    if let Some(min_hours) = policy.min_hours
        && let Some(seconds) = duration_seconds
        && seconds > 0
    {
        // seconds / 3600 < min_hours, compared exactly (no floats).
        if (seconds as i128) * 10_000 < (min_hours.raw() as i128) * 3_600 {
            return false;
        }
    }
    true
}

/// Hours of finished work with two decimals, as the old totals show them.
pub fn hours(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Dec4 {
        Dec4::parse(text).unwrap()
    }

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn a_week_runs_from_monday_to_sunday() {
        // Wednesday 4 March 2026.
        let (start, end) = period_range(day("2026-03-04"));
        assert_eq!(start, day("2026-03-02"));
        assert_eq!(end, day("2026-03-08"));
        // A Sunday still belongs to the week that started on Monday.
        let (start, end) = period_range(day("2026-03-08"));
        assert_eq!(start, day("2026-03-02"));
        assert_eq!(end, day("2026-03-08"));
        assert!(contains_date(start, end, day("2026-03-02")));
        assert!(contains_date(start, end, day("2026-03-08")));
        assert!(!contains_date(start, end, day("2026-03-09")));
    }

    #[test]
    fn a_lock_reason_names_the_week() {
        assert_eq!(
            lock_reason(day("2026-03-02"), day("2026-03-08")),
            "The timesheet period Mar 02 - Mar 08, 2026 is closed."
        );
        assert!(period_is_locked(PeriodStatus::Closed));
        assert!(!period_is_locked(PeriodStatus::Approved));
    }

    #[test]
    fn statuses_keep_the_names_of_the_old_program() {
        for status in [
            ApprovalStatus::Pending,
            ApprovalStatus::Approved,
            ApprovalStatus::Rejected,
            ApprovalStatus::Cancelled,
        ] {
            assert_eq!(ApprovalStatus::parse(status.as_str()).unwrap(), status);
        }
        for status in [
            PeriodStatus::Draft,
            PeriodStatus::Submitted,
            PeriodStatus::Approved,
            PeriodStatus::Rejected,
            PeriodStatus::Closed,
        ] {
            assert_eq!(PeriodStatus::parse(status.as_str()).unwrap(), status);
        }
        assert!(ApprovalStatus::parse("open").is_err());
        assert!(PeriodStatus::parse("open").is_err());
    }

    #[test]
    fn approver_ids_skip_what_is_not_a_number() {
        assert_eq!(parse_id_list(Some(" 2, x ,5,,3 ")), vec![2, 5, 3]);
        assert_eq!(parse_id_list(None), Vec::<i64>::new());
        assert_eq!(join_id_list(&[2, 5, 3]), "2,5,3");
        assert_eq!(join_id_list(&[]), "");
        assert!(is_multi_level(true, &[2, 5]));
        assert!(!is_multi_level(true, &[2]));
        assert!(!is_multi_level(false, &[2, 5]));
    }

    #[test]
    fn auto_lock_waits_for_the_end_of_the_period() {
        let today = day("2026-03-04");
        assert!(auto_lock_due(
            day("2026-02-22"),
            PeriodStatus::Approved,
            today,
            Some(7)
        ));
        assert!(auto_lock_due(
            day("2026-02-22"),
            PeriodStatus::Submitted,
            today,
            Some(7)
        ));
        assert!(!auto_lock_due(
            day("2026-02-22"),
            PeriodStatus::Draft,
            today,
            Some(7)
        ));
        assert!(!auto_lock_due(
            day("2026-02-22"),
            PeriodStatus::Approved,
            today,
            None
        ));
        // 2026-02-26 is only 6 days before today.
        assert!(!auto_lock_due(
            day("2026-02-26"),
            PeriodStatus::Approved,
            today,
            Some(7)
        ));
    }

    #[test]
    fn a_policy_matches_project_user_billable_and_hours() {
        let base = PolicyFacts {
            project_id: None,
            user_id: None,
            enabled: true,
            requires_approval: true,
            billable_only: false,
            min_hours: None,
        };
        assert!(policy_applies(&base, Some(4), 1, true, Some(3600)));
        assert!(!policy_applies(
            &PolicyFacts {
                project_id: Some(5),
                ..base
            },
            Some(4),
            1,
            true,
            Some(3600)
        ));
        assert!(policy_applies(
            &PolicyFacts {
                project_id: Some(5),
                ..base
            },
            Some(5),
            1,
            true,
            Some(3600)
        ));
        assert!(!policy_applies(
            &PolicyFacts {
                user_id: Some(2),
                ..base
            },
            Some(4),
            1,
            true,
            Some(3600)
        ));
        assert!(!policy_applies(
            &PolicyFacts {
                billable_only: true,
                ..base
            },
            Some(4),
            1,
            false,
            Some(3600)
        ));
        let two_hours = PolicyFacts {
            min_hours: Some(d("2")),
            ..base
        };
        assert!(!policy_applies(&two_hours, Some(4), 1, true, Some(3600)));
        assert!(policy_applies(&two_hours, Some(4), 1, true, Some(7200)));
        // A missing duration does not filter, as the old code.
        assert!(policy_applies(&two_hours, Some(4), 1, true, None));
        assert!(!policy_applies(
            &PolicyFacts {
                enabled: false,
                ..base
            },
            Some(4),
            1,
            true,
            Some(3600)
        ));
        assert!(!policy_applies(
            &PolicyFacts {
                requires_approval: false,
                ..base
            },
            Some(4),
            1,
            true,
            Some(3600)
        ));
    }

    #[test]
    fn hours_are_shown_with_two_decimals() {
        assert_eq!(hours(5400).unwrap(), d("1.5"));
        assert_eq!(hours(1000).unwrap(), d("0.28"));
        assert_eq!(hours(0).unwrap(), d("0"));
    }
}
