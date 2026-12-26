//! The doors of the projects area. Old doors: `/api/v1/projects`, `/api/projects`,
//! `/projects` pages and the `/api/v1/rate-overrides` / project cost API.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::files::Rules as FileRules;
use twb_core::table::{Cell, Column, ExportFormat, Table};
use twb_core::{
    Audience,Change, Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result, Upload};

use crate::extras;
use crate::rules::{self, BillingType, Status};
use crate::store::{self, Edit, Filters, NewProject, Project};
use crate::views::{self, Pagination};

// ---------------------------------------------------------------------------
// Shared input helpers
// ---------------------------------------------------------------------------

/// Not sent: stays. `null`: removed.
fn sent<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn flag(value: Option<&String>) -> bool {
    value.is_some_and(|v| {
        let v = v.trim().to_ascii_lowercase();
        matches!(v.as_str(), "true" | "1" | "on" | "yes")
    })
}

fn filters_from(params: &HashMap<String, String>) -> Result<Filters> {
    let mut filters = Filters {
        status: Some(
            params
                .get("status")
                .cloned()
                .unwrap_or_else(|| "active".to_owned()),
        ),
        client_id: params
            .get("client_id")
            .and_then(|v| v.trim().parse::<i64>().ok()),
        client: params.get("client").cloned(),
        favorites: flag(params.get("favorites")),
        billing_type: match params.get("billing_type").or_else(|| params.get("type")) {
            Some(text) if !text.trim().is_empty() => Some(BillingType::parse(text)?),
            _ => None,
        },
        custom_fields: Vec::new(),
    };
    for (key, value) in params {
        if let Some(field) = key.strip_prefix("custom_field_")
            && !value.trim().is_empty()
        {
            filters
                .custom_fields
                .push((field.to_owned(), value.trim().to_owned()));
        }
    }
    Ok(filters)
}

fn pagination_json(page: &twb_core::Page<Project>) -> Value {
    let pag = Pagination::of(page.page, page.per_page, page.total);
    json!({
        "page": pag.page,
        "per_page": pag.per_page,
        "total": pag.total,
        "pages": pag.pages,
        "has_next": pag.has_next,
        "has_prev": pag.has_prev,
        "next_page": pag.next_page,
        "prev_page": pag.prev_page,
    })
}

// ---------------------------------------------------------------------------
// Project list and detail
// ---------------------------------------------------------------------------

pub async fn list(
    c: Ctx,
    Query(params): Query<HashMap<String, String>>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let filters = filters_from(&params)?;
    query.per_page = Some(query.per_page.unwrap_or(50).min(100));
    let page = c
        .read(move |r| store::page(r, &user, &filters, &query))
        .await?;
    let pagination = pagination_json(&page);
    let mut value = page.also_as("projects")?;
    value["pagination"] = pagination;
    Ok(Json(value))
}

pub async fn get(
    c: Ctx,
    Path(id): Path<i64>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = params
        .get("page")
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(1);
    let per_page = params
        .get("per_page")
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(50);
    let detail = c
        .read(move |r| views::detail(r, &user, id, page, per_page))
        .await?;
    Ok(Json(serde_json::to_value(detail)?))
}

pub async fn trackable(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let projects = c.read(move |r| store::trackable(r, &user)).await?;
    Ok(Json(json!({ "projects": projects })))
}

// ---------------------------------------------------------------------------
// Create and update
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, TS)]
pub struct ProjectInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub client_id: Option<i64>,
    #[serde(default)]
    pub quote_id: Option<i64>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub billing_type: Option<String>,
    #[serde(default)]
    pub billable: Option<bool>,
    #[serde(default)]
    pub is_fixed_fee: Option<bool>,
    #[serde(default)]
    pub hourly_rate: Option<Dec4>,
    #[serde(default)]
    pub billing_ref: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub estimated_hours: Option<Dec4>,
    #[serde(default)]
    pub budget_amount: Option<Dec4>,
    #[serde(default)]
    pub budget_threshold_percent: Option<i64>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    #[ts(type = "Record<string, unknown> | null")]
    pub custom_fields: Option<Value>,
}

