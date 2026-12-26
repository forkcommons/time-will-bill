//! The doors of the repeating task templates.

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};

use crate::store::{self, RecurringTask};

fn opt_id_value(v: Option<Value>) -> std::result::Result<Option<i64>, String> {
    match v {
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
        Some(_) => Err("Enter a whole number.".to_owned()),
    }
}

fn opt_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    opt_id_value(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
}

fn opt_int_value(v: Option<Value>) -> std::result::Result<Option<i64>, String> {
    match v {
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
        Some(_) => Err("Enter a whole number.".to_owned()),
    }
}

fn opt_int<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    opt_int_value(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
}

fn opt_ids_value(v: Option<Value>) -> std::result::Result<Option<Vec<i64>>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                out.extend(opt_id_value(Some(item))?);
            }
            Ok(Some(out))
        }
        Some(Value::String(text)) if text.trim().is_empty() => Ok(Some(Vec::new())),
        Some(Value::String(text)) => {
            let mut out = Vec::new();
            for part in text.split(',') {
                if let Some(id) = opt_id_value(Some(Value::String(part.to_owned())))? {
                    out.push(id);
                }
            }
            Ok(Some(out))
        }
        Some(other) => Ok(Some(opt_id_value(Some(other))?.into_iter().collect())),
    }
}

fn opt_ids<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Vec<i64>>, D::Error> {
    opt_ids_value(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
}

fn opt_bool_value(v: Option<Value>) -> std::result::Result<Option<bool>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(b)),
        Some(Value::Number(n)) => Ok(Some(n.as_i64().unwrap_or(1) != 0)),
        Some(Value::String(text)) => Ok(Some(matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        ))),
        Some(_) => Err("Enter true or false.".to_owned()),
    }
}

fn opt_bool<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<bool>, D::Error> {
    opt_bool_value(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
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
    opt_date_value(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
}

fn sent_date<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<Date>>, D::Error> {
    opt_date_value(Option::<Value>::deserialize(d)?)
        .map(Some)
        .map_err(de::Error::custom)
}

fn opt_dec_value(v: Option<Value>) -> std::result::Result<Option<Dec4>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => Dec4::parse(text.trim()).map(Some).map_err(|e| e.message),
        Some(Value::Number(n)) => serde_json::from_value::<Dec4>(Value::Number(n))
            .map(Some)
            .map_err(|_| "Enter a number.".to_owned()),
        Some(_) => Err("Enter a number.".to_owned()),
    }
}

fn opt_dec<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Dec4>, D::Error> {
    opt_dec_value(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
}

fn sent_dec<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<Dec4>>, D::Error> {
    opt_dec_value(Option::<Value>::deserialize(d)?)
        .map(Some)
        .map_err(de::Error::custom)
}

fn sent_text<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d)
        .map(Some)
        .map_err(de::Error::custom)
}

/// `assignee_ids` first, then `assignee_ids[]`, `assignee_id` and the old `assigned_to`, without doubles.
fn collect_ids(
    ids: Option<Vec<i64>>,
    bracket: Option<Vec<i64>>,
    assignee_id: Option<i64>,
    assigned_to: Option<i64>,
) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for id in ids
        .into_iter()
        .flatten()
        .chain(bracket.into_iter().flatten())
        .chain(assignee_id)
        .chain(assigned_to)
    {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// The fields of a new template. The old form and JSON names are accepted, including `assignee_ids[]`.
#[derive(Debug, Deserialize, TS)]
pub struct RecurringTaskInput {
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub frequency: String,
    #[serde(default, deserialize_with = "opt_int")]
    #[ts(type = "number | null")]
    pub interval: Option<i64>,
    #[serde(default, deserialize_with = "opt_date")]
    #[ts(type = "string | null")]
    pub next_run_date: Option<Date>,
    #[serde(default, deserialize_with = "opt_date")]
    #[ts(type = "string | null")]
    pub end_date: Option<Date>,
    #[serde(default)]
    #[ts(optional)]
    pub task_name_template: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "opt_dec")]
    #[ts(type = "number | string | null")]
    pub estimated_hours: Option<Dec4>,
    #[serde(default, deserialize_with = "opt_ids")]
    #[ts(type = "number[] | null")]
    pub assignee_ids: Option<Vec<i64>>,
    #[serde(default, rename = "assignee_ids[]", deserialize_with = "opt_ids")]
    #[ts(type = "number[] | null")]
    pub assignee_ids_bracket: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub assignee_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub assigned_to: Option<i64>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub auto_assign: Option<bool>,
}

