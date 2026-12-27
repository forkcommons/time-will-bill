//! Area `notes`: comments with attachments and mentions, custom field definitions and link templates,
//! and the tags of time entries.

pub mod api;
pub mod comments;
pub mod custom_fields;
pub mod link_templates;
pub mod rules;
pub mod tags;

use twb_core::{Area, Need, Setting};

const ADMIN: Need = Need::perm("manage_settings").token("admin:all");

pub fn area() -> Area {
    Area::new("notes")
        .routes(|r| {
            r.get(
                "/api/v1/comments",
                Need::signed_in().token("read:comments"),
                api::comments_list,
            )
            .get(
                "/api/v1/comments/recent",
                Need::signed_in().token("read:comments"),
                api::comments_recent,
            )
            .get(
                "/api/v1/comments/user/{user_id}",
                Need::signed_in().token("read:comments"),
                api::comments_by_user,
            )
            .get(
                "/api/v1/comments/{id}",
                Need::signed_in().token("read:comments"),
                api::comment_get,
            )
            .post(
                "/api/v1/comments",
                Need::signed_in().token("write:comments"),
                api::comment_create,
            )
            .put(
                "/api/v1/comments/{id}",
                Need::signed_in().token("write:comments"),
                api::comment_update,
            )
            .patch(
                "/api/v1/comments/{id}",
                Need::signed_in().token("write:comments"),
                api::comment_update,
            )
            .delete(
                "/api/v1/comments/{id}",
                Need::signed_in().token("write:comments"),
                api::comment_delete,
            )
            .post(
                "/api/v1/comments/{id}/attachments",
                Need::signed_in().token("write:comments"),
                api::attachment_upload,
            )
            .get(
                "/api/v1/comments/attachments/{id}/download",
                Need::signed_in().token("read:comments"),
                api::attachment_download,
            )
            .delete(
                "/api/v1/comments/attachments/{id}",
                Need::signed_in().token("write:comments"),
                api::attachment_delete,
            )
            .get(
                "/api/v1/custom-field-definitions",
                ADMIN,
                api::definitions_list,
            )
            .get(
                "/api/v1/custom-field-definitions/{id}",
                ADMIN,
                api::definition_get,
            )
            .post(
                "/api/v1/custom-field-definitions",
                ADMIN,
                api::definition_create,
            )
            .put(
                "/api/v1/custom-field-definitions/{id}",
                ADMIN,
                api::definition_update,
            )
            .patch(
                "/api/v1/custom-field-definitions/{id}",
                ADMIN,
                api::definition_update,
            )
            .delete(
                "/api/v1/custom-field-definitions/{id}",
                ADMIN,
                api::definition_delete,
            )
            .get("/api/v1/link-templates", ADMIN, api::templates_list)
            .get("/api/v1/link-templates/{id}", ADMIN, api::template_get)
            .post("/api/v1/link-templates", ADMIN, api::template_create)
            .put("/api/v1/link-templates/{id}", ADMIN, api::template_update)
            .patch("/api/v1/link-templates/{id}", ADMIN, api::template_update)
            .delete("/api/v1/link-templates/{id}", ADMIN, api::template_delete)
            .get("/api/v1/tags", Need::signed_in(), api::tags_list)
        })
        .settings(&[
            Setting::text("other_employers_note", "", "Note about other employers").person(),
        ])
        .events(&[
            "comment.created",
            "comment.updated",
            "comment.deleted",
            "custom_field_definition.deleted",
        ])
        .project_delete("project.delete.comments", comments::delete_for_project)
}

twb_core::export_types!(
    "notes",
    comments::Comment,
    comments::CommentAttachment,
    api::CommentInput,
    api::CommentChange,
    custom_fields::Definition,
    api::DefinitionInput,
    api::DefinitionChange,
    link_templates::LinkTemplate,
    api::LinkTemplateInput,
    api::LinkTemplateChange,
    twb_core::Page<custom_fields::Definition>,
    twb_core::ListQuery,
);