pub async fn create(c: Ctx, Json(input): Json<ProjectInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    if !(user.is_admin || user.can("create_projects")) {
        return Err(Error::forbidden());
    }
    let name = if input.name.trim().is_empty() {
        return Err(Error::field("name", "Project name is required"));
    } else {
        input.name
    };
    let billing_type = match input.billing_type.as_deref() {
        Some(text) if !text.trim().is_empty() => Some(BillingType::parse(text)?),
        _ => None,
    };
    let status = match input.status.as_deref() {
        Some(text) if !text.trim().is_empty() => Some(Status::parse(text)?),
        _ => None,
    };
    let new = NewProject {
        name,
        client_id: input.client_id,
        quote_id: input.quote_id,
        description: input.description,
        billing_type,
        billable: input.billable,
        is_fixed_fee: input.is_fixed_fee,
        hourly_rate: input.hourly_rate,
        billing_ref: input.billing_ref,
        code: input.code,
        status,
        estimated_hours: input.estimated_hours,
        budget_amount: input.budget_amount,
        budget_threshold_percent: input.budget_threshold_percent,
        color: input.color,
        custom_fields: input.custom_fields,
    };
    let project = c.write(move |tx| store::create(tx, &user, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Project created successfully", "project": project})),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct ProjectChange {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub client_id: Option<i64>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    #[serde(default)]
    pub billing_type: Option<String>,
    #[serde(default)]
    pub billable: Option<bool>,
    #[serde(default)]
    pub is_fixed_fee: Option<bool>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub hourly_rate: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub billing_ref: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub code: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub estimated_hours: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub budget_amount: Option<Option<Dec4>>,
    #[serde(default)]
    pub budget_threshold_percent: Option<i64>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub color: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    #[ts(type = "Record<string, unknown> | null")]
    pub custom_fields: Option<Option<Value>>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub quote_id: Option<Option<i64>>,
    #[serde(default)]
    pub archive_reason: Option<String>,
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ProjectChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let billing_type = match input.billing_type.as_deref() {
        Some(text) if !text.trim().is_empty() => Some(BillingType::parse(text)?),
        _ => None,
    };
    let status = match input.status.as_deref() {
        Some(text) if !text.trim().is_empty() => Some(Status::parse(text)?),
        _ => None,
    };
    let edit = Edit {
        name: input.name,
        client_id: input.client_id,
        description: input.description,
        billing_type,
        billable: input.billable,
        is_fixed_fee: input.is_fixed_fee,
        status,
        hourly_rate: input.hourly_rate,
        billing_ref: input.billing_ref,
        code: input.code,
        estimated_hours: input.estimated_hours,
        budget_amount: input.budget_amount,
        budget_threshold_percent: input.budget_threshold_percent,
        color: input.color,
        custom_fields: input.custom_fields,
        quote_id: input.quote_id,
        archive_reason: input.archive_reason,
    };
    let project = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    Ok(Json(
        json!({"message": "Project updated successfully", "project": project}),
    ))
}

// ---------------------------------------------------------------------------
// Status, archive, delete, bulk, favorites, duplicate, members
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ReasonBody {
    #[serde(default)]
    pub reason: Option<String>,
}

pub async fn archive_api(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let project = c
        .write(move |tx| store::archive(tx, &user, id, Some("Archived via API".to_owned())))
        .await?;
    Ok(Json(
        json!({"message": "Project archived successfully", "project": project}),
    ))
}

pub async fn archive(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<ReasonBody>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let project = c
        .write(move |tx| store::archive(tx, &user, id, body.reason))
        .await?;
    Ok(Json(
        json!({"message": "Project archived successfully", "project": project}),
    ))
}

pub async fn unarchive(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let project = c.write(move |tx| store::unarchive(tx, &user, id)).await?;
    Ok(Json(
        json!({"message": "Project unarchived successfully", "project": project}),
    ))
}

pub async fn activate(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let project = c
        .write(move |tx| store::set_status(tx, &user, id, Status::Active))
        .await?;
    Ok(Json(
        json!({"message": "Project activated successfully", "project": project}),
    ))
}

pub async fn deactivate(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let project = c
        .write(move |tx| store::set_status(tx, &user, id, Status::Inactive))
        .await?;
    Ok(Json(
        json!({"message": "Project marked as inactive", "project": project}),
    ))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Project deleted successfully"})))
}

fn ids_from(body: &Value) -> Vec<i64> {
    let value = body
        .get("project_ids")
        .or_else(|| body.get("project_ids[]"))
        .or_else(|| body.get("ids"));
    let Some(list) = value.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| match v {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        })
        .collect()
}

pub async fn bulk_delete(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !(user.is_admin
        || user.can_any(&[
            "delete_projects",
            "delete_all_projects",
            "delete_own_projects",
        ]))
    {
        return Err(Error::forbidden());
    }
    let ids = ids_from(&body);
    if ids.is_empty() {
        return Err(Error::field(
            "project_ids",
            "No projects selected for deletion",
        ));
    }
    let (deleted_count, skipped_count, errors) = c
        .write(move |tx| {
            let mut deleted = 0i64;
            let mut skipped = 0i64;
            let mut errors: Vec<String> = Vec::new();
            for id in ids {
                let name: Option<String> = tx
                    .query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
                        x.get(0)
                    })
                    .ok();
                match store::delete(tx, &user, id) {
                    Ok(()) => deleted += 1,
                    Err(e) if e.status == StatusCode::NOT_FOUND => {
                        if name.is_none() {
                            continue;
                        }
                        skipped += 1;
                        errors.push(format!("'{id}': {}", e.message));
                    }
                    Err(e) if e.status == StatusCode::FORBIDDEN => {
                        skipped += 1;
                        errors.push(format!(
                            "'{}': Permission denied",
                            name.unwrap_or_else(|| id.to_string())
                        ));
                    }
                    Err(e) if e.status == StatusCode::BAD_REQUEST => {
                        skipped += 1;
                        errors.push(format!(
                            "'{}': {}",
                            name.unwrap_or_else(|| id.to_string()),
                            e.message
                        ));
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok((deleted, skipped, errors))
        })
        .await?;
    Ok(Json(json!({
        "deleted_count": deleted_count,
        "skipped_count": skipped_count,
        "errors": errors,
    })))
}

#[derive(Debug, Deserialize)]
pub struct BulkStatusBody {
    #[serde(default)]
    pub project_ids: Vec<i64>,
    #[serde(rename = "project_ids[]", default)]
    pub project_ids_brackets: Vec<i64>,
    #[serde(default)]
    pub new_status: Option<String>,
    #[serde(default)]
    pub archive_reason: Option<String>,
}

pub async fn bulk_status_change(c: Ctx, Json(body): Json<BulkStatusBody>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !(user.is_admin
        || user.can_any(&["edit_projects", "edit_all_projects", "edit_own_projects"]))
    {
        return Err(Error::forbidden());
    }
    let mut ids = body.project_ids;
    ids.extend(body.project_ids_brackets);
    if ids.is_empty() {
        return Err(Error::field("project_ids", "No projects selected"));
    }
    let new_status = body
        .new_status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("new_status", "Invalid status"))?;
    let status = Status::parse(new_status)?;
    let reason = rules::clean_text(body.archive_reason);
    let (updated_count, errors) = c
        .write(move |tx| {
            let mut updated = 0i64;
            let mut errors: Vec<String> = Vec::new();
            for id in ids {
                let name: Option<String> = tx
                    .query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
                        x.get(0)
                    })
                    .ok();
                let Some(name) = name else {
                    continue;
                };
                let result = if status == Status::Archived {
                    store::archive(tx, &user, id, reason.clone())
                } else {
                    store::set_status(tx, &user, id, status)
                };
                match result {
                    Ok(_) => updated += 1,
                    Err(e) if e.status == StatusCode::FORBIDDEN => {
                        errors.push(format!("'{name}': Permission denied"));
                    }
                    Err(e) => errors.push(format!("'{name}': {}", e.message)),
                }
            }
            Ok((updated, errors))
        })
        .await?;
    Ok(Json(json!({
        "updated_count": updated_count,
        "errors": errors,
    })))
}

