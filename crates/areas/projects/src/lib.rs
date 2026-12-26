//! Projects: the projects of clients, their rates, costs, fees, extra goods, attachments,
//! members and time-logging rules.

pub mod api;
pub mod extras;
pub mod rules;
pub mod store;
pub mod views;

use twb_core::{Area, Need, Result};

pub fn area() -> Area {
    Area::new("projects")
        .module("projects")
        .routes(|r| {
            let read = || Need::signed_in().token("read:projects");
            let write = || Need::signed_in().token("write:projects");
            r.get("/api/v1/projects", read(), api::list)
                .post("/api/v1/projects", write(), api::create)
                .get("/api/v1/projects/export", read(), api::export)
                .get("/api/v1/projects/clients", read(), api::clients)
                .get("/api/v1/projects/custom-fields", read(), api::custom_fields)
                .get("/api/v1/projects/people", read(), api::people)
                .get(
                    "/api/v1/projects/expense-categories",
                    read(),
                    api::expense_categories,
                )
                .get("/api/v1/projects/trackable", read(), api::trackable)
                .post("/api/v1/projects/bulk-delete", write(), api::bulk_delete)
                .post(
                    "/api/v1/projects/bulk-status-change",
                    write(),
                    api::bulk_status_change,
                )
                .get("/api/v1/projects/{id}", read(), api::get)
                .put("/api/v1/projects/{id}", write(), api::update)
                .patch("/api/v1/projects/{id}", write(), api::update)
                .delete("/api/v1/projects/{id}", write(), api::archive_api)
                .post("/api/v1/projects/{id}/archive", write(), api::archive)
                .post("/api/v1/projects/{id}/unarchive", write(), api::unarchive)
                .post("/api/v1/projects/{id}/activate", write(), api::activate)
                .post("/api/v1/projects/{id}/deactivate", write(), api::deactivate)
                .post("/api/v1/projects/{id}/delete", write(), api::delete)
                .post("/api/v1/projects/{id}/favorite", write(), api::favorite)
                .post("/api/v1/projects/{id}/unfavorite", write(), api::unfavorite)
                .post("/api/v1/projects/{id}/duplicate", write(), api::duplicate)
                .get("/api/v1/projects/{id}/members", read(), api::list_members)
                .put("/api/v1/projects/{id}/members", write(), api::set_members)
                .get("/api/v1/projects/{id}/health", read(), api::health)
                .get("/api/v1/projects/{id}/burndown", read(), api::burndown)
                .get("/api/v1/projects/{id}/dashboard", read(), api::dashboard)
                .get(
                    "/api/v1/projects/{id}/time-entries-overview",
                    read(),
                    api::entries_overview,
                )
                .get(
                    "/api/v1/projects/{id}/milestones",
                    read(),
                    api::list_milestones,
                )
                .post(
                    "/api/v1/projects/{id}/milestones",
                    write(),
                    api::create_milestone,
                )
                .get(
                    "/api/v1/projects/{id}/attachments",
                    read(),
                    api::list_attachments,
                )
                .post(
                    "/api/v1/projects/{id}/attachments",
                    write(),
                    api::upload_attachment,
                )
                .get(
                    "/api/v1/projects/attachments/{attachment_id}/download",
                    read(),
                    api::download_attachment,
                )
                .delete(
                    "/api/v1/projects/attachments/{attachment_id}",
                    write(),
                    api::delete_attachment,
                )
        })
        .events(&[
            "project.created",
            "project.updated",
            "project.deleted",
            "project.archived",
            "project.unarchived",
            "project.favorited",
            "project.unfavorited",
            "project.attachment.uploaded",
            "project.attachment.deleted",
        ])
        .price_keys(&[
            "estimated_cost",
            "budget_consumed_amount",
            "total_project_value",
            "amount",
            "total_amount",
            "fees_total",
            "goods_total",
            "goods_billable_total",
        ])
        .cost_keys(&["total_costs", "total_billable_costs", "billable_costs"])
}

/// May this person track time on this project? (Line 43.)
/// No members = everybody who may log time on the project; with members, only they.
pub fn may_track(c: &rusqlite::Connection, user_id: i64, project_id: i64) -> Result<bool> {
    store::may_track(c, user_id, project_id)
}

twb_core::export_types!(
    "projects",
    store::Project,
    api::ProjectInput,
    api::ProjectChange,
    store::ProjectMember,
    store::MemberInput,
    extras::Attachment,
    extras::Milestone,
    views::Pagination,
    views::TimeEntryRow,
    views::TaskRow,
    views::CommentRow,
    views::UserTotal,
    views::ProjectDetail,
    views::Health,
    views::Burndown,
    views::Dashboard,
    views::DayGroup,
    views::EntriesOverview,
    api::ClientOption,
    api::CustomFieldDef,
    api::PersonOption,
    api::ExpenseCategoryOption,
    twb_prices::projectcosts::ProjectCost,
    twb_prices::fees::Fee,
    twb_prices::lines::RateOverride,
    twb_core::Page<store::Project>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "projects");
    }
}
