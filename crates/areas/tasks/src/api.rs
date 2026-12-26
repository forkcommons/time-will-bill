//! The doors of the task area. Old API doors keep their paths, fields and status codes; the doors of the
//! old screens live under `/api/v1/`.

use std::collections::BTreeMap;

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::table::ExportFormat;
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};

use crate::rules::{self, DefaultBillable, Priority};
use crate::store::{self, Task, TaskDetail, TaskFilters, TaskOptions};

// ---------------------------------------------------------------------------
// Inputs that accept the old flexible forms
// ---------------------------------------------------------------------------

fn opt_dec_value(v: Option<Value>) -> std::result::Result<Option<Dec4>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => Dec4::parse(&text).map(Some).map_err(|e| e.message),
        Some(Value::Number(n)) => serde_json::from_value::<Dec4>(Value::Number(n))
            .map(Some)
            .map_err(|_| "Enter a number, like 12.50.".to_owned()),
        Some(_) => Err("Enter a number, like 12.50.".to_owned()),
    }
}

fn opt_dec<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Dec4>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    opt_dec_value(v).map_err(de::Error::custom)
}

fn sent_dec<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<Dec4>>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    opt_dec_value(v).map(Some).map_err(de::Error::custom)
}

fn opt_date_value(v: Option<Value>) -> std::result::Result<Option<Date>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => Date::parse(text.trim()).map(Some).map_err(|e| e.message),
        Some(_) => Err("Enter a date, like 2026-03-04.".to_owned()),
    }
}

fn opt_date<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Date>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    opt_date_value(v).map_err(de::Error::custom)
}

fn sent_date<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<Date>>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    opt_date_value(v).map(Some).map_err(de::Error::custom)
}

fn one_id(v: Value) -> std::result::Result<Option<i64>, String> {
    match v {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| "Enter a whole number.".to_owned()),
        Value::String(text) if text.trim().is_empty() => Ok(None),
        Value::String(text) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| "Enter a whole number.".to_owned()),
        _ => Err("Enter a whole number.".to_owned()),
    }
}

fn many_ids(v: Value) -> std::result::Result<Vec<i64>, String> {
    match v {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                out.extend(one_id(item)?);
            }
            Ok(out)
        }
        Value::String(text) => text
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| {
                p.parse::<i64>()
                    .map_err(|_| "Enter a whole number.".to_owned())
            })
            .collect(),
        other => Ok(one_id(other)?.into_iter().collect()),
    }
}

fn opt_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    match v {
        None => Ok(None),
        Some(v) => one_id(v).map_err(de::Error::custom),
    }
}

fn opt_ids<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Vec<i64>>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    match v {
        None => Ok(None),
        Some(v) => many_ids(v).map(Some).map_err(de::Error::custom),
    }
}

fn sent_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<i64>>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    match v {
        None => Ok(Some(None)),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(Some(None)),
        Some(value) => one_id(value).map(Some).map_err(de::Error::custom),
    }
}

fn sent<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

fn sent_text<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    match Option::<String>::deserialize(d)? {
        None => Ok(Some(None)),
        Some(text) if text.trim().is_empty() => Ok(Some(None)),
        Some(text) => Ok(Some(Some(text))),
    }
}

fn normalize_ids(
    plural: Option<Vec<i64>>,
    assignee_id: Option<i64>,
    assigned_to: Option<i64>,
) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for id in plural.unwrap_or_default() {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    for singular in [assignee_id, assigned_to].into_iter().flatten() {
        if !out.contains(&singular) {
            out.push(singular);
        }
    }
    out
}

fn text_map(input: Option<BTreeMap<String, String>>) -> Option<Map<String, Value>> {
    input.map(|map| {
        map.into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect::<Map<String, Value>>()
    })
}