async fn set_favorite(c: Ctx, id: i64, on: bool) -> Result<Json<Value>> {
    let user = c.user()?;
    let message = c
        .write(move |tx| {
            let raw = store::visible(tx, &user, id)?;
            let exists: i64 = tx.query_row(
                "SELECT count(*) FROM user_favorite_projects WHERE user_id = ?1 AND project_id = ?2",
                [user.id, id],
                |x| x.get(0),
            )?;
            if on {
                if exists > 0 {
                    return Ok(json!({"success": false, "message": "Project is already in favorites"}));
                }
                tx.execute(
                    "INSERT INTO user_favorite_projects (user_id, project_id, created_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![user.id, id, tx.now()],
                )?;
                tx.log(
                    Change::new("favorited", "project", id, &raw.name)
                        .describe(format!("Added project \"{}\" to favorites", raw.name)),
                )?;
                tx.event_for("project.favorited", json!({"id": id, "project_id": id}), &Audience::new().user(user.id).project(id))?;
                Ok(json!({"success": true, "message": "Project added to favorites"}))
            } else {
                if exists == 0 {
                    return Ok(json!({"success": false, "message": "Project is not in favorites"}));
                }
                tx.execute(
                    "DELETE FROM user_favorite_projects WHERE user_id = ?1 AND project_id = ?2",
                    [user.id, id],
                )?;
                tx.log(
                    Change::new("unfavorited", "project", id, &raw.name)
                        .describe(format!("Removed project \"{}\" from favorites", raw.name)),
                )?;
                tx.event_for("project.unfavorited", json!({"id": id, "project_id": id}), &Audience::new().user(user.id).project(id))?;
                Ok(json!({"success": true, "message": "Project removed from favorites"}))
            }
        })
        .await?;
    Ok(Json(message))
}

