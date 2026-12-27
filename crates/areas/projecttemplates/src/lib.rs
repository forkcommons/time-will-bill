//! Project templates: reusable project settings and tasks.

pub mod api;
pub mod store;

use twb_core::{Area, Need, Setting};

/// Price keys that a project template form takes from a person who may not see prices.
const TYPED: &[&str] = &["hourly_rate", "budget_amount"];

pub fn area() -> Area {
    Area::new("projecttemplates")
        .module("project_templates")
        .routes(|r| {
            let read = || Need::signed_in().token("read:projects");
            let write = || Need::signed_in().token("write:projects");
            r.get("/api/v1/project-templates", read(), api::list)
                .post(
                    "/api/v1/project-templates",
                    write().takes(TYPED),
                    api::create,
                )
                .get("/api/v1/project-templates/{id}", read(), api::get)
                .put(
                    "/api/v1/project-templates/{id}",
                    write().takes(TYPED),
                    api::update,
                )
                .patch(
                    "/api/v1/project-templates/{id}",
                    write().takes(TYPED),
                    api::update,
                )
                .delete("/api/v1/project-templates/{id}", write(), api::delete)
                .post(
                    "/api/v1/project-templates/{id}/create-project",
                    write().takes(&["hourly_rate"]),
                    api::create_project_from_template,
                )
        })
        .settings(&[Setting::bool(
            "ui_show_project_templates",
            true,
            "Show Project Templates in the menu",
        )
        .person()])
        .settings_page("projecttemplates", &["ui_show_project_templates"])
        .events(&[
            "project_template.created",
            "project_template.updated",
            "project_template.deleted",
        ])
}

twb_core::export_types!(
    "projecttemplates",
    store::Template,
    store::TemplateTask,
    store::TemplateConfig,
    api::TemplateInput,
    api::TemplateChange,
    api::CreateProjectInput,
    twb_core::Page<store::Template>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "projecttemplates");
    }
}