#[derive(Debug, Deserialize, TS)]
pub struct TaskInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub assignee_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assignee_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<Priority>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "opt_date")]
    #[ts(optional)]
    pub due_date: Option<Date>,
    #[serde(default, deserialize_with = "opt_dec")]
    #[ts(optional)]
    pub estimated_hours: Option<Dec4>,
    #[serde(default, deserialize_with = "opt_dec")]
    #[ts(optional)]
    pub hourly_rate: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub tags: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub color: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub milestone_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub default_billable: Option<DefaultBillable>,
    #[serde(default)]
    #[ts(optional)]
    pub custom_fields: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct TaskChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<Priority>,
    #[serde(default, deserialize_with = "sent_dec")]
    #[ts(optional)]
    pub estimated_hours: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "sent_dec")]
    #[ts(optional)]
    pub hourly_rate: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "sent_date")]
    #[ts(optional)]
    pub due_date: Option<Option<Date>>,
    #[serde(default, deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub assignee_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assignee_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
    #[serde(default, deserialize_with = "sent_text")]
    #[ts(optional)]
    pub tags: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_id")]
    #[ts(optional)]
    pub milestone_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent_text")]
    #[ts(optional)]
    pub color: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub default_billable: Option<DefaultBillable>,
    #[serde(default)]
    #[ts(optional)]
    pub custom_fields: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize, TS)]
