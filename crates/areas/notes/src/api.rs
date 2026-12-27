//! The doors of `notes`: comments and attachments, custom field definitions, link templates and tags.

use serde::Deserialize;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::files::Rules;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, ListQuery, Path, Query, Result, Upload};

use crate::comments::{self, NewComment, TargetQuery};
use crate::custom_fields::{self, EditDefinition, NewDefinition};
use crate::link_templates::{self, EditTemplate, NewTemplate};
use crate::tags;

/// What a comment attachment may be: the old list and 10 MB.
const COMMENT_FILES: Rules = Rules {
    max_bytes: 10 * 1024 * 1024,
    extensions: &[
        "png", "jpg", "jpeg", "gif", "pdf", "doc", "docx", "txt", "xls", "xlsx", "zip", "rar",
    ],
};

fn flag(text: Option<&str>, default: bool) -> bool {
    match text.map(|s| s.trim().to_ascii_lowercase()) {
        Some(s) if s == "true" || s == "1" => true,
        Some(s) if s == "false" || s == "0" => false,
        _ => default,
    }
}

// ---------------- Comments ----------------

#[derive(Debug, Deserialize)]
pub struct CommentsQuery {
    project_id: Option<i64>,
    task_id: Option<i64>,
    quote_id: Option<i64>,
    include_replies: Option<String>,
    include_internal: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct CommentInput {
    pub content: String,
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub task_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub quote_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub is_internal: Option<bool>,
}

#[derive(Debug, Deserialize, TS)]
pub struct CommentChange {
    #[serde(default)]
    #[ts(optional)]
    pub content: Option<String>,
}

pub async fn comments_list(c: Ctx, Query(q): Query<CommentsQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let count = [q.project_id, q.task_id, q.quote_id]
        .into_iter()
        .filter(|x| x.is_some())
        .count();
    if count == 0 {
        return Err(Error::invalid(
            "project_id, task_id, or quote_id is required",
        ));
    }
    if count > 1 {
        return Err(Error::invalid("Cannot specify multiple targets"));
    }
    let target = TargetQuery {
        project_id: q.project_id,
        task_id: q.task_id,
        quote_id: q.quote_id,
        include_replies: flag(q.include_replies.as_deref(), true),
        include_internal: flag(q.include_internal.as_deref(), true),
    };
    let comments = c.read(move |r| comments::list(r, &user, target)).await?;
    Ok(Json(json!({ "success": true, "comments": comments })))
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    limit: Option<i64>,
}

pub async fn comments_recent(c: Ctx, Query(q): Query<LimitQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let limit = q.limit.unwrap_or(10);
    let comments = c.read(move |r| comments::recent(r, &user, limit)).await?;
    Ok(Json(json!({ "success": true, "comments": comments })))
}

pub async fn comments_by_user(
    c: Ctx,
    Path(user_id): Path<i64>,
    Query(q): Query<LimitQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin && user.id != user_id {
        return Err(Error::forbidden());
    }
    let limit = q.limit;
    let comments = c
        .read(move |r| comments::by_user(r, user_id, limit))
        .await?;
    Ok(Json(json!({ "success": true, "comments": comments })))
}

pub async fn comment_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let comment = c
        .read(move |r| {
            let comment = comments::get(r, id)?;
            if !comments::can_access(
                r,
                &user,
                comment.project_id,
                comment.task_id,
                comment.quote_id,
            )? {
                return Err(Error::not_found("Comment not found"));
            }
            Ok(comment)
        })
        .await?;
    Ok(Json(json!({ "success": true, "comment": comment })))
}