pub async fn favorite(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    set_favorite(c, id, true).await
}

pub async fn unfavorite(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    set_favorite(c, id, false).await
}

pub async fn duplicate(c: Ctx, Path(id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let project = c.write(move |tx| store::duplicate(tx, &user, id)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Project duplicated successfully", "project": project})),
    ))
}

#[derive(Debug, Deserialize)]
pub struct MembersBody {
    #[serde(default)]
    pub members: Vec<store::MemberInput>,
}

pub async fn list_members(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            store::members(r, id)
        })
        .await?;
    Ok(Json(json!({ "members": list })))
}

pub async fn set_members(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<MembersBody>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .write(move |tx| store::set_members(tx, &user, id, &body.members))
        .await?;
    Ok(Json(json!({ "members": list })))
}

// ---------------------------------------------------------------------------
// Health, burn-down, dashboard, overview, reprice
// ---------------------------------------------------------------------------

pub async fn health(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let health = c.read(move |r| views::health(r, &user, id)).await?;
    Ok(Json(json!({ "health": health })))
}

pub async fn burndown(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let data = c.read(move |r| views::burndown(r, &user, id)).await?;
    Ok(Json(serde_json::to_value(data)?))
}

pub async fn dashboard(
    c: Ctx,
    Path(id): Path<i64>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let period = params
        .get("period")
        .cloned()
        .unwrap_or_else(|| "all".to_owned());
    let data = c
        .read(move |r| views::dashboard(r, &user, id, &period))
        .await?;
    Ok(Json(serde_json::to_value(data)?))
}

pub async fn entries_overview(
    c: Ctx,
    Path(id): Path<i64>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let start = params
        .get("start_date")
        .and_then(|v| Date::parse(v.trim()).ok());
    let end = params
        .get("end_date")
        .and_then(|v| Date::parse(v.trim()).ok());
    let data = c
        .read(move |r| views::entries_overview(r, &user, id, start, end))
        .await?;
    Ok(Json(serde_json::to_value(data)?))
}

// ---------------------------------------------------------------------------
// Milestones
// ---------------------------------------------------------------------------

pub async fn list_milestones(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            extras::list_milestones(r, id, r.today()?)
        })
        .await?;
    Ok(Json(json!({ "milestones": list })))
}

pub async fn create_milestone(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let milestone = c
        .write(move |tx| extras::create_milestone(tx, &user, id, &body))
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "milestone": milestone }))))
}

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

pub async fn list_attachments(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            extras::list_attachments(r, id)
        })
        .await?;
    Ok(Json(json!({ "attachments": list })))
}

const ATTACHMENT_RULES: FileRules = FileRules {
    max_bytes: 10 * 1024 * 1024,
    extensions: rules::ATTACHMENT_EXTENSIONS,
};

