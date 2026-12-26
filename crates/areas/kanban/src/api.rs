//! The doors of the kanban area: the board, the columns and the saved board templates.

use serde::Deserialize;
use serde::de::{self, Deserializer};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Error, Json, Path, Query, Reader, Result, User};

use crate::store::{self, Board};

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

fn opt_int<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    opt_id_value(Option::<Value>::deserialize(d)?).map_err(de::Error::custom)
}

fn sent_int<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<i64>>, D::Error> {
    opt_id_value(Option::<Value>::deserialize(d)?)
        .map(Some)
        .map_err(de::Error::custom)
}

fn opt_bool_value(v: Option<Value>) -> Option<bool> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(b),
        Some(Value::Number(n)) => Some(n.as_i64().unwrap_or(1) != 0),
        Some(Value::String(text)) => Some(matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )),
        Some(_) => None,
    }
}

fn opt_bool<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<bool>, D::Error> {
    Ok(opt_bool_value(Option::<Value>::deserialize(d)?))
}

fn check_column_access(r: &Reader, user: &User, project_id: Option<i64>) -> Result<()> {
    if let Some(pid) = project_id
        && !user.is_admin
    {
        let scope = user.scope(r)?;
        if !scope.allows_project(pid) {
            return Err(Error::not_found("Project not found"));
        }
    }
    Ok(())
}

fn parse_ids(single: Option<i64>, multi: Option<&str>) -> Vec<i64> {
    if let Some(text) = multi.map(str::trim).filter(|s| !s.is_empty()) {
        let mut out = Vec::new();
        for part in text.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            match part.parse::<i64>() {
                Ok(id) => out.push(id),
                Err(_) => return Vec::new(),
            }
        }
        return out;
    }
    single.filter(|id| *id > 0).into_iter().collect()
}

#[derive(Deserialize)]
pub struct BoardQuery {
    project_id: Option<i64>,
    project_ids: Option<String>,
    user_id: Option<i64>,
    user_ids: Option<String>,
}

pub async fn board(c: Ctx, Query(q): Query<BoardQuery>) -> Result<Json<Board>> {
    let user = c.user()?;
    let project_ids = parse_ids(q.project_id, q.project_ids.as_deref());
    let user_ids = parse_ids(q.user_id, q.user_ids.as_deref());
    let board = {
        let (u, p, ui) = (user.clone(), project_ids.clone(), user_ids.clone());
        c.read(move |r| store::board(r, &u, &p, &ui)).await?
    };
    if !board.columns.is_empty() {
        return Ok(Json(board));
    }
    // As the old board page: no columns at all means the default global columns.
    c.write(|tx| store::initialize_default_columns(tx, None))
        .await?;
    let board = c
        .read(move |r| store::board(r, &user, &project_ids, &user_ids))
        .await?;
    Ok(Json(board))
}

#[derive(Deserialize)]
pub struct Which {
    project_id: Option<i64>,
}

pub async fn options(c: Ctx) -> Result<Json<store::Options>> {
    let user = c.user()?;
    let options = c.read(move |r| store::options(r, &user)).await?;
    Ok(Json(options))
}

pub async fn get_column(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let column = c
        .read(move |r| {
            let column = store::get_column(r, id)?;
            check_column_access(r, &user, column.project_id)?;
            Ok(column)
        })
        .await?;
    Ok(Json(json!({ "column": column })))
}

/// The old session door `GET /api/kanban/columns`: active columns, else global, else the defaults.
pub async fn old_columns(c: Ctx, Query(q): Query<Which>) -> Result<Json<Value>> {
    let project_id = q.project_id;
    let columns = c
        .read(move |r| store::columns_with_global_fallback(r, project_id))
        .await?;
    let columns = if columns.is_empty() {
        c.write(|tx| store::initialize_default_columns(tx, None))
            .await?;
        c.read(move |r| store::columns_with_global_fallback(r, project_id))
            .await?
    } else {
        columns
    };
    Ok(Json(json!({ "columns": columns })))
}

/// `GET /api/v1/kanban/columns`: all columns of a scope, also inactive ones.
pub async fn list_columns(c: Ctx, Query(q): Query<Which>) -> Result<Json<Value>> {
    let project_id = q.project_id;
    let columns = c.read(move |r| store::all_columns(r, project_id)).await?;
    Ok(Json(json!({ "columns": columns })))
}

#[derive(Debug, Deserialize, TS)]
pub struct ColumnInput {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default, deserialize_with = "opt_int")]
    #[ts(type = "number | null")]
    pub position: Option<i64>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub is_active: Option<bool>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub is_system: Option<bool>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub is_complete_state: Option<bool>,
    #[serde(default, deserialize_with = "opt_int")]
    #[ts(type = "number | null")]
    pub wip_limit: Option<i64>,
}