pub struct StatusInput {
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct PriorityInput {
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<Priority>,
}

#[derive(Debug, Deserialize, TS)]
pub struct AssignInput {
    #[serde(default, deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub assignee_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assignee_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct TextInput {
    #[serde(default)]
    #[ts(optional)]
    pub text: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct ReorderInput {
    #[serde(default, deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub item_ids: Option<Vec<i64>>,
}

#[derive(Debug, Deserialize, TS)]
pub struct DependencyInput {
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub depends_on_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub dependency_type: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct MilestoneInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "opt_date")]
    #[ts(optional)]
    pub due_date: Option<Date>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct MilestoneChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_date")]
    #[ts(optional)]
    pub due_date: Option<Option<Date>>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct InlineTaskInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkIds {
    #[serde(default, alias = "task_ids[]", deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub task_ids: Option<Vec<i64>>,
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkStatusInput {
    #[serde(default, alias = "task_ids[]", deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub task_ids: Option<Vec<i64>>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkPriorityInput {
    #[serde(default, alias = "task_ids[]", deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub task_ids: Option<Vec<i64>>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<Priority>,
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkDueDateInput {
    #[serde(default, alias = "task_ids[]", deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub task_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_date")]
    #[ts(optional)]
    pub due_date: Option<Date>,
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkAssignInput {
    #[serde(default, alias = "task_ids[]", deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub task_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub assignee_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assignee_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub assigned_to: Option<i64>,
}

#[derive(Debug, Deserialize, TS)]
pub struct BulkMoveInput {
    #[serde(default, alias = "task_ids[]", deserialize_with = "opt_ids")]
    #[ts(optional)]
    pub task_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub project_id: Option<i64>,
}

// ---------------------------------------------------------------------------
// Reply shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Pagination {
    pub page: u32,
    pub per_page: u32,
    #[ts(type = "number")]
    pub total: i64,
    #[ts(type = "number")]
    pub pages: i64,
    pub has_next: bool,
    pub has_prev: bool,
    pub next_page: Option<u32>,
    pub prev_page: Option<u32>,
}

#[derive(Debug, Serialize, TS)]
pub struct TaskListReply {
    pub items: Vec<Task>,
    #[ts(type = "number")]
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub tasks: Vec<Task>,
    pub pagination: Pagination,
    pub counts: BTreeMap<String, i64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TaskListQuery {
    project_id: Option<String>,
    project_ids: Option<String>,
    assigned_to: Option<String>,
    assigned_to_ids: Option<String>,
    milestone_id: Option<String>,
    priority: Option<String>,
    status: Option<String>,
    search: Option<String>,
    tags: Option<String>,
    overdue: Option<String>,
    task_type: Option<String>,
    mine: Option<String>,
}

fn parse_id_list(single: Option<&str>, multi: Option<&str>) -> Vec<i64> {
    if let Some(multi) = multi.map(str::trim).filter(|s| !s.is_empty()) {
        return multi
            .split(',')
            .filter_map(|p| p.trim().parse::<i64>().ok())
            .collect();
    }
    single
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|id| vec![id])
        .unwrap_or_default()
}

fn truthy(raw: Option<&str>) -> bool {
    matches!(
        raw.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("1" | "true" | "on" | "yes")
    )
}

impl TaskListQuery {
    fn filters(&self) -> TaskFilters {
        let task_type = self
            .task_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        TaskFilters {
            status: rules::parse_status_filter(self.status.as_deref()),
            priority: self
                .priority
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            project_ids: parse_id_list(self.project_id.as_deref(), self.project_ids.as_deref()),
            assigned_to_ids: parse_id_list(
                self.assigned_to.as_deref(),
                self.assigned_to_ids.as_deref(),
            ),
            tags: self
                .tags
                .as_deref()
                .unwrap_or("")
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect(),
            milestone_id: self
                .milestone_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|s| s.parse::<i64>().ok()),
            overdue: truthy(self.overdue.as_deref()),
            mine: truthy(self.mine.as_deref()) || task_type.is_some(),
            task_type,
            search: self
                .search
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        }
    }
}

// ---------------------------------------------------------------------------
// Task doors
// ---------------------------------------------------------------------------

pub async fn list(
    c: Ctx,
    Query(query): Query<ListQuery>,
    Query(extra): Query<TaskListQuery>,
) -> Result<Json<TaskListReply>> {
    let user = c.user()?;
    let filters = extra.filters();
    let reply = c
        .read(move |r| {
            let page = store::page(r, &user, &filters, &query)?;
            let columns = store::status_columns(r)?;
            let counts = store::status_counts(&columns, &page.items);
            let total = page.total;
            let page_no = page.page;
            let per_page = page.per_page;
            let pages = if total == 0 {
                1
            } else {
                (total + i64::from(per_page) - 1) / i64::from(per_page)
            };
            let has_next = i64::from(page_no) * i64::from(per_page) < total;
            let has_prev = page_no > 1;
            let pagination = Pagination {
                page: page_no,
                per_page,
                total,
                pages,
                has_next,
                has_prev,
                next_page: has_next.then_some(page_no + 1),
                prev_page: has_prev.then_some(page_no - 1),
            };
            let tasks = page.items.clone();
            Ok(TaskListReply {
                items: page.items,
                total,
                page: page_no,
                per_page,
                tasks,
                pagination,
                counts,
            })
        })
        .await?;
    Ok(Json(reply))
}

pub async fn options(c: Ctx) -> Result<Json<TaskOptions>> {
    let user = c.user()?;
    let options = c.read(move |r| store::options(r, &user)).await?;
    Ok(Json(options))
}

pub async fn export(
    c: Ctx,
    Query(query): Query<ListQuery>,
    Query(extra): Query<TaskListQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let filters = extra.filters();
    let who = user.clone();
    let table = c
        .read(move |r| store::export(r, &who, &filters, &query))
        .await?;
    table.download(&user, ExportFormat::Csv, "tasks_export", ',')
}

pub async fn deadlines(c: Ctx) -> Result<Json<Vec<store::UpcomingDeadline>>> {
    let user = c.user()?;
    let list = c.read(move |r| store::upcoming_deadlines(r, &user)).await?;
    Ok(Json(list))
}

pub async fn create(c: Ctx, Json(input): Json<TaskInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let project_id = input
        .project_id
        .ok_or_else(|| Error::field("project_id", "project_id is required"))?;
    let new = store::NewTask {
        name: input.name.unwrap_or_default(),
        project_id,
        description: input.description,
        priority: input.priority.unwrap_or(Priority::Medium),
        status: input.status,
        estimated_hours: input.estimated_hours,
        hourly_rate: input.hourly_rate,
        due_date: input.due_date,
        assignee_ids: normalize_ids(input.assignee_ids, input.assignee_id, input.assigned_to),
        tags: input.tags,
        color: input.color,
        milestone_id: input.milestone_id,
        default_billable: input.default_billable.unwrap_or(DefaultBillable::Project),
        custom_fields: text_map(input.custom_fields),
        created_by: None,
    };
    let task = c
        .write(move |tx| store::create_task(tx, &user, new))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Task created successfully", "task": task})),
    ))
}