pub async fn comment_create(
    c: Ctx,
    Json(input): Json<CommentInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let actor_name = user.display_name().to_owned();
    let comment = c
        .write(move |tx| {
            comments::create(
                tx,
                &user,
                NewComment {
                    content: input.content,
                    project_id: input.project_id,
                    task_id: input.task_id,
                    quote_id: input.quote_id,
                    parent_id: input.parent_id,
                    is_internal: input.is_internal,
                },
            )
        })
        .await?;
    // Tell mentioned people by browser push (old notify_mentioned_users; best-effort).
    let push_target = {
        let comment_for_push = comment.clone();
        match c
            .read(move |r| comments::mention_push(r, &comment_for_push, &actor_name))
            .await
        {
            Ok(target) => target,
            Err(error) => {
                // The comment is already saved: a failed read must not make a retry duplicate it.
                tracing::warn!("mention push lookup failed: {error}");
                None
            }
        }
    };
    if let Some(target) = push_target {
        let users: Vec<i64> = target
            .get("users")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        let note = target.get("note").cloned().unwrap_or(Value::Null);
        for uid in users {
            if let Err(error) = twb_core::push::send_to_user(&c.app, uid, &note).await {
                tracing::warn!("mention push for user {uid} failed: {error}");
            }
        }
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Comment created successfully",
            "comment": comment,
            "comment_id": comment.id,
            "user_id": comment.user_id,
            "project_id": comment.project_id,
            "task_id": comment.task_id,
            "quote_id": comment.quote_id,
        })),
    ))
}

pub async fn comment_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<CommentChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let content = input.content.unwrap_or_default();
    let comment = c
        .write(move |tx| comments::update(tx, &user, id, &content))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Comment updated successfully",
        "comment": comment,
    })))
}

pub async fn comment_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let files = c.write(move |tx| comments::delete(tx, &user, id)).await?;
    for path in files {
        let _ = c.app.files().delete(&path).await;
    }
    Ok(Json(json!({
        "success": true,
        "message": "Comment deleted successfully",
    })))
}

pub async fn attachment_upload(
    c: Ctx,
    Path(id): Path<i64>,
    upload: Upload,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let checker = user.clone();
    let can_edit = c
        .read(move |r| {
            let comment = comments::get(r, id)?;
            if !comments::can_access(
                r,
                &checker,
                comment.project_id,
                comment.task_id,
                comment.quote_id,
            )? {
                return Err(Error::not_found("Comment not found"));
            }
            Ok(comments::can_edit(&comment, &checker))
        })
        .await?;
    if !can_edit {
        return Err(Error::forbidden());
    }
    let mut files = upload.files;
    let Some(pos) = files.iter().position(|f| f.field == "file") else {
        return Err(Error::field("file", "No file provided"));
    };
    let file = files.swap_remove(pos);
    if file.name.trim().is_empty() {
        return Err(Error::field("file", "No file selected"));
    }
    let stored = c
        .app
        .files()
        .save(
            "comment_attachments",
            &file.name,
            &file.bytes,
            COMMENT_FILES,
        )
        .await?;
    let path = stored.path.clone();
    let written = c
        .write(move |tx| comments::add_attachment(tx, id, user.id, &stored))
        .await;
    match written {
        Ok(attachment) => Ok((
            StatusCode::CREATED,
            Json(json!({
                "success": true,
                "message": "Attachment uploaded successfully",
                "attachment": attachment,
            })),
        )),
        Err(e) => {
            let _ = c.app.files().delete(&path).await;
            Err(e)
        }
    }
}

pub async fn attachment_download(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    let (record, comment) = c.read(move |r| comments::attachment_comment(r, id)).await?;
    let allowed = c
        .read(move |r| {
            comments::can_access(
                r,
                &user,
                comment.project_id,
                comment.task_id,
                comment.quote_id,
            )
        })
        .await?;
    if !allowed {
        return Err(Error::not_found("Attachment not found"));
    }
    c.app
        .files()
        .download(&record.file_path, &record.attachment.original_filename)
        .await
}

pub async fn attachment_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let path = c
        .write(move |tx| comments::delete_attachment(tx, &user, id))
        .await?;
    let _ = c.app.files().delete(&path).await;
    Ok(Json(json!({
        "success": true,
        "message": "Attachment deleted successfully",
    })))
}

// ---------------- Custom field definitions ----------------