pub async fn upload_attachment(
    c: Ctx,
    Path(id): Path<i64>,
    upload: Upload,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    // Access first, before the file is written.
    let access_user = user.clone();
    let project = c.read(move |r| store::visible(r, &access_user, id)).await?;
    if !store::can_edit(&user, project.created_by) {
        return Err(Error::forbidden());
    }
    let Some(file) = upload
        .files
        .iter()
        .find(|f| f.field == "file")
        .or_else(|| upload.files.first())
    else {
        return Err(Error::field("file", "No file provided"));
    };
    if file.name.trim().is_empty() {
        return Err(Error::field("file", "No file selected"));
    }
    let stored = c
        .app
        .files()
        .save(
            "project_attachments",
            &file.name,
            &file.bytes,
            ATTACHMENT_RULES,
        )
        .await?;
    let data: Value = upload
        .fields
        .get("data")
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null);
    let description = upload.fields.get("description").cloned().or_else(|| {
        data.get("description")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    });
    let visible_text = upload.fields.get("is_visible_to_client").cloned();
    let visible = match visible_text.as_deref() {
        Some(v) => {
            let v = v.trim().to_ascii_lowercase();
            matches!(v.as_str(), "true" | "1" | "on" | "yes")
        }
        None => match data.get("is_visible_to_client") {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => {
                let s = s.trim().to_ascii_lowercase();
                matches!(s.as_str(), "true" | "1" | "on" | "yes")
            }
            _ => false,
        },
    };
    let original = stored.name.clone();
    let path = stored.path.clone();
    let size = stored.size as i64;
    let mime = stored.mime.to_owned();
    let result = c
        .write(move |tx| {
            extras::insert_attachment(
                tx,
                &user,
                id,
                extras::NewAttachment {
                    filename: &path,
                    original_filename: &original,
                    file_path: &path,
                    file_size: size,
                    mime_type: Some(&mime),
                    description,
                    is_visible_to_client: visible,
                },
            )
        })
        .await;
    match result {
        Ok(attachment) => Ok((
            StatusCode::CREATED,
            Json(json!({"message": "Attachment uploaded successfully", "attachment": attachment})),
        )),
        Err(e) => {
            let _ = c.app.files().delete(&stored.path).await;
            Err(e)
        }
    }
}

pub async fn download_attachment(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    let found = c
        .read(move |r| {
            let Some((project_id, file_path, original)) = extras::attachment_path(r, id)? else {
                return Err(Error::not_found("Attachment not found"));
            };
            store::visible(r, &user, project_id)?;
            Ok((file_path, original))
        })
        .await?;
    c.app.files().download(&found.0, &found.1).await
}

pub async fn delete_attachment(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let (_, path) = c
        .write(move |tx| extras::delete_attachment(tx, &user, id))
        .await?;
    if !path.is_empty() {
        let _ = c.app.files().delete(&path).await;
    }
    Ok(Json(json!({"message": "Attachment deleted successfully"})))
}

// ---------------------------------------------------------------------------
// Choices of the screens: clients, custom fields and people
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientOption {
    pub id: i64,
    pub name: String,
    pub billable: bool,
    pub default_hourly_rate: Option<Dec4>,
}