/// A change: a field left out stays; `null` clears the end date, the description or the hours.
#[derive(Debug, Deserialize, TS)]
pub struct RecurringTaskChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub frequency: Option<String>,
    #[serde(default, deserialize_with = "opt_int")]
    #[ts(type = "number | null")]
    pub interval: Option<i64>,
    #[serde(default, deserialize_with = "opt_date")]
    #[ts(type = "string | null")]
    pub next_run_date: Option<Date>,
    #[serde(default, deserialize_with = "sent_date")]
    #[ts(type = "string | null")]
    pub end_date: Option<Option<Date>>,
    #[serde(default, deserialize_with = "sent_text")]
    #[ts(optional)]
    pub task_name_template: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_text")]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "sent_dec")]
    #[ts(type = "number | string | null")]
    pub estimated_hours: Option<Option<Dec4>>,
    #[serde(default, deserialize_with = "opt_ids")]
    #[ts(type = "number[] | null")]
    pub assignee_ids: Option<Vec<i64>>,
    #[serde(default, rename = "assignee_ids[]", deserialize_with = "opt_ids")]
    #[ts(type = "number[] | null")]
    pub assignee_ids_bracket: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub assignee_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub assigned_to: Option<i64>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub auto_assign: Option<bool>,
}

#[derive(Deserialize)]
pub struct Which {
    project_id: Option<i64>,
    /// Old API v1 default: true.
    active_only: Option<String>,
    /// Old screen filter: all, active or inactive.
    status: Option<String>,
}

pub async fn list(
    c: Ctx,
    Query(which): Query<Which>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let active = match which
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some("active") => Some(true),
        Some("inactive") => Some(false),
        Some("all") => None,
        Some(_) => return Err(Error::field("status", "Choose all, active or inactive.")),
        None => {
            if which
                .active_only
                .as_deref()
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("false"))
            {
                None
            } else {
                Some(true)
            }
        }
    };
    let page = c
        .read(move |r| store::page(r, &user, which.project_id, active, &query))
        .await?;
    Ok(Json(page.also_as("recurring_tasks")?))
}

pub async fn options(c: Ctx) -> Result<Json<store::Options>> {
    let options = c.read(store::options).await?;
    Ok(Json(options))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let task = c
        .read(move |r| {
            let task = store::get(r, id)?;
            if !user.is_admin && task.created_by != user.id {
                return Err(Error::not_found("Recurring task not found"));
            }
            Ok(task)
        })
        .await?;
    Ok(Json(json!({ "recurring_task": task })))
}

pub async fn create(
    c: Ctx,
    Json(input): Json<RecurringTaskInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let assignee_ids = collect_ids(
        input.assignee_ids,
        input.assignee_ids_bracket,
        input.assignee_id,
        input.assigned_to,
    );
    let new = store::NewRecurringTask {
        name: input.name,
        project_id: input.project_id,
        frequency: input.frequency,
        interval: input.interval,
        next_run_date: input.next_run_date,
        end_date: input.end_date,
        task_name_template: input.task_name_template,
        description: input.description,
        priority: input.priority,
        estimated_hours: input.estimated_hours,
        assignee_ids,
        auto_assign: input.auto_assign.unwrap_or(false),
    };
    let task = c.write(move |tx| store::create(tx, &user, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "success": true, "recurring_task": task })),
    ))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RecurringTaskChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let assignee_ids = if input.assignee_ids.is_some()
        || input.assignee_ids_bracket.is_some()
        || input.assignee_id.is_some()
        || input.assigned_to.is_some()
    {
        Some(collect_ids(
            input.assignee_ids,
            input.assignee_ids_bracket,
            input.assignee_id,
            input.assigned_to,
        ))
    } else {
        None
    };
    let edit = store::Edit {
        name: input.name,
        project_id: input.project_id,
        frequency: input.frequency,
        interval: input.interval,
        next_run_date: input.next_run_date,
        end_date: input.end_date,
        task_name_template: input.task_name_template,
        description: input.description,
        priority: input.priority,
        estimated_hours: input.estimated_hours,
        assignee_ids,
        auto_assign: input.auto_assign,
    };
    let task = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({ "success": true, "recurring_task": task })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn toggle(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let task = c.write(move |tx| store::toggle(tx, &user, id)).await?;
    Ok(Json(json!({
        "success": true,
        "is_active": task.is_active,
        "recurring_task": task,
    })))
}

#[derive(Debug, Serialize, TS)]
pub struct RunNowReply {
    pub success: bool,
    pub task: twb_tasks::store::Task,
    pub last_created_at: Option<twb_core::Instant>,
    pub next_run_date: Date,
    pub recurring_task: RecurringTask,
}

pub async fn run_now(c: Ctx, Path(id): Path<i64>) -> Result<Json<RunNowReply>> {
    let user = c.user()?;
    let (task, recurring_task) = c.write(move |tx| store::run_now(tx, &user, id)).await?;
    Ok(Json(RunNowReply {
        success: true,
        task,
        last_created_at: recurring_task.last_created_at,
        next_run_date: recurring_task.next_run_date,
        recurring_task,
    }))
}
