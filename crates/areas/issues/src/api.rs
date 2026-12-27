//! The doors of the issue area. The old API v1 doors (`/api/v1/issues`) keep their paths, fields
//! and status codes; the doors of the old screens live under `/api/v1/issues/...`.

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Ctx, Error, Json, Path, Query, Result};

use crate::rules;
use crate::store::{
    self, ApiChange, Issue, IssueOptions, IssueStats, NewIssue, ProjectOption, RelatedTask,
    ScreenEdit, ScreenFilter, UserOption,
};

fn forbidden(text: &str) -> Error {
    Error {
        message: text.to_owned(),
        ..Error::forbidden()
    }
}

// ---------------------------------------------------------------------------
// Input helpers that accept numbers or their text
// ---------------------------------------------------------------------------

fn one_id(value: Option<Value>) -> std::result::Result<Option<i64>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| "Enter a whole number.".to_owned()),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| "Enter a whole number.".to_owned()),
        _ => Err("Enter a whole number.".to_owned()),
    }
}

fn opt_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    one_id(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
}

fn sent_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<i64>>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(Some(one_id(value).map_err(de::Error::custom)?))
}

fn sent<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

fn query_id(raw: Option<&str>) -> Option<i64> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
}

// ---------------------------------------------------------------------------
// Old API v1
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct ApiListQuery {
    project_id: Option<String>,
    client_id: Option<String>,
    status: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

fn pagination(page: u32, per_page: u32, total: i64) -> Value {
    let per_page_i = i64::from(per_page);
    let pages = if total == 0 {
        0
    } else {
        (total + per_page_i - 1) / per_page_i
    };
    let has_next = i64::from(page) < pages;
    let has_prev = page > 1;
    json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": has_next,
        "has_prev": has_prev,
        "next_page": has_next.then_some(page + 1),
        "prev_page": has_prev.then_some(page - 1),
    })
}

pub async fn list(c: Ctx, Query(q): Query<ApiListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let project_id = query_id(q.project_id.as_deref());
    let client_id = query_id(q.client_id.as_deref());
    let status = q
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q.per_page.unwrap_or(50).clamp(1, 100);
    let (items, total) = c
        .read(move |r| {
            let scope = user.scope(r)?;
            if let Some(id) = project_id
                && !scope.allows_project(id)
            {
                return Err(Error::not_found("Project not found"));
            }
            if let Some(id) = client_id
                && !scope.allows_client(id)
            {
                return Err(Error::not_found("Client not found"));
            }
            store::api_list(
                r,
                &user,
                project_id,
                client_id,
                status.as_deref(),
                page,
                per_page,
            )
        })
        .await?;
    Ok(Json(json!({
        "issues": items,
        "pagination": pagination(page, per_page, total),
    })))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let issue = c
        .read(move |r| {
            let issue = store::get(r, id)?;
            let scope = user.scope(r)?;
            if !scope.allows_client(issue.client_id) {
                return Err(Error::not_found("Client not found"));
            }
            if let Some(project_id) = issue.project_id
                && !scope.allows_project(project_id)
            {
                return Err(Error::not_found("Project not found"));
            }
            Ok(issue)
        })
        .await?;
    Ok(Json(json!({ "issue": issue })))
}

#[derive(Debug, Deserialize, TS)]
pub struct ApiIssueInput {
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub client_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub task_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub submitted_by_client: Option<bool>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
}

