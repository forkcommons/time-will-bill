//! Area `timedreports`: scheduled report emails (the schedules, their sending, the weekly
//! summaries and the monthly unpaid hours mail). The unpaid hours report itself, its screen and
//! its exports live in `reports`; the salesman mappings and unpaid hours per salesman live in
//! `salesreports`.
//!
//! Tables it writes: `report_email_schedules` and `timed_report_job_runs`. It reads saved views
//! from `saved_report_views` (area `ownreports`, still empty) with SQL.

pub mod api;
pub mod emails;
pub mod jobs;
pub mod report_data;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

pub fn area() -> Area {
    Area::new("timedreports")
        .module("scheduled_reports")
        .settings(&[Setting::bool(
            "ui_show_scheduled_reports",
            true,
            "Show Scheduled Reports in the menu",
        )
        .person()])
        .settings_page("scheduled_reports", &["ui_show_scheduled_reports"])
        .routes(|r| {
            // The old JSON doors of the schedule screens.
            r.get("/api/reports/scheduled", Need::signed_in(), api::list)
                .post("/api/reports/scheduled", Need::signed_in(), api::create)
                .delete(
                    "/api/reports/scheduled/{schedule_id}",
                    Need::signed_in(),
                    api::delete,
                )
                .post(
                    "/api/reports/scheduled/{schedule_id}/toggle",
                    Need::signed_in(),
                    api::toggle,
                )
                .post(
                    "/api/reports/scheduled/{schedule_id}/trigger",
                    Need::signed_in(),
                    api::trigger,
                )
                .get(
                    "/api/reports/saved-views",
                    Need::signed_in(),
                    api::saved_views,
                )
                // Clean doors of the screens.
                .post(
                    "/api/v1/reports/scheduled/{schedule_id}/delete",
                    Need::signed_in(),
                    api::screen_delete,
                )
                .post(
                    "/api/v1/reports/scheduled/{schedule_id}/fix",
                    Need::signed_in(),
                    api::fix,
                )
                .put(
                    "/api/v1/reports/scheduled/{schedule_id}",
                    Need::signed_in(),
                    api::update,
                )
        })
        .job(Job::every(
            "process_scheduled_reports",
            3600,
            jobs::process_scheduled_reports,
        ))
        .job(Job::daily(
            "send_weekly_summaries",
            8,
            0,
            jobs::send_weekly_summaries,
        ))
        .job(Job::daily(
            "send_monthly_unpaid_hours_reports",
            9,
            0,
            jobs::send_monthly_unpaid_hours_reports,
        ))
}

twb_core::export_types!(
    "timedreports",
    store::Schedule,
    store::SavedViewChoice,
    store::FixOutcome,
    store::TriggerOutcome,
);
