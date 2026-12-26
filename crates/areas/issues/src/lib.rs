//! Issues: client-reported issues and bugs, their assignment, status and tasks.
//! The old program: app/models/issue.py, app/routes/issues.py, app/routes/api_v1_issues.py.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("issues")
        .module("issues")
        .routes(|r| {
            // The old API v1 doors.
            r.get(
                "/api/v1/issues",
                Need::signed_in().token("read:projects"),
                api::list,
            )
            .post(
                "/api/v1/issues",
                Need::signed_in().token("write:projects"),
                api::create,
            )
            .get(
                "/api/v1/issues/{id}",
                Need::signed_in().token("read:projects"),
                api::get,
            )
            .put(
                "/api/v1/issues/{id}",
                Need::signed_in().token("write:projects"),
                api::update,
            )
            .patch(
                "/api/v1/issues/{id}",
                Need::signed_in().token("write:projects"),
                api::update,
            )
            .delete(
                "/api/v1/issues/{id}",
                Need::signed_in().token("write:projects"),
                api::delete,
            )
            // The doors of the old screens.
            .get("/api/v1/issues/manage", Need::signed_in(), api::screen_list)
            .get("/api/v1/issues/stats", Need::signed_in(), api::screen_stats)
            .get(
                "/api/v1/issues/options",
                Need::signed_in(),
                api::screen_options,
            )
            .post(
                "/api/v1/issues/create",
                Need::signed_in(),
                api::screen_create,
            )
            .get(
                "/api/v1/issues/{id}/detail",
                Need::signed_in(),
                api::screen_detail,
            )
            .get(
                "/api/v1/issues/{id}/edit",
                Need::signed_in(),
                api::screen_edit_view,
            )
            .post(
                "/api/v1/issues/{id}/edit",
                Need::signed_in(),
                api::screen_edit,
            )
            .post(
                "/api/v1/issues/{id}/status",
                Need::signed_in(),
                api::update_status,
            )
            .post(
                "/api/v1/issues/{id}/priority",
                Need::signed_in(),
                api::update_priority,
            )
            .post(
                "/api/v1/issues/{id}/assign",
                Need::signed_in(),
                api::assign_issue,
            )
            .post(
                "/api/v1/issues/{id}/link-task",
                Need::signed_in(),
                api::link_task,
            )
            .post(
                "/api/v1/issues/{id}/create-task",
                Need::signed_in(),
                api::create_task,
            )
            .post(
                "/api/v1/issues/{id}/delete",
                Need::signed_in(),
                api::screen_delete,
            )
        })
        .settings(&[Setting::bool("ui_show_issues", true, "Show Issues in the menu").person()])
        .settings_page("issues", &["ui_show_issues"])
        .events(&["issue.created", "issue.updated", "issue.deleted"])
}

twb_core::export_types!(
    "issues",
    store::Issue,
    store::IssueStats,
    store::IssueOptions,
    store::ClientOption,
    store::ProjectOption,
    store::UserOption,
    store::RelatedTask,
    api::IssueListReply,
    api::IssueDetail,
    api::IssueEditView,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "issues");
    }
}