pub async fn create(c: Ctx, Json(input): Json<ApiIssueInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    if input.title.as_deref().unwrap_or("").trim().is_empty() {
        return Err(Error::field("title", "title is required"));
    }
    let client_id = input
        .client_id
        .ok_or_else(|| Error::field("client_id", "client_id is required"))?;
    let title = input.title.unwrap_or_default();
    let issue = c
        .write(move |tx| {
            let scope = user.scope(tx)?;
            if !scope.allows_client(client_id) {
                return Err(Error::not_found("Client not found"));
            }
            if !store::can_edit_client(tx, &user, client_id)? {
                return Err(forbidden("You do not have permission to edit this client"));
            }
            if let Some(project_id) = input.project_id {
                if !scope.allows_project(project_id) {
                    return Err(Error::not_found("Project not found"));
                }
                if !store::can_edit_project(tx, &user, project_id)? {
                    return Err(forbidden("You do not have permission to edit this project"));
                }
            }
            store::create(
                tx,
                NewIssue {
                    client_id,
                    project_id: input.project_id,
                    task_id: input.task_id,
                    title,
                    description: input.description,
                    status: input.status.unwrap_or_else(|| "open".to_owned()),
                    priority: input.priority.unwrap_or_else(|| "medium".to_owned()),
                    submitted_by_client: input.submitted_by_client.unwrap_or(false),
                    client_submitter_name: None,
                    client_submitter_email: None,
                    assigned_to: input.assigned_to,
                    created_by: Some(user.id),
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Issue created successfully", "issue": issue})),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct ApiIssueChange {
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    /// Absent: stays. `null`: removed.
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    #[ts(type = "string | null")]
    pub description: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "sent_id")]
    #[ts(optional)]
    #[ts(type = "number | null")]
    pub project_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub client_id: Option<i64>,
    #[serde(default, deserialize_with = "sent_id")]
    #[ts(optional)]
    #[ts(type = "number | null")]
    pub assigned_to: Option<Option<i64>>,
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ApiIssueChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let issue = c
        .write(move |tx| {
            let old = store::get(tx, id)?;
            let scope = user.scope(tx)?;
            if !scope.allows_client(old.client_id) {
                return Err(Error::not_found("Client not found"));
            }
            if !store::can_edit_client(tx, &user, old.client_id)? {
                return Err(forbidden("You do not have permission to edit this client"));
            }
            if let Some(project_id) = old.project_id {
                if !scope.allows_project(project_id) {
                    return Err(Error::not_found("Project not found"));
                }
                if !store::can_edit_project(tx, &user, project_id)? {
                    return Err(forbidden("You do not have permission to edit this project"));
                }
            }
            let target_client = input.client_id.unwrap_or(old.client_id);
            let target_project = match input.project_id {
                Some(value) => value,
                None => old.project_id,
            };
            if target_client != old.client_id {
                if !scope.allows_client(target_client) {
                    return Err(Error::not_found("Client not found"));
                }
                let exists: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM clients WHERE id = ?1",
                        [target_client],
                        |x| x.get(0),
                    )
                    .optional()?;
                if exists.is_none() {
                    return Err(Error::field("client_id", "Client not found"));
                }
                if !store::can_edit_client(tx, &user, target_client)? {
                    return Err(forbidden("You do not have permission to edit this client"));
                }
            }
            if let Some(new_project) = target_project {
                if target_project != old.project_id {
                    if !scope.allows_project(new_project) {
                        return Err(Error::not_found("Project not found"));
                    }
                    if !store::can_edit_project(tx, &user, new_project)? {
                        return Err(forbidden("You do not have permission to edit this project"));
                    }
                }
                let project_client: Option<i64> = tx
                    .query_row(
                        "SELECT client_id FROM projects WHERE id = ?1",
                        [new_project],
                        |x| x.get(0),
                    )
                    .optional()?;
                let Some(project_client) = project_client else {
                    return Err(Error::field("project_id", "Project not found"));
                };
                if project_client != target_client {
                    return Err(Error::field(
                        "project_id",
                        "Project must belong to the same client.",
                    ));
                }
            }
            store::api_update(
                tx,
                id,
                ApiChange {
                    title: input.title,
                    description: input.description,
                    status: input.status,
                    priority: input.priority,
                    project_id: input.project_id,
                    client_id: input.client_id,
                    assigned_to: input.assigned_to,
                },
            )
        })
        .await?;
    Ok(Json(
        json!({"message": "Issue updated successfully", "issue": issue}),
    ))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        if !user.is_admin {
            return Err(forbidden("Only admins can delete issues"));
        }
        store::delete(tx, &user, id)
    })
    .await?;
    Ok(Json(json!({"message": "Issue deleted successfully"})))
}

