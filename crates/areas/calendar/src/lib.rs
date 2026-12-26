//! Area `calendar`: events, the calendar view of events, tasks and time entries, export, and the
//! calendar settings of each person.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

const READ: Need = Need::signed_in().token("read:calendar");
const WRITE: Need = Need::signed_in().token("write:calendar");

pub fn area() -> Area {
    Area::new("calendar")
        .module("calendar")
        .routes(|r| {
            r.get("/api/v1/calendar/events", READ, api::v1_list)
                .post("/api/v1/calendar/events", WRITE, api::v1_create)
                .get("/api/v1/calendar/events/{id}", READ, api::v1_get)
                .put("/api/v1/calendar/events/{id}", WRITE, api::v1_update)
                .patch("/api/v1/calendar/events/{id}", WRITE, api::v1_update)
                .delete("/api/v1/calendar/events/{id}", WRITE, api::v1_delete)
                .get("/api/v1/calendar/options", Need::signed_in(), api::options)
                .get("/api/calendar/data", Need::signed_in(), api::data)
                .get("/api/calendar/events", Need::signed_in(), api::events)
                .post("/api/calendar/events", Need::signed_in(), api::create)
                .get(
                    "/api/calendar/events/{id}",
                    Need::signed_in(),
                    api::event_get,
                )
                .put("/api/calendar/events/{id}", Need::signed_in(), api::update)
                .delete("/api/calendar/events/{id}", Need::signed_in(), api::delete)
                .post("/api/calendar/events/{id}", Need::signed_in(), api::delete)
                .post(
                    "/api/calendar/events/{id}/move",
                    Need::signed_in(),
                    api::move_event,
                )
                .post(
                    "/api/calendar/events/{id}/resize",
                    Need::signed_in(),
                    api::resize_event,
                )
                .get(
                    "/api/v1/calendar/recurring-blocks",
                    Need::signed_in(),
                    api::recurring_blocks,
                )
                .get("/api/calendar/export", Need::signed_in(), api::export)
                .get("/api/summary/today", Need::signed_in(), api::summary_today)
        })
        .settings(&[
            Setting::text("calendar_color_events", "", "Event colour").person(),
            Setting::text("calendar_color_tasks", "", "Task colour").person(),
            Setting::text("calendar_color_time_entries", "", "Time entry colour").person(),
            Setting::choice(
                "calendar_default_view",
                &["", "day", "week", "month"],
                "",
                "Default calendar view",
            )
            .person(),
            Setting::bool("ui_show_calendar", true, "Show Calendar in the menu").person(),
        ])
        .settings_page(
            "calendar",
            &[
                "calendar_color_events",
                "calendar_color_tasks",
                "calendar_color_time_entries",
                "calendar_default_view",
            ],
        )
        .events(&[
            "calendar.event.created",
            "calendar.event.updated",
            "calendar.event.deleted",
        ])
}

twb_core::export_types!(
    "calendar",
    store::Event,
    store::ProjectChoice,
    store::ClientChoice,
    store::TaskChoice,
    store::TodaySummary,
    store::RecurringBlock,
    rules::TypeColors,
    api::CalendarTask,
    api::CalendarEntry,
    api::CalendarOverlay,
    api::DataReply,
    api::OptionsReply,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "calendar");
    }
}