pub async fn detail(c: Ctx, Path(id): Path<i64>) -> Result<Json<TaskDetail>> {
    let user = c.user()?;
    let detail = c.read(move |r| store::detail(r, &user, id)).await?;
    Ok(Json(detail))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TaskChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let assignees = if let Some(ids) = input.assignee_ids {
        Some(normalize_ids(Some(ids), None, None))
    } else if input.assignee_id.is_some() || input.assigned_to.is_some() {
        Some(normalize_ids(None, input.assignee_id, input.assigned_to))
    } else {
        None
    };
    let edit = store::TaskEdit {
        name: input.name,
        project_id: input.project_id,
        description: input.description,
        status: input.status,
        priority: input.priority,
        estimated_hours: input.estimated_hours,
        hourly_rate: input.hourly_rate,
        due_date: input.due_date,
        assignee_ids: assignees,
        tags: input.tags,
        milestone_id: input.milestone_id,
        color: input.color,
        default_billable: input.default_billable,
        custom_fields: text_map(input.custom_fields),
    };
    let (task, moved) = c
        .write(move |tx| store::update_task(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({
        "message": "Task updated successfully",
        "task": task,
        "entries_moved": moved.moved,
        "entries_stayed": moved.stayed,
    })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Task deleted successfully"})))
}

pub async fn change_status(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<StatusInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let status = input.status.unwrap_or_default();
    let task = c
        .write(move |tx| store::change_status(tx, &user, id, &status))
        .await?;
    Ok(Json(json!({"success": true, "task": task})))
}

pub async fn change_priority(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<PriorityInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let priority = input.priority.ok_or_else(|| {
        Error::field(
            "priority",
            "Invalid priority. Must be one of: low, medium, high, urgent",
        )
    })?;
    let task = c
        .write(move |tx| store::change_priority(tx, &user, id, priority))
        .await?;
    Ok(Json(json!({"success": true, "task": task})))
}

pub async fn assign(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<AssignInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let ids = normalize_ids(input.assignee_ids, input.assignee_id, input.assigned_to);
    let task = c
        .write(move |tx| store::assign(tx, &user, id, &ids))
        .await?;
    Ok(Json(json!({"success": true, "task": task})))
}

// ---------------------------------------------------------------------------
// Checklist and dependencies
// ---------------------------------------------------------------------------

pub async fn checklist_add(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TextInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let text = input.text.unwrap_or_default();
    let (item, checklist) = c
        .write(move |tx| store::checklist_add(tx, &user, id, &text))
        .await?;
    Ok(Json(
        json!({"success": true, "item": item, "checklist": checklist}),
    ))
}

pub async fn checklist_toggle(c: Ctx, Path(item_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let (item, checklist) = c
        .write(move |tx| store::checklist_toggle(tx, &user, item_id))
        .await?;
    Ok(Json(
        json!({"success": true, "item": item, "checklist": checklist}),
    ))
}

pub async fn checklist_edit(
    c: Ctx,
    Path(item_id): Path<i64>,
    Json(input): Json<TextInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let text = input.text.unwrap_or_default();
    let (item, checklist) = c
        .write(move |tx| store::checklist_edit(tx, &user, item_id, &text))
        .await?;
    Ok(Json(
        json!({"success": true, "item": item, "checklist": checklist}),
    ))
}

pub async fn checklist_delete(c: Ctx, Path(item_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let checklist = c
        .write(move |tx| store::checklist_delete(tx, &user, item_id))
        .await?;
    Ok(Json(json!({"success": true, "checklist": checklist})))
}

pub async fn checklist_reorder(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ReorderInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let ids = input.item_ids.unwrap_or_default();
    let checklist = c
        .write(move |tx| store::checklist_reorder(tx, &user, id, &ids))
        .await?;
    Ok(Json(json!({"success": true, "checklist": checklist})))
}

pub async fn dependency_add(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<DependencyInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let kind = input.dependency_type.unwrap_or_default();
    let blocked_by = c
        .write(move |tx| store::dependency_add(tx, &user, id, input.depends_on_id, &kind))
        .await?;
    Ok(Json(json!({"success": true, "blocked_by": blocked_by})))
}

pub async fn dependency_delete(
    c: Ctx,
    Path((id, dep_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::dependency_delete(tx, &user, id, dep_id))
        .await?;
    Ok(Json(json!({"success": true})))
}

// ---------------------------------------------------------------------------
// Bulk actions
// ---------------------------------------------------------------------------

fn required_ids(task_ids: Option<Vec<i64>>) -> Result<Vec<i64>> {
    let ids = task_ids.unwrap_or_default();
    if ids.is_empty() {
        return Err(Error::invalid("No tasks selected"));
    }
    Ok(ids)
}

pub async fn bulk_delete(c: Ctx, Json(input): Json<BulkIds>) -> Result<Json<store::BulkResult>> {
    let user = c.user()?;
    let ids = required_ids(input.task_ids)?;
    let outcome = c
        .write(move |tx| store::bulk_delete(tx, &user, &ids))
        .await?;
    let n = outcome.updated;
    let skipped = outcome.skipped;
    Ok(Json(outcome.into_result(
        format!("Successfully deleted {n} task(s)"),
        format!("Skipped {skipped} task(s)"),
    )))
}

pub async fn bulk_status(
    c: Ctx,
    Json(input): Json<BulkStatusInput>,
) -> Result<Json<store::BulkResult>> {
    let user = c.user()?;
    let ids = required_ids(input.task_ids)?;
    let status = input.status.unwrap_or_default();
    let status_for_message = status.trim().to_owned();
    let outcome = c
        .write(move |tx| store::bulk_status(tx, &user, &ids, &status))
        .await?;
    let n = outcome.updated;
    let skipped = outcome.skipped;
    Ok(Json(outcome.into_result(
        format!("Successfully updated {n} task(s) to {status_for_message}"),
        format!("Skipped {skipped} task(s) (no permission)"),
    )))
}

pub async fn bulk_priority(
    c: Ctx,
    Json(input): Json<BulkPriorityInput>,
) -> Result<Json<store::BulkResult>> {
    let user = c.user()?;
    let ids = required_ids(input.task_ids)?;
    let priority = input
        .priority
        .ok_or_else(|| Error::invalid("Invalid priority value"))?;
    let outcome = c
        .write(move |tx| store::bulk_priority(tx, &user, &ids, priority))
        .await?;
    let n = outcome.updated;
    let skipped = outcome.skipped;
    Ok(Json(outcome.into_result(
        format!(
            "Successfully updated {n} task(s) to {} priority",
            priority.as_str()
        ),
        format!("Skipped {skipped} task(s) (no permission)"),
    )))
}

pub async fn bulk_due_date(
    c: Ctx,
    Json(input): Json<BulkDueDateInput>,
) -> Result<Json<store::BulkResult>> {
    let user = c.user()?;
    let ids = required_ids(input.task_ids)?;
    let due_date = input
        .due_date
        .ok_or_else(|| Error::invalid("Due date is required (YYYY-MM-DD)"))?;
    let outcome = c
        .write(move |tx| store::bulk_due_date(tx, &user, &ids, due_date))
        .await?;
    let n = outcome.updated;
    let skipped = outcome.skipped;
    Ok(Json(outcome.into_result(
        format!("Successfully updated {n} task(s) due date to {due_date}"),
        format!("Skipped {skipped} task(s) (no permission)"),
    )))
}

pub async fn bulk_assign(
    c: Ctx,
    Json(input): Json<BulkAssignInput>,
) -> Result<Json<store::BulkResult>> {
    let user = c.user()?;
    let ids = required_ids(input.task_ids)?;
    let assignees = normalize_ids(input.assignee_ids, input.assignee_id, input.assigned_to);
    let outcome = c
        .write(move |tx| store::bulk_assign(tx, &user, &ids, &assignees))
        .await?;
    let n = outcome.updated;
    let skipped = outcome.skipped;
    Ok(Json(outcome.into_result(
        format!("Successfully assigned {n} task(s)"),
        format!("Skipped {skipped} task(s) (no permission)"),
    )))
}

pub async fn bulk_move_project(
    c: Ctx,
    Json(input): Json<BulkMoveInput>,
) -> Result<Json<store::BulkResult>> {
    let user = c.user()?;
    let ids = required_ids(input.task_ids)?;
    let project_id = input
        .project_id
        .ok_or_else(|| Error::invalid("No project selected"))?;
    let outcome = c
        .write(move |tx| store::bulk_move_project(tx, &user, &ids, project_id))
        .await?;
    let n = outcome.updated;
    let skipped = outcome.skipped;
    Ok(Json(outcome.into_result(
        format!("Successfully moved {n} task(s)"),
        format!("Skipped {skipped} task(s) (no permission)"),
    )))
}

// ---------------------------------------------------------------------------
// Old task doors (kept path, fields and status codes)
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct OldListQuery {
    project_id: Option<String>,
    status: Option<String>,
}

fn access_denied() -> Error {
    Error::new(StatusCode::FORBIDDEN, "forbidden", "Access denied")
}

pub async fn old_tasks(c: Ctx, Query(q): Query<OldListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let project_id: i64 = q
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| Error::invalid("project_id is required"))?;
    let status = q.status;
    let tasks = c
        .read(move |r| {
            if !store::project_is_active(r, project_id)? {
                return Err(Error::invalid("Invalid project"));
            }
            store::project_tasks(r, &user, project_id, status.as_deref(), true)
        })
        .await?;
    let rows: Vec<Value> = tasks
        .into_iter()
        .map(|t| json!({"id": t.id, "name": t.name, "status": t.status, "priority": t.priority}))
        .collect();
    Ok(Json(json!({"tasks": rows})))
}

pub async fn old_project_tasks(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let tasks = c
        .read(move |r| store::project_tasks(r, &user, project_id, None, false))
        .await?;
    let rows: Vec<Value> = tasks
        .into_iter()
        .map(|t| {
            json!({
                "id": t.id,
                "name": t.name,
                "description": t.description,
                "status": t.status,
                "priority": t.priority,
            })
        })
        .collect();
    Ok(Json(json!({"success": true, "tasks": rows})))
}

pub async fn old_create(
    c: Ctx,
    Json(input): Json<InlineTaskInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let name = input.name.unwrap_or_default();
    let name = name.trim().to_owned();
    let project_id = input
        .project_id
        .filter(|_| !name.is_empty())
        .ok_or_else(|| Error::invalid("name and project_id are required"))?;
    let task = c
        .write(move |tx| {
            store::project_for_task(tx, &user, project_id)?;
            let new = store::NewTask {
                name,
                project_id,
                description: None,
                priority: Priority::Medium,
                status: None,
                estimated_hours: None,
                hourly_rate: None,
                due_date: None,
                assignee_ids: vec![user.id],
                tags: None,
                color: None,
                milestone_id: None,
                default_billable: DefaultBillable::Project,
                custom_fields: None,
                created_by: None,
            };
            store::create_task(tx, &user, new)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "id": task.id, "name": task.name, "task": task})),
    ))
}

pub async fn old_task(c: Ctx, Path(id): Path<i64>) -> Result<Json<Task>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let Some(access) = store::task_access(r, &user, id)? else {
                return Err(Error::not_found("Task not found"));
            };
            if !access.view {
                return Err(access_denied());
            }
            let today = r.today_for(&user)?;
            store::get(r, id, today)
        })
        .await?;
    Ok(Json(reply))
}

