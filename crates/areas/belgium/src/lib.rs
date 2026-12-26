//! Area `belgium`: Belgian work rules and attendance: geofences, the attendance API aliases,
//! compliance reports and exports, overwork notes and the Slack attendance connector.
//!
//! The attendance clock itself (`daily_attendance_records`, work periods, breaks, corrections,
//! violations, limits) lives in the `workday` area; its tables are declared here in
//! `crates/schema/migrations/belgium` and the functions of this crate call `twb_workday`.

pub mod attendance;
pub mod geofence;
pub mod overwork;
pub mod reports;
pub mod slack;

use twb_core::{Area, Need, Setting};

/// The office settings of this area. The other compliance settings live in the `settings` area.
const OFFICE: &[Setting] = &[
    Setting::bool("overwork_notes", true, "Show a note after a long day"),
    Setting::text(
        "compliance_royal_decree_config",
        "",
        "Royal Decree rules as JSON",
    ),
];

pub fn area() -> Area {
    const ATT_READ: Need = Need::signed_in()
        .token("read:time_entries")
        .module("workday");
    const ATT_WRITE: Need = Need::signed_in()
        .token("write:time_entries")
        .module("workday");
    const REPORT_READ: Need = Need::signed_in().token("read:reports");
    Area::new("belgium")
        // Old API v1 of app/routes/api_v1_attendance.py and api_v1_geofences.py.
        .routes(|r| {
            r.get("/api/v1/attendance/status", ATT_READ, attendance::status)
                .get("/api/v1/attendance/history", ATT_READ, attendance::history)
                .post(
                    "/api/v1/attendance/break/start",
                    ATT_WRITE,
                    attendance::break_start,
                )
                .post(
                    "/api/v1/attendance/break/end",
                    ATT_WRITE,
                    attendance::break_end,
                )
                .post(
                    "/api/v1/attendance/corrections",
                    ATT_WRITE,
                    attendance::request_correction,
                )
                .get(
                    "/api/v1/geofences",
                    Need::signed_in().token("read:time_entries"),
                    geofence::api_list_active,
                )
                // Geofence management of the old /admin/geofences screens.
                .get(
                    "/api/v1/geofences/all",
                    Need::admin(),
                    geofence::api_list_all,
                )
                .post("/api/v1/geofences", Need::admin(), geofence::api_create)
                .put(
                    "/api/v1/geofences/{id}",
                    Need::admin(),
                    geofence::api_update,
                )
                .delete(
                    "/api/v1/geofences/{id}",
                    Need::admin(),
                    geofence::api_delete,
                )
                // Old app/routes/api_v1_attendance.py report and app/routes/api_v1_exports.py.
                .get(
                    "/api/v1/reports/compliance/belgium-attendance",
                    Need::signed_in().token("read:reports").module("workday"),
                    reports::belgium_attendance,
                )
                .get(
                    "/api/v1/reports/compliance/belgium-attendance.csv",
                    Need::signed_in().token("read:reports").module("workday"),
                    reports::belgium_attendance_csv,
                )
                .get(
                    "/api/v1/reports/compliance/locked-periods",
                    REPORT_READ,
                    reports::locked_periods,
                )
                .get(
                    "/api/v1/reports/compliance/audit-events",
                    REPORT_READ,
                    reports::audit_events,
                )
                .get(
                    "/api/v1/reports/compliance/audit-events.csv",
                    REPORT_READ,
                    reports::audit_events_csv,
                )
                .get(
                    "/api/v1/reports/labor-compliance",
                    REPORT_READ,
                    reports::labor_presets,
                )
                .get(
                    "/api/v1/reports/labor-compliance/{preset_id}",
                    REPORT_READ,
                    reports::labor_report,
                )
                // Old GET /api/v1/mileage/gps (app/routes/api_v1.py); the other GPS doors are in `mileage`.
                .get(
                    "/api/v1/mileage/gps",
                    Need::signed_in().token("read:expenses").module("mileage"),
                    reports::gps_tracks_handler,
                )
                // Old app/utils/overwork_notes.py after a saved entry.
                .get(
                    "/api/v1/overwork-note",
                    Need::signed_in(),
                    overwork::api_note,
                )
                // Old AttendanceComplianceService.apply_belgium_preset / get_compliance_settings.
                .get(
                    "/api/v1/belgium/compliance",
                    Need::signed_in(),
                    reports::compliance_overview,
                )
                .post(
                    "/api/v1/belgium/apply-belgium-preset",
                    Need::perm("manage_settings"),
                    reports::apply_preset,
                )
                // Old Slack attendance connector (app/integrations/slack_attendance_connector.py).
                .post(
                    "/api/integrations/slack/attendance",
                    Need::public("receiving Slack attendance slash commands"),
                    slack::webhook,
                )
                .post(
                    "/api/integrations/slack-attendance/config",
                    Need::admin(),
                    slack::save_config_route,
                )
                .post(
                    "/api/integrations/slack-attendance/test",
                    Need::admin(),
                    slack::test_message,
                )
                .get(
                    "/api/integrations/slack-attendance/status",
                    Need::admin(),
                    slack::status,
                )
        })
        .settings(OFFICE)
        .settings_page(
            "belgium",
            &["overwork_notes", "compliance_royal_decree_config"],
        )
        .events(&["geofence.created", "geofence.updated", "geofence.deleted"])
        .save_note(overwork::save_note)
        .settings_saved(reports::settings_saved)
}

twb_core::export_types!(
    "belgium",
    geofence::Geofence,
    geofence::GeofenceInput,
    geofence::GeofenceChange,
    overwork::OverworkNote,
    reports::ComplianceOverview,
    reports::Preset,
    reports::LaborRow,
    reports::BelgiumRow,
    reports::AuditEvent,
    reports::GpsTrack,
    slack::SlackStatus,
);