#[derive(Debug, Deserialize)]
pub struct DefinitionQuery {
    entity_type: Option<String>,
    active: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct DefinitionInput {
    pub field_key: String,
    pub label: String,
    #[serde(default)]
    #[ts(optional)]
    pub entity_type: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_mandatory: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub order: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct DefinitionChange {
    #[serde(default)]
    #[ts(optional)]
    pub field_key: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub entity_type: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub label: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_mandatory: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub order: Option<i64>,
}

pub async fn definitions_list(
    c: Ctx,
    Query(query): Query<ListQuery>,
    Query(extra): Query<DefinitionQuery>,
) -> Result<Json<Value>> {
    let active = extra.active.as_deref().and_then(|s| match s.trim() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    });
    let entity_type = extra.entity_type;
    let page = c
        .read(move |r| custom_fields::page(r, &query, entity_type.as_deref(), active))
        .await?;
    Ok(Json(page.also_as("definitions")?))
}

pub async fn definition_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let definition = c.read(move |r| custom_fields::get(r, id)).await?;
    Ok(Json(json!({ "definition": definition })))
}

pub async fn definition_create(
    c: Ctx,
    Json(input): Json<DefinitionInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let definition = c
        .write(move |tx| {
            custom_fields::create(
                tx,
                &user,
                NewDefinition {
                    field_key: input.field_key,
                    entity_type: input.entity_type,
                    label: input.label,
                    description: input.description,
                    is_mandatory: input.is_mandatory,
                    is_active: input.is_active,
                    order: input.order,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Custom field definition created successfully",
            "definition": definition,
        })),
    ))
}

pub async fn definition_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<DefinitionChange>,
) -> Result<Json<Value>> {
    let edit = EditDefinition {
        field_key: input.field_key,
        entity_type: input.entity_type,
        label: input.label,
        description: input.description,
        is_mandatory: input.is_mandatory,
        is_active: input.is_active,
        order: input.order,
    };
    let definition = c
        .write(move |tx| custom_fields::update(tx, id, edit))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Custom field definition updated successfully",
        "definition": definition,
    })))
}

pub async fn definition_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let removed = c.write(move |tx| custom_fields::delete(tx, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": format!("Custom field definition deleted successfully. The field was removed from {removed} client(s)."),
        "removed_from_clients": removed,
    })))
}

// ---------------- Link templates ----------------

#[derive(Debug, Deserialize)]
pub struct TemplateQuery {
    field_key: Option<String>,
    active: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct LinkTemplateInput {
    pub name: String,
    pub url_template: String,
    pub field_key: String,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub icon: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub order: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct LinkTemplateChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub url_template: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub icon: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub field_key: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub order: Option<i64>,
}

pub async fn templates_list(
    c: Ctx,
    Query(query): Query<ListQuery>,
    Query(extra): Query<TemplateQuery>,
) -> Result<Json<Value>> {
    let active = extra.active.as_deref().and_then(|s| match s.trim() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    });
    let field_key = extra.field_key;
    let page = c
        .read(move |r| link_templates::page(r, &query, field_key.as_deref(), active))
        .await?;
    Ok(Json(page.also_as("link_templates")?))
}

pub async fn template_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let template = c.read(move |r| link_templates::get(r, id)).await?;
    Ok(Json(json!({ "link_template": template })))
}

pub async fn template_create(
    c: Ctx,
    Json(input): Json<LinkTemplateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let template = c
        .write(move |tx| {
            link_templates::create(
                tx,
                &user,
                NewTemplate {
                    name: input.name,
                    description: input.description,
                    url_template: input.url_template,
                    icon: input.icon,
                    field_key: input.field_key,
                    is_active: input.is_active,
                    order: input.order,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Link template created successfully",
            "link_template": template,
        })),
    ))
}

pub async fn template_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<LinkTemplateChange>,
) -> Result<Json<Value>> {
    let edit = EditTemplate {
        name: input.name,
        description: input.description,
        url_template: input.url_template,
        icon: input.icon,
        field_key: input.field_key,
        is_active: input.is_active,
        order: input.order,
    };
    let template = c
        .write(move |tx| link_templates::update(tx, id, edit))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Link template updated successfully",
        "link_template": template,
    })))
}

pub async fn template_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    c.write(move |tx| link_templates::delete(tx, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Link template deleted successfully",
    })))
}

// ---------------- Tags ----------------

pub async fn tags_list(c: Ctx, Query(q): Query<LimitQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let limit = q.limit;
    let list = c.read(move |r| tags::recent(r, user.id, limit)).await?;
    Ok(Json(json!({ "tags": list })))
}
