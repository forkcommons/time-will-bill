//! Area `dashboard`: the main dashboard, the widget layout of a person, the productivity page,
//! dashboard statistics, sparklines and the value dashboard.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    let signed = Need::signed_in();
    Area::new("dashboard")
        .settings(&[
            Setting::text("dashboard_widget_ids", "", "Dashboard widget ids").person(),
            Setting::text("dashboard_widget_order", "", "Dashboard widget order").person(),
            Setting::text("dashboard_grid", "", "Dashboard layout grid").person(),
        ])
        .price_keys(&["estimated_value_tracked", "total_outstanding"])
        .routes(|r| {
            r.get("/api/v1/dashboard/overview", signed, api::overview)
                .get("/api/v1/dashboard/stats", signed, api::stats)
                .get("/api/dashboard/stats", signed, api::stats)
                .get("/api/v1/dashboard/sparklines", signed, api::sparklines)
                .get("/api/dashboard/sparklines", signed, api::sparklines)
                .get(
                    "/api/v1/stats/value-dashboard",
                    signed,
                    api::value_dashboard,
                )
                .get("/api/stats/value-dashboard", signed, api::value_dashboard)
                .get(
                    "/api/v1/dashboard/preferences",
                    signed,
                    api::preferences_get,
                )
                .post(
                    "/api/v1/dashboard/preferences",
                    signed,
                    api::preferences_post,
                )
                .get("/dashboard/preferences", signed, api::preferences_get)
                .post("/dashboard/preferences", signed, api::preferences_post)
                .get("/api/v1/dashboard/top-projects", signed, api::top_projects)
                .get(
                    "/api/v1/dashboard/time-by-project",
                    signed,
                    api::time_by_project,
                )
                .get("/api/v1/dashboard/focus-today", signed, api::focus_today)
                .get("/api/v1/dashboard/tasks-due", signed, api::tasks_due)
                .get(
                    "/api/v1/dashboard/upcoming-deadlines",
                    signed,
                    api::upcoming_deadlines,
                )
                .get("/api/v1/dashboard/quick-start", signed, api::quick_start)
                .get(
                    "/api/v1/dashboard/overdue-invoices",
                    signed,
                    api::overdue_invoices,
                )
        })
}

pub use rules::GridItem;
pub use store::{
    ChartPoint, ClientPortalLayout, DashboardDeadline, DashboardOverview, DashboardStats,
    DashboardTask, DayHours, FocusToday, LastTimerContext, OverdueSummary, PreferencesReply,
    QuickStart, RecentCombo, RecentEntry, Sparklines, TimeByProject, TopProject, Utilization,
    ValueDashboard, WorkdayHours,
};

twb_core::export_types!(
    "dashboard",
    rules::GridItem,
    store::PreferencesReply,
    store::DashboardStats,
    store::Sparklines,
    store::DayHours,
    store::ValueDashboard,
    store::TopProject,
    store::ChartPoint,
    store::TimeByProject,
    store::RecentEntry,
    store::LastTimerContext,
    store::RecentCombo,
    store::QuickStart,
    store::DashboardTask,
    store::DashboardDeadline,
    store::FocusToday,
    store::OverdueSummary,
    store::WorkdayHours,
    store::Utilization,
    store::DashboardOverview,
    store::ClientPortalLayout,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "dashboard");
    }
}
