//! Area `workday`: the attendance clock (clock-in, breaks, clock-out), daily and weekly hour
//! limits with justifications, attendance corrections for admins, and the two clock jobs.
//! The old program: `app/routes/workday.py`, `app/routes/api_v1_workday.py`,
//! `app/services/workday_session_service.py`, `app/services/attendance_compliance_service.py`,
//! `app/services/working_time_limit_service.py`.

pub mod api;
pub mod geofence;
pub mod limits;
pub mod model;
pub mod notify;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

const OFFICE: &[Setting] = &[
    Setting::dec("break_after_hours_1", "6", "Default break 1: after hours"),
    Setting::int("break_minutes_1", "30", "Default break 1: minutes"),
    Setting::dec("break_after_hours_2", "9", "Default break 2: after hours"),
    Setting::int("break_minutes_2", "45", "Default break 2: minutes"),
];

const PERSON: &[Setting] = &[
    Setting::bool(
        "smart_notify_break_reminder",
        false,
        "Remind me to take a break",
    )
    .person(),
    Setting::int(
        "smart_notify_break_interval_minutes",
        "60",
        "Break reminder every minutes",
    )
    .range(15, 240)
    .person(),
    Setting::bool(
        "smart_notify_missed_clock_in",
        false,
        "Tell me when I have not started my workday",
    )
    .person(),
    Setting::text(
        "smart_notify_missed_clock_in_at",
        "",
        "Time of the reminder to start my workday",
    )
    .person(),
    Setting::bool(
        "notification_missed_clock_in",
        false,
        "Email me when I have not started my workday",
    )
    .person(),
];

pub fn area() -> Area {
    const READ: Need = Need::signed_in().token("read:time_entries");
    const WRITE: Need = Need::signed_in().token("write:time_entries");
    Area::new("workday")
        .module("workday")
        .routes(|r| {
            r.get("/api/v1/workday/status", READ, api::status)
                .post("/api/v1/workday/start", WRITE, api::start)
                .post("/api/v1/workday/end", WRITE, api::end)
                .post(
                    "/api/v1/workday/auto-closed/{session_id}/resolve",
                    WRITE,
                    api::resolve_auto_closed,
                )
                .post("/api/v1/workday/break/start", WRITE, api::break_start)
                .post("/api/v1/workday/break/end", WRITE, api::break_end)
                .get("/api/v1/workday/compliance", READ, api::compliance_status)
                .get("/api/v1/workday/widget", Need::signed_in(), api::widget)
                .get("/api/v1/workday/history", READ, api::history)
                .post(
                    "/api/v1/workday/corrections/request",
                    WRITE,
                    api::request_correction,
                )
                .get(
                    "/api/v1/workday/corrections",
                    Need::admin(),
                    api::corrections_admin,
                )
                .post(
                    "/api/v1/workday/corrections/{id}/review",
                    Need::admin(),
                    api::review_correction,
                )
                .get("/api/v1/workday/violations", READ, api::my_violations)
                .get("/api/v1/workday/violations/{id}", READ, api::my_violation)
                .post(
                    "/api/v1/workday/violations/{id}/justify",
                    WRITE,
                    api::justify_violation,
                )
                .get(
                    "/api/v1/workday/admin/violations",
                    Need::admin(),
                    api::admin_violations,
                )
                .post(
                    "/api/v1/workday/admin/violations/{id}/acknowledge",
                    Need::admin(),
                    api::acknowledge_violation,
                )
        })
        .settings(OFFICE)
        .settings(PERSON)
        .settings_page(
            "workday_breaks",
            &[
                "break_after_hours_1",
                "break_minutes_1",
                "break_after_hours_2",
                "break_minutes_2",
            ],
        )
        .settings_page(
            "workday",
            &[
                "smart_notify_break_reminder",
                "smart_notify_break_interval_minutes",
                "smart_notify_missed_clock_in",
                "smart_notify_missed_clock_in_at",
                "notification_missed_clock_in",
            ],
        )
        .events(&[
            "workday.started",
            "workday.ended",
            "workday.break_started",
            "workday.break_ended",
            "workday.resolved",
            "workday.correction_requested",
            "workday.correction_reviewed",
            "working_time_violation.created",
            "working_time_violation.updated",
        ])
        .job(Job::every(
            "process_missed_clock_in",
            3600,
            notify::process_missed_clock_in,
        ))
        .job(Job::every(
            "check_working_time_limits",
            15 * 60,
            notify::check_working_time_limits,
        ))
        .listen("timesheet_period.closed", store::on_timesheet_period_closed)
        .listen(
            "time_off.request.approved",
            store::on_time_off_request_changed,
        )
        .listen(
            "time_off.request.cancelled",
            store::on_time_off_request_changed,
        )
}

twb_core::export_types!(
    "workday",
    model::Session,
    model::WorkPeriod,
    model::AttendanceBreak,
    model::Day,
    model::Correction,
    model::CorrectionView,
    model::CorrectionChange,
    model::Violation,
    model::ComplianceSettings,
    model::Warning,
    model::WorkStatus,
    api::BreakReply,
    api::ComplianceStatus,
    api::Widget,
    api::HistoryDay,
    api::HistoryPage,
    api::CorrectionReply,
    api::CorrectionList,
    api::ReviewReply,
    api::ViolationList,
    api::ViolationReply,
    api::AdminViolationList,
);
