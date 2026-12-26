//! Area `filters`: saved filters of each person, and the tag and saved filter rules for time entries.

pub mod api;
pub mod store;

use twb_core::{Area, Need, Setting};

const READ: Need = Need::signed_in().token("read:filters");
const WRITE: Need = Need::signed_in().token("write:filters");

pub fn area() -> Area {
    Area::new("filters")
        .module("saved_filters")
        .routes(|r| {
            r.get("/api/v1/saved-filters", READ, api::list)
                .get("/api/v1/saved-filters/{id}", READ, api::get)
                .post("/api/v1/saved-filters", WRITE, api::create)
                .put("/api/v1/saved-filters/{id}", WRITE, api::update)
                .patch("/api/v1/saved-filters/{id}", WRITE, api::update)
                .delete("/api/v1/saved-filters/{id}", WRITE, api::delete)
        })
        .settings(&[Setting::bool(
            "ui_show_saved_filters",
            true,
            "Show Saved Filters in the menu",
        )
        .person()])
        .settings_page("filters", &["ui_show_saved_filters"])
        .events(&[
            "saved_filter.created",
            "saved_filter.updated",
            "saved_filter.deleted",
        ])
}

twb_core::export_types!(
    "filters",
    store::SavedFilter,
    api::SavedFilterInput,
    api::SavedFilterChange,
    twb_core::Page<store::SavedFilter>,
    twb_core::ListQuery,
);