pub async fn create_column(
    c: Ctx,
    Json(input): Json<ColumnInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let column = c
        .write(move |tx| {
            check_column_access(tx, &user, input.project_id)?;
            store::create_column(
                tx,
                store::NewColumn {
                    project_id: input.project_id,
                    key: input.key,
                    label: input.label,
                    icon: input.icon,
                    color: input.color,
                    position: input.position,
                    is_active: input.is_active,
                    is_system: input.is_system,
                    is_complete_state: input.is_complete_state,
                    wip_limit: input.wip_limit,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Column created successfully",
            "column": column,
        })),
    ))
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct ColumnChangeInput {
    #[serde(default)]
    #[ts(optional)]
    pub key: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub label: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub icon: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub color: Option<String>,
    #[serde(default, deserialize_with = "opt_int")]
    #[ts(type = "number | null")]
    pub position: Option<i64>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub is_active: Option<bool>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub is_complete_state: Option<bool>,
    /// Not sent: stays. `null`: no limit.
    #[serde(default, deserialize_with = "sent_int")]
    #[ts(type = "number | null")]
    pub wip_limit: Option<Option<i64>>,
}

pub async fn update_column(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ColumnChangeInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let column = c
        .write(move |tx| {
            let column = store::get_column(tx, id)?;
            check_column_access(tx, &user, column.project_id)?;
            store::update_column(
                tx,
                id,
                store::ColumnChange {
                    key: input.key,
                    label: input.label,
                    icon: input.icon,
                    color: input.color,
                    position: input.position,
                    is_active: input.is_active,
                    is_complete_state: input.is_complete_state,
                    wip_limit: input.wip_limit,
                },
            )
        })
        .await?;
    Ok(Json(json!({
        "message": "Column updated successfully",
        "column": column,
    })))
}

pub async fn delete_column(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let column = store::get_column(tx, id)?;
        check_column_access(tx, &user, column.project_id)?;
        store::delete_column(tx, id)
    })
    .await?;
    Ok(Json(json!({ "message": "Column deleted successfully" })))
}

pub async fn toggle_column(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let column = c
        .write(move |tx| {
            let column = store::get_column(tx, id)?;
            check_column_access(tx, &user, column.project_id)?;
            store::toggle_column(tx, id)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "is_active": column.is_active,
        "column": column,
    })))
}

#[derive(Debug, Deserialize, TS)]
pub struct ReorderInput {
    #[serde(default)]
    pub column_ids: Option<Vec<i64>>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub project_id: Option<i64>,
}

pub async fn reorder_columns(c: Ctx, Json(input): Json<ReorderInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let ids = input.column_ids.unwrap_or_default();
    if ids.is_empty() {
        return Err(Error::invalid("column_ids must be a non-empty list"));
    }
    let project_id = input.project_id;
    c.write(move |tx| {
        check_column_access(tx, &user, project_id)?;
        if let Some(pid) = project_id {
            let found: Option<i64> = tx
                .query_row("SELECT id FROM projects WHERE id = ?1", [pid], |row| {
                    row.get(0)
                })
                .ok();
            if found.is_none() {
                return Err(Error::field("project_id", "Choose a project."));
            }
        }
        store::reorder_columns(tx, &ids, project_id)
    })
    .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Columns reordered successfully",
    })))
}

pub async fn list_templates(c: Ctx) -> Result<Json<Value>> {
    let templates = c.read(store::list_templates).await?;
    Ok(Json(json!({ "templates": templates })))
}

#[derive(Debug, Deserialize, TS)]
pub struct SaveTemplateInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub project_id: Option<i64>,
}

pub async fn save_template(
    c: Ctx,
    Json(input): Json<SaveTemplateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let template = c
        .write(move |tx| {
            check_column_access(tx, &user, input.project_id)?;
            store::save_template(
                tx,
                &user,
                &input.name,
                input.description.as_deref(),
                input.project_id,
            )
        })
        .await?;
    let message = format!(
        "Template \"{}\" saved with {} columns",
        template.name, template.column_count
    );
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": message,
            "template": template,
        })),
    ))
}

#[derive(Debug, Deserialize, TS)]
pub struct ApplyInput {
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(type = "number | null")]
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_bool")]
    #[ts(type = "boolean | null")]
    pub replace: Option<bool>,
}

pub async fn apply_template(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ApplyInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let project_id = input.project_id;
    let replace = input.replace.unwrap_or(false);
    let (created, template) = c
        .write(move |tx| {
            check_column_access(tx, &user, project_id)?;
            store::apply_template(tx, id, project_id, replace)
        })
        .await?;
    let message = if created > 0 {
        format!("Applied template: {created} columns added")
    } else {
        "Template applied; no new columns were needed".to_owned()
    };
    let mut template = serde_json::to_value(&template)?;
    if let Some(map) = template.as_object_mut() {
        map.remove("columns");
    }
    Ok(Json(json!({
        "success": true,
        "created": created,
        "message": message,
        "template": template,
    })))
}

pub async fn delete_template(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let template = c.write(move |tx| store::delete_template(tx, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": format!("Template \"{}\" deleted", template.name),
    })))
}
