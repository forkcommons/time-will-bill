//! Weekly goals: how many hours a person wants to work in a week, and how far they are.
//! This area is the pattern for the others: see crates/areas/README.md.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("goals")
        .module("weekly_goals")
        .routes(|r| {
            r.get(
                "/api/v1/weekly-goals",
                Need::signed_in().token("read:users"),
                api::list,
            )
            .get(
                "/api/v1/weekly-goals/current",
                Need::signed_in(),
                api::current,
            )
            .get("/api/v1/weekly-goals/stats", Need::signed_in(), api::stats)
            .get(
                "/api/v1/weekly-goals/{id}",
                Need::signed_in().token("read:users"),
                api::get,
            )
            .post("/api/v1/weekly-goals", Need::signed_in(), api::create)
            .put("/api/v1/weekly-goals/{id}", Need::signed_in(), api::update)
            .delete("/api/v1/weekly-goals/{id}", Need::signed_in(), api::delete)
        })
        .settings(&[Setting::bool(
            "ui_show_weekly_goals",
            true,
            "Show Weekly goals in the menu",
        )
        .person()])
        .settings_page("goals", &["ui_show_weekly_goals"])
        .events(&[
            "weekly_goal.created",
            "weekly_goal.updated",
            "weekly_goal.deleted",
        ])
}

twb_core::export_types!(
    "goals",
    store::Goal,
    api::GoalInput,
    api::GoalChange,
    api::GoalDetail,
    api::GoalStats,
    twb_core::Page<store::Goal>,
    api::DayHours,
    twb_core::ListQuery,
);