// ---------------------------------------------------------------------------
// The doors of the screens
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct ScreenListQuery {
    status: Option<String>,
    priority: Option<String>,
    client_id: Option<String>,
    project_id: Option<String>,
    assigned_to: Option<String>,
    task_id: Option<String>,
    open: Option<String>,
    search: Option<String>,
    q: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
    sort: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct IssueListReply {
    pub items: Vec<Issue>,
    #[ts(type = "number")]
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub issues: Vec<Issue>,
    pub stats: IssueStats,
}

pub async fn screen_list(c: Ctx, Query(q): Query<ScreenListQuery>) -> Result<Json<IssueListReply>> {
    let user = c.user()?;
    let filter = ScreenFilter {
        status: q
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
            .map(str::to_owned),
        priority: q
            .priority
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
            .map(str::to_owned),
        client_id: query_id(q.client_id.as_deref()),
        project_id: query_id(q.project_id.as_deref()),
        assigned_to: query_id(q.assigned_to.as_deref()),
        task_id: query_id(q.task_id.as_deref()),
        open: matches!(
            q.open
                .as_deref()
                .map(str::trim)
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("1" | "true" | "yes" | "on")
        ),
        search: q
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            .map(str::to_owned),
    };
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q.per_page.unwrap_or(25).clamp(1, 100);
    let sort = q.sort;
    let reply = c
        .read(move |r| {
            let (items, total) =
                store::screen_page(r, &user, &filter, page, per_page, sort.as_deref())?;
            let stats = store::screen_stats(r, &user)?;
            Ok(IssueListReply {
                issues: items.clone(),
                items,
                total,
                page,
                per_page,
                stats,
            })
        })
        .await?;
    Ok(Json(reply))
}

pub async fn screen_options(c: Ctx) -> Result<Json<IssueOptions>> {
    let options = c.read(store::options).await?;
    Ok(Json(options))
}

/// The four count cards of the list screen.
pub async fn screen_stats(c: Ctx) -> Result<Json<IssueStats>> {
    let user = c.user()?;
    let stats = c.read(move |r| store::screen_stats(r, &user)).await?;
    Ok(Json(stats))
}

#[derive(Debug, Deserialize, TS)]
pub struct ScreenIssueCreate {
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub client_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
}

fn project_client(r: &twb_core::Reader, project_id: i64) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT client_id FROM projects WHERE id = ?1",
        [project_id],
        |x| x.get(0),
    )
    .optional()?)
}

