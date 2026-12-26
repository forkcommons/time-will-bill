//! Area `approvals`: timesheet periods and their locks, the timesheet policy, and the time entry
//! approval workflow (requests, approve, reject, cancel, bulk approve).
//!
//! Other areas call [`is_locked`] or [`is_locked_range`] before they write hours: a closed timesheet
//! period stops backdated edits. The time area calls [`store::request_approval`] to ask for an
//! approval of a time entry.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::rusqlite::Connection;
use twb_core::{Area, Date, Job, Need, Result, Setting};

pub fn area() -> Area {
    Area::new("approvals")
        .routes(|r| {
            // Time entry approvals (module time_approvals; the old doors under /api/v1).
            r.get(
                "/api/v1/approvals/pending",
                Need::signed_in().module("time_approvals"),
                api::pending_approvals,
            )
            .get(
                "/api/v1/approvals/mine",
                Need::signed_in().module("time_approvals"),
                api::my_approvals,
            )
            .post(
                "/api/v1/approvals/bulk-approve",
                Need::signed_in().module("time_approvals"),
                api::bulk_approve_legacy,
            )
            .get(
                "/api/v1/time-entry-approvals/{approval_id}",
                Need::signed_in()
                    .token("read:time_approvals")
                    .module("time_approvals"),
                api::get_time_entry_approval,
            )
            .post(
                "/api/v1/time-entry-approvals/bulk-approve",
                Need::signed_in()
                    .token("write:time_approvals")
                    .module("time_approvals"),
                api::bulk_approve,
            )
            .post(
                "/api/v1/time-entry-approvals/{approval_id}/approve",
                Need::signed_in()
                    .token("write:time_approvals")
                    .module("time_approvals"),
                api::approve_time_entry,
            )
            .post(
                "/api/v1/time-entry-approvals/{approval_id}/reject",
                Need::signed_in()
                    .token("write:time_approvals")
                    .module("time_approvals"),
                api::reject_time_entry,
            )
            .post(
                "/api/v1/time-entry-approvals/{approval_id}/cancel",
                Need::signed_in()
                    .token("write:time_approvals")
                    .module("time_approvals"),
                api::cancel_time_entry_approval,
            )
            // Timesheet periods and the lock policy (no module; old workforce governance).
            .get(
                "/api/v1/timesheet-periods",
                Need::signed_in().token("read:time_entries"),
                api::list_periods,
            )
            .get(
                "/api/v1/timesheet-periods/choices",
                Need::signed_in().token("read:time_entries"),
                api::period_choices,
            )
            .post(
                "/api/v1/timesheet-periods",
                Need::signed_in().token("write:time_entries"),
                api::create_period,
            )
            .post(
                "/api/v1/timesheet-periods/{period_id}/submit",
                Need::signed_in().token("write:time_entries"),
                api::submit_period,
            )
            .post(
                "/api/v1/timesheet-periods/{period_id}/approve",
                Need::signed_in().token("write:time_entries"),
                api::approve_period,
            )
            .post(
                "/api/v1/timesheet-periods/{period_id}/reject",
                Need::signed_in().token("write:time_entries"),
                api::reject_period,
            )
            .post(
                "/api/v1/timesheet-periods/{period_id}/close",
                Need::signed_in().token("write:time_entries"),
                api::close_period,
            )
            .delete(
                "/api/v1/timesheet-periods/{period_id}",
                Need::signed_in().token("write:time_entries"),
                api::delete_period,
            )
            .get(
                "/api/v1/timesheet-policy",
                Need::signed_in().token("read:time_entries"),
                api::get_policy,
            )
            .put(
                "/api/v1/timesheet-policy",
                Need::signed_in().token("write:time_entries"),
                api::update_policy,
            )
            .patch(
                "/api/v1/timesheet-policy",
                Need::signed_in().token("write:time_entries"),
                api::update_policy,
            )
            .get(
                "/api/v1/reports/locked-periods.csv",
                Need::signed_in().token("read:time_entries"),
                api::locked_periods_csv,
            )
        })
        .settings(&[Setting::bool("ui_show_time_approvals", true, "Show Time Approvals").person()])
        .settings_page("approvals", &["ui_show_time_approvals"])
        .job(Job::daily("approvals.auto_lock", 0, 10, |app| async move {
            app.write(|tx| store::apply_auto_lock(tx, None))
                .await
                .map(|_| ())
        }))
        .events(&[
            "timesheet_period.created",
            "timesheet_period.submitted",
            "timesheet_period.approved",
            "timesheet_period.rejected",
            "timesheet_period.closed",
            "timesheet_period.deleted",
            "time_entry_approval.requested",
            "time_entry_approval.approved",
            "time_entry_approval.rejected",
            "time_entry_approval.cancelled",
        ])
}

/// Why hours of a day cannot be changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Lock {
    /// A text for the person, for example "The week of March 2 is approved."
    pub reason: String,
    pub period_id: Option<i64>,
}

fn lock_of(found: Option<(i64, Date, Date)>) -> Option<Lock> {
    found.map(|(id, start, end)| Lock {
        reason: rules::lock_reason(start, end),
        period_id: Some(id),
    })
}

/// Is this day closed for this person? `None`: the day is open for changes.
///
/// A day is closed when a timesheet period of this person with the status `closed` holds the day.
pub fn is_locked(c: &Connection, user_id: i64, day: Date) -> Result<Option<Lock>> {
    Ok(lock_of(store::lock_for_day(c, user_id, day)?))
}

/// Is any day from `start` to `end` closed for this person? The old `is_time_entry_locked`.
pub fn is_locked_range(
    c: &Connection,
    user_id: i64,
    start: Date,
    end: Date,
) -> Result<Option<Lock>> {
    Ok(lock_of(store::lock_for_range(c, user_id, start, end)?))
}

twb_core::export_types!(
    "approvals",
    store::TimesheetPeriod,
    store::TimesheetPolicy,
    store::EntrySummary,
    store::ApprovalView,
    store::BulkItem,
    store::BulkOutcome,
    api::UserChoice,
    api::PeriodChoices,
    rules::ApprovalStatus,
    rules::PeriodStatus,
    twb_core::Page<store::TimesheetPeriod>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "approvals");
    }
}
