//! Area `hourtemplates`: reusable time entry templates (old `app/routes/time_entry_templates.py`,
//! `app/routes/api_v1.py` Time Entry Templates and `app/models/time_entry_template.py`).

pub mod api;
pub mod store;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("hourtemplates")
        .module("time_entry_templates")
        .routes(|r| {
            r.get(
                "/api/v1/time-entry-templates",
                Need::signed_in().token("read:time_entries"),
                api::list,
            )
            .post(
                "/api/v1/time-entry-templates",
                Need::signed_in().token("write:time_entries"),
                api::create,
            )
            .get(
                "/api/v1/time-entry-templates/{id}",
                Need::signed_in().token("read:time_entries"),
                api::get,
            )
            .put(
                "/api/v1/time-entry-templates/{id}",
                Need::signed_in().token("write:time_entries"),
                api::update,
            )
            .patch(
                "/api/v1/time-entry-templates/{id}",
                Need::signed_in().token("write:time_entries"),
                api::update,
            )
            .delete(
                "/api/v1/time-entry-templates/{id}",
                Need::signed_in().token("write:time_entries"),
                api::delete,
            )
            // The JSON doors of the old screens.
            .get("/api/templates", Need::signed_in(), api::own_templates)
            .get("/api/templates/{id}", Need::signed_in(), api::own_template)
            .post(
                "/api/templates/{id}/use",
                Need::signed_in(),
                api::use_template,
            )
        })
        .settings(&[Setting::bool(
            "ui_show_time_entry_templates",
            true,
            "Show Time Entry Templates in the menu",
        )
        .person()])
        .settings_page("hourtemplates", &["ui_show_time_entry_templates"])
        .events(&[
            "time_entry_template.created",
            "time_entry_template.updated",
            "time_entry_template.deleted",
            "time_entry_template.used",
        ])
        .on_in_tx("time_entry.template_used", store::on_template_used)
}

twb_core::export_types!(
    "hourtemplates",
    store::Template,
    store::Pagination,
    store::TemplatePage,
    api::TemplateInput,
);
