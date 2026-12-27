//! The activity log and the audit log: who created, changed or deleted what.
//! Tables: `activities`, `audit_logs`, `task_activities`, `pending_activities`.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{App, Area, Event, Need, Result, Setting, serde_json::json};

pub fn area() -> Area {
    Area::new("activity")
        .routes(|r| {
            r.get(
                "/api/v1/activities",
                Need::signed_in().token("read:reports"),
                api::list,
            )
            .get("/api/v1/activities/stats", Need::signed_in(), api::stats)
            .get(
                "/api/v1/activities/timeline",
                Need::signed_in(),
                api::timeline,
            )
            .get(
                "/api/v1/activity",
                Need::signed_in().module("activity_feed"),
                api::feed,
            )
            .get(
                "/api/v1/activity/filters",
                Need::signed_in().module("activity_feed"),
                api::feed_filters,
            )
            .get(
                "/api/v1/audit-logs",
                Need::perm("view_audit_logs").token("admin:all"),
                api::audit_list,
            )
            .get(
                "/api/v1/audit-logs/status",
                Need::perm("view_audit_logs"),
                api::audit_status,
            )
            .get(
                "/api/v1/audit-logs/filters",
                Need::perm("view_audit_logs"),
                api::audit_filters,
            )
            .get(
                "/api/v1/audit-logs/entity/{entity_type}/{entity_id}",
                Need::perm("view_audit_logs"),
                api::entity_history,
            )
            .get(
                "/api/v1/audit-logs/{id}",
                Need::perm("view_audit_logs"),
                api::audit_get,
            )
        })
        .settings(&[Setting::bool("ui_show_activity_feed", true, "Show Activity Feed").person()])
        .settings_page("activity", &["ui_show_activity_feed"])
        .events(&["activity.created"])
        .listen("*", nudge)
}

/// Every event of the program also tells the live activity feed that something changed.
/// The old SocketIO `activity_created` event was sent for every logged activity; in the new
/// program the areas write activities with `tx.log` and announce their changes with events.
async fn nudge(app: App, event: Event) -> Result<()> {
    if event.name.starts_with("activity.") {
        return Ok(());
    }
    app.write(|tx| {
        let id: i64 = tx.query_row("SELECT coalesce(max(id), 0) FROM activities", [], |x| {
            x.get(0)
        })?;
        tx.event("activity.created", json!({ "id": id }))
    })
    .await
}

twb_core::export_types!(
    "activity",
    store::ActivityEntry,
    store::AuditLogEntry,
    store::UserActivity,
    store::ActivityStats,
    store::TimelineEntry,
    store::PendingActivity,
    store::AuditUserChoice,
    api::ActivityChoices,
    api::TimelineReply,
    api::AuditStatusReply,
    api::AuditChoicesReply,
    twb_core::Page<store::ActivityEntry>,
    twb_core::Page<store::AuditLogEntry>,
);