pub async fn clients(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| {
            let scope = user.scope(r)?;
            let cond = scope.clients("c.id");
            let mut q = r.prepare(&format!(
                "SELECT c.id, c.name, c.billable, c.default_hourly_rate FROM clients c
                 WHERE c.status = 'active' AND {cond} ORDER BY c.name"
            ))?;
            let rows = q.query_map([], |x| {
                Ok(ClientOption {
                    id: x.get(0)?,
                    name: x.get(1)?,
                    billable: x.get(2)?,
                    default_hourly_rate: x.get(3)?,
                })
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(json!({ "clients": list })))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CustomFieldDef {
    pub id: i64,
    pub field_key: String,
    pub label: String,
    pub description: Option<String>,
    pub is_mandatory: bool,
    pub order: i64,
}

pub async fn custom_fields(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| {
            if !(user.is_admin
                || user.can_any(&["view_projects", "view_all_projects", "view_own_projects"]))
            {
                return Err(Error::forbidden());
            }
            let mut q = r.prepare(
                "SELECT id, field_key, label, description, is_mandatory, \"order\" FROM custom_field_definitions
                 WHERE entity_type = 'project' AND is_active = 1 ORDER BY \"order\", id",
            )?;
            let rows = q.query_map([], |x| {
                Ok(CustomFieldDef {
                    id: x.get(0)?,
                    field_key: x.get(1)?,
                    label: x.get(2)?,
                    description: x.get(3)?,
                    is_mandatory: x.get(4)?,
                    order: x.get(5)?,
                })
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(json!({ "custom_fields": list })))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PersonOption {
    pub id: i64,
    pub username: String,
    pub name: String,
}

pub async fn people(c: Ctx) -> Result<Json<Value>> {
    let _user = c.user()?;
    let list = c
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, username, coalesce(nullif(trim(full_name), ''), username) FROM users
                 WHERE is_active = 1 ORDER BY username LIMIT 500",
            )?;
            let rows = q.query_map([], |x| {
                Ok(PersonOption {
                    id: x.get(0)?,
                    username: x.get(1)?,
                    name: x.get(2)?,
                })
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(json!({ "people": list })))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ExpenseCategoryOption {
    pub id: i64,
    pub name: String,
    pub code: Option<String>,
}

pub async fn expense_categories(c: Ctx) -> Result<Json<Value>> {
    let _user = c.user()?;
    let list = c
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, name, code FROM expense_categories WHERE is_active = 1 ORDER BY name",
            )?;
            let rows = q.query_map([], |x| {
                Ok(ExpenseCategoryOption {
                    id: x.get(0)?,
                    name: x.get(1)?,
                    code: x.get(2)?,
                })
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(json!({ "expense_categories": list })))
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

pub async fn export(c: Ctx, Query(params): Query<HashMap<String, String>>) -> Result<Response> {
    let user = c.user()?;
    let filters = filters_from(&params)?;
    let zone_user = user.clone();
    let table = c
        .read(move |r| {
            let zone = r.zone_of(&zone_user)?;
            let mut all = Vec::new();
            let mut page = 1u32;
            loop {
                let query = ListQuery {
                    page: Some(page),
                    per_page: Some(100),
                    sort: params.get("sort").cloned(),
                    q: params.get("q").cloned(),
                };
                let result = store::page(r, &zone_user, &filters, &query)?;
                let done = result.items.len() < 100 || i64::from(page) * 100 >= result.total;
                all.extend(result.items);
                if done || page > 10_000 {
                    break;
                }
                page += 1;
            }
            let mut table = Table::new(
                "Projects",
                vec![
                    Column::new("id", "ID"),
                    Column::new("name", "Name"),
                    Column::new("code", "Code"),
                    Column::new("client", "Client"),
                    Column::new("description", "Description"),
                    Column::new("status", "Status"),
                    Column::new("billable", "Billable"),
                    Column::new("hourly_rate", "Hourly Rate").price(),
                    Column::new("budget_amount", "Budget Amount").price(),
                    Column::new("budget_threshold_percent", "Budget Threshold %"),
                    Column::new("estimated_hours", "Estimated Hours"),
                    Column::new("billing_ref", "Billing Reference"),
                    Column::new("created_at", "Created At"),
                    Column::new("updated_at", "Updated At"),
                ],
            );
            let local = |at: &twb_core::Instant| -> String {
                at.local(zone).format("%Y-%m-%d %H:%M:%S").to_string()
            };
            for p in &all {
                table.row(vec![
                    Cell::Int(p.id),
                    Cell::Text(p.name.clone()),
                    Cell::from(p.code.clone()),
                    Cell::Text(p.client.clone()),
                    Cell::from(p.description.clone()),
                    Cell::Text(p.status.as_str().to_owned()),
                    Cell::Text(if p.billable { "Yes" } else { "No" }.to_owned()),
                    p.hourly_rate.map(Cell::Number).unwrap_or(Cell::Empty),
                    p.budget_amount.map(Cell::Number).unwrap_or(Cell::Empty),
                    Cell::Int(p.budget_threshold_percent),
                    p.estimated_hours.map(Cell::Number).unwrap_or(Cell::Empty),
                    Cell::from(p.billing_ref.clone()),
                    Cell::Text(local(&p.created_at)),
                    Cell::Text(local(&p.updated_at)),
                ]);
            }
            Ok(table)
        })
        .await?;
    table.download(&user, ExportFormat::Csv, "projects_export", ',')
}