pub async fn screen_create(
    c: Ctx,
    Json(input): Json<ScreenIssueCreate>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    if !(user.is_admin || user.can("create_issues")) {
        return Err(forbidden("You do not have permission to create issues."));
    }
    let issue = c
        .write(move |tx| {
            let locked: i64 = tx.setting("locked_client_id")?;
            let locked = (locked != 0).then_some(locked);
            let title = rules::sanitize_input(input.title.unwrap_or_default().trim(), 300);
            let description =
                rules::sanitize_input(input.description.unwrap_or_default().trim(), 5000);
            let client_id = locked.or(input.client_id);
            let project_id = input.project_id;
            if let (Some(locked), Some(project_id)) = (locked, project_id)
                && let Some(client) = project_client(tx, project_id)?
                && client != locked
            {
                return Err(Error::field(
                    "project_id",
                    "Selected project does not match the locked client.",
                ));
            }
            if title.trim().is_empty() {
                return Err(Error::field("title", "Title is required."));
            }
            let client_id =
                client_id.ok_or_else(|| Error::field("client_id", "Client is required."))?;
            let exists: Option<i64> = tx
                .query_row("SELECT id FROM clients WHERE id = ?1", [client_id], |x| {
                    x.get(0)
                })
                .optional()?;
            if exists.is_none() {
                return Err(Error::field("client_id", "Invalid client selected."));
            }
            if let Some(project_id) = project_id {
                let project = project_client(tx, project_id)?;
                if project.is_none_or(|client| client != client_id) {
                    return Err(Error::field("project_id", "Invalid project selected."));
                }
            }
            store::create(
                tx,
                NewIssue {
                    client_id,
                    project_id,
                    task_id: None,
                    title,
                    description: Some(description),
                    status: "open".to_owned(),
                    priority: input.priority.unwrap_or_else(|| "medium".to_owned()),
                    submitted_by_client: false,
                    client_submitter_name: None,
                    client_submitter_email: None,
                    assigned_to: input.assigned_to,
                    created_by: None,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Issue created successfully.", "issue": issue})),
    ))
}

#[derive(Debug, Serialize, TS)]
pub struct IssueDetail {
    pub issue: Issue,
    pub related_tasks: Vec<RelatedTask>,
    pub projects: Vec<ProjectOption>,
    pub users: Vec<UserOption>,
}

pub async fn screen_detail(c: Ctx, Path(id): Path<i64>) -> Result<Json<IssueDetail>> {
    let user = c.user()?;
    let detail = c
        .read(move |r| {
            let issue = store::get(r, id)?;
            store::require_access(r, &user, &issue, false)?;
            let related_tasks = match issue.project_id {
                Some(project_id) => store::related_tasks(r, project_id)?,
                None => Vec::new(),
            };
            Ok(IssueDetail {
                projects: store::projects_of_client(r, issue.client_id)?,
                users: store::active_users(r)?,
                related_tasks,
                issue,
            })
        })
        .await?;
    Ok(Json(detail))
}

#[derive(Debug, Serialize, TS)]
pub struct IssueEditView {
    pub issue: Issue,
    pub projects: Vec<ProjectOption>,
    pub users: Vec<UserOption>,
}

pub async fn screen_edit_view(c: Ctx, Path(id): Path<i64>) -> Result<Json<IssueEditView>> {
    let user = c.user()?;
    let view = c
        .read(move |r| {
            let issue = store::get(r, id)?;
            store::require_access(r, &user, &issue, true)?;
            Ok(IssueEditView {
                projects: store::projects_of_client(r, issue.client_id)?,
                users: store::active_users(r)?,
                issue,
            })
        })
        .await?;
    Ok(Json(view))
}

#[derive(Debug, Deserialize, TS)]
pub struct ScreenIssueEdit {
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
}

pub async fn screen_edit(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ScreenIssueEdit>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let issue = c
        .write(move |tx| {
            store::screen_update(
                tx,
                &user,
                id,
                ScreenEdit {
                    title: input.title.unwrap_or_default(),
                    description: input.description,
                    status: input.status.unwrap_or_else(|| "open".to_owned()),
                    priority: input.priority.unwrap_or_else(|| "medium".to_owned()),
                    project_id: input.project_id,
                    assigned_to: input.assigned_to,
                },
            )
        })
        .await?;
    Ok(Json(
        json!({"message": "Issue updated successfully.", "issue": issue}),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct StatusInput {
    #[serde(default)]
    pub status: String,
}

pub async fn update_status(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<StatusInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let issue = c
        .write(move |tx| store::set_status(tx, &user, id, &input.status))
        .await?;
    Ok(Json(
        json!({"message": "Issue status updated successfully.", "issue": issue}),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct PriorityInput {
    #[serde(default)]
    pub priority: String,
}

pub async fn update_priority(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<PriorityInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let issue = c
        .write(move |tx| store::set_priority(tx, &user, id, &input.priority))
        .await?;
    Ok(Json(
        json!({"message": "Issue priority updated successfully.", "issue": issue}),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct AssignInput {
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub user_id: Option<i64>,
}

pub async fn assign_issue(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<AssignInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let issue = c
        .write(move |tx| store::assign(tx, &user, id, input.user_id))
        .await?;
    Ok(Json(
        json!({"message": "Issue assigned successfully.", "issue": issue}),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct LinkTaskInput {
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub task_id: Option<i64>,
}

pub async fn link_task(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<LinkTaskInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let issue = c
        .write(move |tx| store::link_task(tx, &user, id, input.task_id))
        .await?;
    Ok(Json(
        json!({"message": "Issue linked to task successfully.", "issue": issue}),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct CreateTaskInput {
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
}

pub async fn create_task(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<CreateTaskInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let (issue, task_id) = c
        .write(move |tx| store::create_task(tx, &user, id, input.project_id, input.assigned_to))
        .await?;
    Ok(Json(json!({
        "message": "Task created from issue successfully.",
        "task_id": task_id,
        "issue": issue,
    })))
}

pub async fn screen_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        if !user.is_admin {
            return Err(forbidden("Only administrators can delete issues."));
        }
        store::delete(tx, &user, id)
    })
    .await?;
    Ok(Json(json!({"message": "Issue deleted successfully."})))
}
