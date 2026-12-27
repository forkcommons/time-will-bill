//! Gantt chart data: active projects and their tasks with dates, progress, colors and dependencies.
//! The old program: app/services/gantt_service.py, app/routes/gantt.py, app/routes/api_v1_gantt.py.

pub mod api;
pub mod store;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("gantt")
        .module("gantt")
        .routes(|r| {
            // The old session door of the Gantt screen and the old API v1 door.
            r.get("/api/gantt/data", Need::signed_in(), api::gantt_data)
                .get(
                    "/api/v1/gantt",
                    Need::signed_in().token_any(&["read:projects", "read:tasks"]),
                    api::gantt_data,
                )
        })
        .settings(&[
            Setting::bool("ui_show_gantt_chart", true, "Show Gantt Chart in the menu").person(),
        ])
        .settings_page("gantt", &["ui_show_gantt_chart"])
}

twb_core::export_types!("gantt", store::GanttData, store::GanttItem);