pub async fn old_status(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<StatusInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let status = input.status.unwrap_or_default();
    let status = status.trim().to_owned();
    if status.is_empty() {
        return Err(Error::invalid("Invalid status"));
    }
    let task = c
        .write(move |tx| {
            let Some(access) = store::task_access(tx, &user, id)? else {
                return Err(Error::not_found("Task not found"));
            };
            if !access.view {
                return Err(access_denied());
            }
            store::change_status(tx, &user, id, &status)
        })
        .await?;
    Ok(Json(json!({"success": true, "task": task})))
}

pub async fn old_deadlines(c: Ctx) -> Result<Json<Vec<store::UpcomingDeadline>>> {
    let user = c.user()?;
    let list = c.read(move |r| store::upcoming_deadlines(r, &user)).await?;
    Ok(Json(list))
}

// ---------------------------------------------------------------------------
// Milestones
// ---------------------------------------------------------------------------

pub async fn milestones(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<store::MilestoneList>> {
    let user = c.user()?;
    let list = c
        .write(move |tx| store::milestones(tx, &user, project_id))
        .await?;
    Ok(Json(list))
}

pub async fn milestone_create(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(input): Json<MilestoneInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let new = store::NewMilestone {
        name: input.name.unwrap_or_default(),
        description: input.description,
        due_date: input.due_date,
        status: input.status,
    };
    let milestone = c
        .write(move |tx| store::create_milestone(tx, &user, project_id, new))
        .await?;
    Ok((StatusCode::CREATED, Json(json!({"milestone": milestone}))))
}

pub async fn milestone(c: Ctx, Path(id): Path<i64>) -> Result<Json<store::MilestoneDetail>> {
    let user = c.user()?;
    let detail = c
        .read(move |r| store::milestone_detail(r, &user, id))
        .await?;
    Ok(Json(detail))
}

pub async fn milestone_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<MilestoneChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = store::MilestoneEdit {
        name: input.name,
        description: input.description,
        due_date: input.due_date,
        status: input.status,
    };
    let milestone = c
        .write(move |tx| store::update_milestone(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({"milestone": milestone})))
}

pub async fn milestone_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_milestone(tx, &user, id))
        .await?;
    Ok(Json(json!({"success": true})))
}
