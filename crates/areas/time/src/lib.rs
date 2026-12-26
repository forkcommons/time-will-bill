//! Area `time`: the timer and idle check, time entries, the timesheet (day and week), favourite
//! projects, time entry approvals and focus (Pomodoro) sessions.

pub mod api;
pub mod extras;
pub mod idle;
pub mod rules;
pub mod store;
pub mod timesheet;

use twb_core::{Area, Job, Need, Setting};

const ROUNDING_METHODS: &[&str] = &["nearest", "up", "down", "boundary"];

pub fn area() -> Area {
    const READ: Need = Need::signed_in().token("read:time_entries");
    const WRITE: Need = Need::signed_in().token("write:time_entries");
    const READ_APPROVALS: Need = Need::signed_in()
        .token("read:time_approvals")
        .module("time_approvals");
    const WRITE_APPROVALS: Need = Need::signed_in()
        .token("write:time_approvals")
        .module("time_approvals");
    Area::new("time")
        .module("timer")
        .routes(|r| {
            // timer and idle check
            r.get("/api/v1/timer/status", READ, api::timer_status)
                .get("/api/v1/timer/page", Need::signed_in(), api::timer_page)
                .post("/api/v1/timer/start", WRITE, api::timer_start)
                .post("/api/v1/timer/stop", WRITE, api::timer_stop)
                .post("/api/v1/timer/pause", WRITE, api::timer_pause)
                .post("/api/v1/timer/resume", WRITE, api::timer_resume)
                .post(
                    "/api/v1/timer/resume/{entry_id}",
                    WRITE,
                    api::timer_resume_entry,
                )
                .post("/api/v1/timer/heartbeat", WRITE, api::timer_heartbeat)
                .post("/api/v1/timer/review", WRITE, api::timer_review)
                .post(
                    "/api/v1/timer/idle-response",
                    WRITE,
                    api::timer_idle_response,
                )
                .post("/api/v1/timer/adjust", WRITE, api::timer_adjust)
                .post("/api/v1/timer/set-start", WRITE, api::timer_set_start)
                .post(
                    "/api/v1/timer/switch-project",
                    WRITE,
                    api::timer_switch_project,
                )
                .get("/api/v1/timer/projects", READ, api::timer_projects)
                .get(
                    "/api/v1/timer/notes-suggestions",
                    READ,
                    api::timer_notes_suggestions,
                )
                .get("/api/v1/tags", READ, api::recent_tags)
                // time entries
                .get("/api/v1/time-entries", READ, api::entries_list)
                .post("/api/v1/time-entries", WRITE, api::entry_create)
                .get(
                    "/api/v1/time-entries/options",
                    Need::signed_in(),
                    api::entry_form_options,
                )
                .post("/api/v1/time-entries/bulk", WRITE, api::entry_bulk)
                .post(
                    "/api/v1/time-entries/bulk-create",
                    WRITE,
                    api::entry_bulk_create,
                )
                .post("/api/v1/time-entries/preview", WRITE, api::entry_preview)
                .post(
                    "/api/v1/time-entries/import-csv",
                    WRITE,
                    api::entry_import_csv,
                )
                .get(
                    "/api/v1/time-entries/export/csv",
                    READ,
                    api::entries_export_csv,
                )
                .get(
                    "/api/v1/time-entries/export/pdf",
                    READ,
                    api::entries_export_pdf,
                )
                .get("/api/v1/time-entries/{id}", READ, api::entry_get)
                .put("/api/v1/time-entries/{id}", WRITE, api::entry_update)
                .patch("/api/v1/time-entries/{id}", WRITE, api::entry_update)
                .delete("/api/v1/time-entries/{id}", WRITE, api::entry_delete)
                // approval request (module time_approvals)
                .post(
                    "/api/v1/time-entries/{id}/request-approval",
                    WRITE_APPROVALS,
                    api::entry_request_approval,
                )
                // favourite projects
                .get(
                    "/api/v1/users/me/favorites/projects",
                    Need::signed_in().token("read:projects"),
                    api::favorites_list,
                )
                .post(
                    "/api/v1/users/me/favorites/projects",
                    Need::signed_in().token("write:projects"),
                    api::favorites_add,
                )
                .delete(
                    "/api/v1/users/me/favorites/projects/{project_id}",
                    Need::signed_in().token("write:projects"),
                    api::favorites_remove,
                )
                // timesheet (module timesheet)
                .get(
                    "/api/v1/timesheet/day",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_day,
                )
                .get(
                    "/api/v1/timesheet/week",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_week,
                )
                .get(
                    "/api/v1/timesheet/projects/{project_id}/tasks",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_tasks,
                )
                .post(
                    "/api/v1/timesheet/entries",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_create_entry,
                )
                .patch(
                    "/api/v1/timesheet/entries/{id}",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_update_entry,
                )
                .delete(
                    "/api/v1/timesheet/entries/{id}",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_delete_entry,
                )
                .post(
                    "/api/v1/timesheet/entries/{id}/start",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_start_from_entry,
                )
                .post(
                    "/api/v1/timesheet/stop",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_stop,
                )
                .post(
                    "/api/v1/timesheet/week/remove-row",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_remove_row,
                )
                .post(
                    "/api/v1/timesheet/copy",
                    Need::signed_in().module("timesheet"),
                    api::timesheet_copy,
                )
                // approvals (module time_approvals)
                .get(
                    "/api/v1/time-entry-approvals",
                    READ_APPROVALS,
                    api::approvals_list,
                )
                .get(
                    "/api/v1/time-entry-approvals/mine",
                    READ_APPROVALS,
                    api::approvals_mine,
                )
                .post(
                    "/api/v1/time-entry-approvals/bulk-approve",
                    WRITE_APPROVALS,
                    api::approvals_bulk_approve,
                )
                .get(
                    "/api/v1/time-entry-approvals/{id}",
                    READ_APPROVALS,
                    api::approvals_get,
                )
                .post(
                    "/api/v1/time-entry-approvals/{id}/approve",
                    WRITE_APPROVALS,
                    api::approvals_approve,
                )
                .post(
                    "/api/v1/time-entry-approvals/{id}/reject",
                    WRITE_APPROVALS,
                    api::approvals_reject,
                )
                .post(
                    "/api/v1/time-entry-approvals/{id}/cancel",
                    WRITE_APPROVALS,
                    api::approvals_cancel,
                )
                // focus (Pomodoro)
                .get("/api/v1/focus-sessions/active", READ, api::focus_active)
                .post("/api/v1/focus-sessions/start", WRITE, api::focus_start)
                .post("/api/v1/focus-sessions/finish", WRITE, api::focus_finish)
                .get("/api/v1/focus-sessions/summary", READ, api::focus_summary)
                .post("/api/v1/focus-sessions/{id}/cycle", WRITE, api::focus_cycle)
                .post(
                    "/api/v1/focus-sessions/{id}/interrupt",
                    WRITE,
                    api::focus_interrupt,
                )
        })
        .settings(&[
            Setting::bool(
                "expand_time_entry_details",
                false,
                "Show the details of time entries",
            )
            .person(),
            Setting::bool(
                "smart_notify_long_timer",
                true,
                "Tell me about a long running timer",
            )
            .person(),
            Setting::bool("time_rounding_enabled", true, "Round my time entries").person(),
            Setting::choice(
                "time_rounding_method",
                ROUNDING_METHODS,
                "nearest",
                "How to round my time",
            )
            .person(),
            Setting::int("time_rounding_minutes", "1", "Round to minutes").person(),
            Setting::int(
                "time_rounding_minimum_minutes",
                "0",
                "Shortest entry in minutes",
            )
            .person(),
        ])
        .settings_page(
            "time",
            &[
                "expand_time_entry_details",
                "smart_notify_long_timer",
                "time_rounding_enabled",
                "time_rounding_method",
                "time_rounding_minutes",
                "time_rounding_minimum_minutes",
            ],
        )
        .price_keys(&["billable_rate"])
        .cost_keys(&["cost_rate"])
        .events(&[
            "time_entry.created",
            "time_entry.updated",
            "time_entry.deleted",
            "time_entry.started",
            "time_entry.stopped",
            "time_entry.idle_prompt_resolved",
            "time_entry.idle_timeout",
            "time_entry.needs_review",
        ])
        .job(Job::every("check_idle_timers", 300, idle::check))
}

twb_core::export_types!(
    "time",
    store::Entry,
    store::BulkResult,
    extras::Favorite,
    extras::Approval,
    extras::FocusSession,
    extras::FocusSummary,
    extras::UserChoice,
    extras::TaskOption,
    extras::ProjectChoice,
    extras::ClientChoice,
    extras::RecentProject,
    extras::TemplateChoice,
    extras::BillingState,
    extras::EntryTotals,
    timesheet::DayTab,
    timesheet::DescriptionRule,
    timesheet::ProjectOption,
    timesheet::TimesheetDay,
    timesheet::WeekRow,
    timesheet::TimesheetWeek,
    timesheet::Copied,
    api::FocusPanel,
    api::FocusDefaultsOut,
    api::TimerPage,
    api::TimerPageProject,
    api::TimerPageSettings,
    api::FormOptions,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "time");
    }
}
