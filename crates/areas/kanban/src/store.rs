//! Reading and writing `kanban_columns` and `kanban_board_templates`, the two tables of this area.
//! Tasks, task_assignees, projects, users and time_entries are read with SQL only.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::types::Value as SqlValue;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::rules::{self, ColumnSpec};

// ---------------------------------------------------------------------------
// Columns
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Column {
    pub id: i64,
    pub project_id: Option<i64>,
    pub key: String,
    pub label: String,
    pub icon: String,
    pub color: String,
    pub position: i64,
    pub is_active: bool,
    pub is_system: bool,
    pub is_complete_state: bool,
    pub wip_limit: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COLUMN_COLUMNS: &str =
    "id, project_id, \"key\", label, icon, color, position, is_active, is_system,
    is_complete_state, wip_limit, created_at, updated_at";

fn read_column(row: &Row) -> twb_core::rusqlite::Result<Column> {
    Ok(Column {
        id: row.get(0)?,
        project_id: row.get(1)?,
        key: row.get(2)?,
        label: row.get(3)?,
        icon: row.get(4)?,
        color: row.get(5)?,
        position: row.get(6)?,
        is_active: row.get(7)?,
        is_system: row.get(8)?,
        is_complete_state: row.get(9)?,
        wip_limit: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn scope_sql(project_id: Option<i64>) -> (&'static str, Option<i64>) {
    match project_id {
        Some(_) => ("project_id = ?1", project_id),
        None => ("project_id IS NULL", None),
    }
}

pub fn find_column(r: &Reader, id: i64) -> Result<Option<Column>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMN_COLUMNS} FROM kanban_columns WHERE id = ?1"),
        [id],
        read_column,
    )
    .optional()?)
}

pub fn get_column(r: &Reader, id: i64) -> Result<Column> {
    find_column(r, id)?.ok_or_else(|| Error::not_found("Kanban column not found"))
}

fn active_scope(r: &Reader, project_id: Option<i64>) -> Result<Vec<Column>> {
    let (clause, value) = scope_sql(project_id);
    let sql = format!(
        "SELECT {COLUMN_COLUMNS} FROM kanban_columns WHERE is_active = 1 AND {clause} ORDER BY position ASC, id ASC"
    );
    let mut q = r.prepare(&sql)?;
    match value {
        Some(pid) => Ok(q
            .query_map([pid], read_column)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?),
        None => Ok(q
            .query_map([], read_column)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?),
    }
}

/// Active columns ordered by position. `None` gives the global columns.
pub fn active_columns(r: &Reader, project_id: Option<i64>) -> Result<Vec<Column>> {
    active_scope(r, project_id)
}

/// All columns of a scope, also inactive ones.
pub fn all_columns(r: &Reader, project_id: Option<i64>) -> Result<Vec<Column>> {
    let (clause, value) = scope_sql(project_id);
    let sql = format!(
        "SELECT {COLUMN_COLUMNS} FROM kanban_columns WHERE {clause} ORDER BY position ASC, id ASC"
    );
    let mut q = r.prepare(&sql)?;
    match value {
        Some(pid) => Ok(q
            .query_map([pid], read_column)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?),
        None => Ok(q
            .query_map([], read_column)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?),
    }
}

/// `KanbanColumn.get_column_by_key`.
pub fn column_by_key(r: &Reader, key: &str, project_id: Option<i64>) -> Result<Option<Column>> {
    let sql = match project_id {
        Some(_) => format!(
            "SELECT {COLUMN_COLUMNS} FROM kanban_columns WHERE project_id = ?1 AND \"key\" = ?2 ORDER BY id ASC LIMIT 1"
        ),
        None => format!(
            "SELECT {COLUMN_COLUMNS} FROM kanban_columns WHERE project_id IS NULL AND \"key\" = ?1 ORDER BY id ASC LIMIT 1"
        ),
    };
    let mut q = r.prepare(&sql)?;
    match project_id {
        Some(pid) => Ok(q.query_row(params![pid, key], read_column).optional()?),
        None => Ok(q.query_row([key], read_column).optional()?),
    }
}

/// `KanbanColumn.column_for_status`: the project's column, else the global one.
pub fn column_for_status(r: &Reader, key: &str, project_id: Option<i64>) -> Result<Option<Column>> {
    if let Some(column) = column_by_key(r, key, project_id)? {
        return Ok(Some(column));
    }
    if project_id.is_some() {
        return column_by_key(r, key, None);
    }
    Ok(None)
}

/// `KanbanColumn.get_columns_with_global_fallback`.
pub fn columns_with_global_fallback(r: &Reader, project_id: Option<i64>) -> Result<Vec<Column>> {
    let columns = active_columns(r, project_id)?;
    if columns.is_empty() && project_id.is_some() {
        return active_columns(r, None);
    }
    Ok(columns)
}

/// `KanbanColumn.get_valid_status_keys`.
pub fn valid_status_keys(r: &Reader, project_id: Option<i64>) -> Result<Vec<String>> {
    let columns = columns_with_global_fallback(r, project_id)?;
    if columns.is_empty() {
        return Ok(rules::FALLBACK_STATUS_KEYS
            .iter()
            .map(|k| (*k).to_owned())
            .collect());
    }
    Ok(columns.into_iter().map(|c| c.key).collect())
}

/// `KanbanColumn.initialize_default_columns`: false when the scope already has columns.
pub fn initialize_default_columns(tx: &Tx, project_id: Option<i64>) -> Result<bool> {
    if !all_columns(tx, project_id)?.is_empty() {
        return Ok(false);
    }
    let now = tx.now();
    for column in rules::DEFAULT_COLUMNS.iter() {
        tx.execute(
            "INSERT INTO kanban_columns (project_id, \"key\", label, icon, color, position, is_active,
                 is_system, is_complete_state, wip_limit, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, NULL, ?9, ?9)",
            params![
                project_id,
                column.key,
                column.label,
                column.icon,
                column.color,
                column.position,
                column.is_system,
                column.is_complete_state,
                now
            ],
        )?;
    }
    Ok(true)
}

/// `KanbanColumn.count_tasks_in_column` for the tasks of one project.
pub fn count_tasks_in_column(
    r: &Reader,
    project_id: i64,
    status_key: &str,
    exclude_task_id: Option<i64>,
) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM tasks WHERE project_id = ?1 AND status = ?2 AND id <> ?3",
        params![project_id, status_key, exclude_task_id.unwrap_or(0)],
        |row| row.get(0),
    )?)
}

fn count_tasks_for_column(r: &Reader, column: &Column) -> Result<i64> {
    match column.project_id {
        Some(pid) => Ok(r.query_row(
            "SELECT count(*) FROM tasks WHERE project_id = ?1 AND status = ?2",
            params![pid, column.key],
            |row| row.get(0),
        )?),
        None => Ok(r.query_row(
            "SELECT count(*) FROM tasks WHERE status = ?1",
            [&column.key],
            |row| row.get(0),
        )?),
    }
}

/// `KanbanColumn.would_exceed_wip` with the tasks in the database.
pub fn would_exceed_wip(
    r: &Reader,
    column: &Column,
    project_id: i64,
    extra: i64,
    exclude_task_id: Option<i64>,
) -> Result<bool> {
    if !rules::has_wip_limit(column.wip_limit) {
        return Ok(false);
    }
    let current = count_tasks_in_column(r, project_id, &column.key, exclude_task_id)?;
    Ok(rules::would_exceed_wip(column.wip_limit, current, extra))
}

/// `KanbanColumn.wip_violation_message`.
pub fn wip_violation_message(
    r: &Reader,
    project_id: i64,
    new_status: &str,
    task_id: Option<i64>,
) -> Result<Option<String>> {
    if project_id <= 0 || new_status.trim().is_empty() {
        return Ok(None);
    }
    if let Some(id) = task_id {
        let current: Option<String> = r
            .query_row("SELECT status FROM tasks WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        if current.as_deref() == Some(new_status) {
            return Ok(None);
        }
    }
    let Some(column) = column_for_status(r, new_status, Some(project_id))? else {
        return Ok(None);
    };
    if !rules::has_wip_limit(column.wip_limit) {
        return Ok(None);
    }
    let current = count_tasks_in_column(r, project_id, new_status, task_id)?;
    Ok(rules::wip_violation_message(
        &column.label,
        column.wip_limit,
        current,
    ))
}

fn announce(tx: &Tx, payload: Value, project_id: Option<i64>) -> Result<()> {
    match project_id {
        Some(pid) => tx.event_for(
            "kanban_columns_updated",
            payload,
            &Audience::new().project(pid),
        ),
        None => tx.event("kanban_columns_updated", payload),
    }
}

fn check_project(r: &Reader, project_id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM projects WHERE id = ?1",
            [project_id],
            |row| row.get(0),
        )
        .optional()?;
    if found.is_none() {
        return Err(Error::field("project_id", "Choose a project."));
    }
    Ok(())
}

fn clean_wip(limit: Option<i64>) -> Option<i64> {
    limit.filter(|n| *n >= 1)
}

/// `KanbanColumn.reorder_columns`.
pub fn reorder_columns(tx: &Tx, column_ids: &[i64], project_id: Option<i64>) -> Result<()> {
    let now = tx.now();
    for (position, id) in column_ids.iter().enumerate() {
        let Some(column) = find_column(tx, *id)? else {
            continue;
        };
        if column.project_id != project_id {
            continue;
        }
        let position = position as i64;
        if column.position == position {
            continue;
        }
        tx.execute(
            "UPDATE kanban_columns SET position = ?1, updated_at = ?2 WHERE id = ?3",
            params![position, now, id],
        )?;
        let mut moved = column.clone();
        moved.position = position;
        moved.updated_at = now;
        tx.log(
            Change::updated("kanban_column", *id, &moved.label)
                .describe("Kanban column reordered")
                .before(&column)
                .after(&moved),
        )?;
    }
    announce(
        tx,
        json!({"id": project_id.unwrap_or(0), "action": "reordered", "project_id": project_id}),
        project_id,
    )
}

pub struct NewColumn {
    pub project_id: Option<i64>,
    pub key: String,
    pub label: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub position: Option<i64>,
    pub is_active: Option<bool>,
    pub is_system: Option<bool>,
    pub is_complete_state: Option<bool>,
    pub wip_limit: Option<i64>,
}

pub fn create_column(tx: &Tx, new: NewColumn) -> Result<Column> {
    let label = rules::required_name(&new.label, "label", "Enter a label for the column.")?;
    let key = rules::normalize_key(&new.key);
    if key.is_empty() {
        return Err(Error::field("key", "Enter a key for the column."));
    }
    if let Some(pid) = new.project_id {
        check_project(tx, pid)?;
    }
    if column_by_key(tx, &key, new.project_id)?.is_some() {
        let where_to = if new.project_id.is_some() {
            "for this project"
        } else {
            "globally"
        };
        let message = format!("A column with key \"{key}\" already exists {where_to}");
        return Err(Error::conflict(message.clone()).and_field("key", message));
    }
    let position = match new.position {
        Some(p) => p,
        None => {
            let (clause, value) = scope_sql(new.project_id);
            let sql = format!(
                "SELECT coalesce(max(position), -1) + 1 FROM kanban_columns WHERE {clause}"
            );
            match value {
                Some(pid) => tx.query_row(&sql, [pid], |row| row.get(0))?,
                None => tx.query_row(&sql, [], |row| row.get(0))?,
            }
        }
    };
    let icon = new
        .icon
        .map(|i| i.trim().to_owned())
        .filter(|i| !i.is_empty())
        .unwrap_or_else(|| "fas fa-circle".to_owned());
    let color = new
        .color
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "secondary".to_owned());
    let now = tx.now();
    tx.execute(
        "INSERT INTO kanban_columns (project_id, \"key\", label, icon, color, position, is_active,
             is_system, is_complete_state, wip_limit, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            new.project_id,
            key,
            label,
            icon,
            color,
            position,
            new.is_active.unwrap_or(true),
            new.is_system.unwrap_or(false),
            new.is_complete_state.unwrap_or(false),
            clean_wip(new.wip_limit),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let column = get_column(tx, id)?;
    tx.log(Change::created("kanban_column", id, &column.label).after(&column))?;
    announce(
        tx,
        json!({
            "id": id,
            "action": "created",
            "column_id": id,
            "column_key": column.key,
            "project_id": column.project_id,
        }),
        column.project_id,
    )?;
    Ok(column)
}

#[derive(Default)]
pub struct ColumnChange {
    pub key: Option<String>,
    pub label: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub position: Option<i64>,
    pub is_active: Option<bool>,
    pub is_complete_state: Option<bool>,
    /// `Some(None)` removes the limit.
    pub wip_limit: Option<Option<i64>>,
}

pub fn update_column(tx: &Tx, id: i64, change: ColumnChange) -> Result<Column> {
    let old = get_column(tx, id)?;
    let key = match change.key {
        Some(raw) => {
            let key = rules::normalize_key(&raw);
            if key.is_empty() {
                return Err(Error::field("key", "Enter a key for the column."));
            }
            if let Some(existing) = column_by_key(tx, &key, old.project_id)?
                && existing.id != id
            {
                let where_to = if old.project_id.is_some() {
                    "for this project"
                } else {
                    "globally"
                };
                let message = format!("A column with key \"{key}\" already exists {where_to}");
                return Err(Error::conflict(message.clone()).and_field("key", message));
            }
            key
        }
        None => old.key.clone(),
    };
    let label = match change.label {
        Some(raw) => rules::required_name(&raw, "label", "Enter a label for the column.")?,
        None => old.label.clone(),
    };
    let icon = match change.icon {
        Some(raw) => raw.trim().to_owned(),
        None => old.icon.clone(),
    };
    let color = match change.color {
        Some(raw) => raw.trim().to_owned(),
        None => old.color.clone(),
    };
    let position = change.position.unwrap_or(old.position);
    let is_active = change.is_active.unwrap_or(old.is_active);
    let is_complete_state = change.is_complete_state.unwrap_or(old.is_complete_state);
    let wip_limit = match change.wip_limit {
        Some(value) => clean_wip(value),
        None => old.wip_limit,
    };
    let now = tx.now();
    tx.execute(
        "UPDATE kanban_columns SET \"key\" = ?1, label = ?2, icon = ?3, color = ?4, position = ?5,
             is_active = ?6, is_complete_state = ?7, wip_limit = ?8, updated_at = ?9 WHERE id = ?10",
        params![
            key,
            label,
            icon,
            color,
            position,
            is_active,
            is_complete_state,
            wip_limit,
            now,
            id
        ],
    )?;
    let column = get_column(tx, id)?;
    tx.log(
        Change::updated("kanban_column", id, &column.label)
            .before(&old)
            .after(&column),
    )?;
    announce(
        tx,
        json!({
            "id": id,
            "action": "updated",
            "column_id": id,
            "column_key": column.key,
            "project_id": column.project_id,
        }),
        column.project_id,
    )?;
    Ok(column)
}

pub fn toggle_column(tx: &Tx, id: i64) -> Result<Column> {
    let old = get_column(tx, id)?;
    let now = tx.now();
    tx.execute(
        "UPDATE kanban_columns SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![!old.is_active, now, id],
    )?;
    let column = get_column(tx, id)?;
    tx.log(
        Change::updated("kanban_column", id, &column.label)
            .describe(if column.is_active {
                "Kanban column activated"
            } else {
                "Kanban column deactivated"
            })
            .before(&old)
            .after(&column),
    )?;
    announce(
        tx,
        json!({
            "id": id,
            "action": "toggled",
            "column_id": id,
            "column_key": column.key,
            "project_id": column.project_id,
        }),
        column.project_id,
    )?;
    Ok(column)
}

pub fn delete_column(tx: &Tx, id: i64) -> Result<()> {
    let column = get_column(tx, id)?;
    if column.is_system {
        return Err(Error::invalid("Cannot delete system column"));
    }
    let tasks = count_tasks_for_column(tx, &column)?;
    if tasks > 0 {
        return Err(Error::conflict(format!(
            "Cannot delete column with {tasks} task(s). Move or delete tasks first."
        )));
    }
    tx.execute("DELETE FROM kanban_columns WHERE id = ?1", [id])?;
    tx.log(Change::deleted("kanban_column", id, &column.label).before(&column))?;
    announce(
        tx,
        json!({
            "id": id,
            "action": "deleted",
            "column_id": id,
            "column_key": column.key,
            "project_id": column.project_id,
        }),
        column.project_id,
    )
}

// ---------------------------------------------------------------------------
// Board templates
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub columns: Vec<ColumnSpec>,
    pub column_count: i64,
    pub created_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const TEMPLATE_COLUMNS: &str = "id, name, description, columns, created_by, created_at, updated_at";

fn read_template(row: &Row) -> twb_core::rusqlite::Result<Template> {
    let text: String = row.get(3)?;
    let columns: Vec<ColumnSpec> = serde_json::from_str(&text)
        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    Ok(Template {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        column_count: columns.len() as i64,
        columns,
        created_by: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

pub fn list_templates(r: &Reader) -> Result<Vec<Template>> {
    let mut q = r.prepare(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM kanban_board_templates ORDER BY name ASC, id ASC"
    ))?;
    Ok(q.query_map([], read_template)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

pub fn find_template(r: &Reader, id: i64) -> Result<Option<Template>> {
    Ok(r.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM kanban_board_templates WHERE id = ?1"),
        [id],
        read_template,
    )
    .optional()?)
}

pub fn get_template(r: &Reader, id: i64) -> Result<Template> {
    find_template(r, id)?.ok_or_else(|| Error::not_found("Board template not found"))
}

/// `KanbanBoardTemplate.spec_from_column`.
pub fn spec_from_column(column: &Column) -> ColumnSpec {
    ColumnSpec {
        key: column.key.clone(),
        label: column.label.clone(),
        icon: column.icon.clone(),
        color: column.color.clone(),
        position: Some(column.position),
        is_complete_state: column.is_complete_state,
        wip_limit: column.wip_limit,
    }
}

fn duplicate_template_name(r: &Reader, name: &str, except: Option<i64>) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM kanban_board_templates WHERE lower(name) = lower(?1) AND id <> ?2 LIMIT 1",
            params![name, except.unwrap_or(0)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// `KanbanBoardTemplate.from_columns`: a snapshot of the columns of a scope.
pub fn save_template(
    tx: &Tx,
    user: &User,
    name: &str,
    description: Option<&str>,
    project_id: Option<i64>,
) -> Result<Template> {
    let name = rules::required_name(name, "name", "Enter a name for the template.")?;
    if let Some(pid) = project_id {
        check_project(tx, pid)?;
    }
    if duplicate_template_name(tx, &name, None)? {
        return Err(Error::conflict("A template with that name already exists"));
    }
    let columns = all_columns(tx, project_id)?;
    if columns.is_empty() {
        return Err(Error::invalid(
            "There are no columns to save for this board",
        ));
    }
    let specs: Vec<ColumnSpec> = columns.iter().map(spec_from_column).collect();
    let json_text = serde_json::to_string(&specs).map_err(Error::internal)?;
    let description = description.map(str::trim).filter(|d| !d.is_empty());
    let now = tx.now();
    tx.execute(
        "INSERT INTO kanban_board_templates (name, description, columns, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![name, description, json_text, user.id, now],
    )?;
    let template = get_template(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("kanban_board_template", template.id, &template.name).after(&template))?;
    Ok(template)
}

/// `KanbanBoardTemplate.apply_to_project`: columns of the template for a scope; returns how many were made.
pub fn apply_template(
    tx: &Tx,
    template_id: i64,
    project_id: Option<i64>,
    replace: bool,
) -> Result<(i64, Template)> {
    let template = get_template(tx, template_id)?;
    if let Some(pid) = project_id {
        check_project(tx, pid)?;
    }
    let mut existing_keys: HashSet<String> = HashSet::new();
    if replace {
        for column in all_columns(tx, project_id)? {
            tx.execute("DELETE FROM kanban_columns WHERE id = ?1", [column.id])?;
            tx.log(Change::deleted("kanban_column", column.id, &column.label).before(&column))?;
        }
    } else {
        for column in all_columns(tx, project_id)? {
            existing_keys.insert(column.key);
        }
    }
    let now = tx.now();
    let mut created = 0;
    for (index, spec) in template.columns.iter().enumerate() {
        let key = spec.key.trim().to_owned();
        if key.is_empty() || existing_keys.contains(&key) {
            continue;
        }
        let label = if spec.label.trim().is_empty() {
            key.clone()
        } else {
            spec.label.trim().to_owned()
        };
        let icon = if spec.icon.trim().is_empty() {
            "fas fa-circle".to_owned()
        } else {
            spec.icon.trim().to_owned()
        };
        let color = if spec.color.trim().is_empty() {
            "secondary".to_owned()
        } else {
            spec.color.trim().to_owned()
        };
        let position = spec.position.unwrap_or(index as i64);
        tx.execute(
            "INSERT INTO kanban_columns (project_id, \"key\", label, icon, color, position, is_active,
                 is_system, is_complete_state, wip_limit, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, ?7, ?8, ?9, ?9)",
            params![
                project_id,
                key,
                label,
                icon,
                color,
                position,
                spec.is_complete_state,
                clean_wip(spec.wip_limit),
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let column = get_column(tx, id)?;
        tx.log(Change::created("kanban_column", id, &column.label).after(&column))?;
        existing_keys.insert(key);
        created += 1;
    }
    announce(
        tx,
        json!({
            "id": project_id.unwrap_or(template.id),
            "action": "template_applied",
            "template_id": template.id,
            "project_id": project_id,
        }),
        project_id,
    )?;
    Ok((created, template))
}

pub fn delete_template(tx: &Tx, id: i64) -> Result<Template> {
    let template = get_template(tx, id)?;
    tx.execute("DELETE FROM kanban_board_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("kanban_board_template", id, &template.name).before(&template))?;
    Ok(template)
}

// ---------------------------------------------------------------------------
// The board
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectOption {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserOption {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardAssignee {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardTask {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub project_code: String,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub priority_display: String,
    pub priority_class: String,
    pub due_date: Option<Date>,
    pub is_overdue: bool,
    pub estimated_hours: Option<Dec4>,
    pub progress_percentage: Dec4,
    pub created_at: Instant,
    pub assignees: Vec<BoardAssignee>,
    pub assignee_ids: Vec<i64>,
    pub checklist_total: i64,
    pub checklist_done: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Options {
    pub projects: Vec<ProjectOption>,
    pub users: Vec<UserOption>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Board {
    pub columns: Vec<Column>,
    pub tasks: Vec<BoardTask>,
    pub projects: Vec<ProjectOption>,
    pub users: Vec<UserOption>,
    pub active_timer_task_id: Option<i64>,
}

fn assignees_for(r: &Reader, ids: &[i64]) -> Result<HashMap<i64, Vec<BoardAssignee>>> {
    let mut map: HashMap<i64, Vec<BoardAssignee>> = HashMap::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let mut q = r.prepare(&format!(
        "SELECT ta.task_id, u.id, u.username, u.full_name FROM task_assignees ta
         JOIN users u ON u.id = ta.user_id WHERE ta.task_id IN ({list}) ORDER BY ta.id ASC"
    ))?;
    let rows = q.query_map([], |row| {
        let username: String = row.get(2)?;
        let full_name: Option<String> = row.get(3)?;
        Ok((
            row.get::<_, i64>(0)?,
            BoardAssignee {
                id: row.get(1)?,
                display_name: twb_tasks::store::display_name(&username, full_name.as_deref()),
                username,
            },
        ))
    })?;
    for row in rows {
        let (task_id, assignee) = row?;
        map.entry(task_id).or_default().push(assignee);
    }
    Ok(map)
}

/// Active projects this person may see, and active people, for the filters and forms.
pub fn options(r: &Reader, user: &User) -> Result<Options> {
    let scope = user.scope(r)?;
    let condition = scope.projects("p.id");
    let mut q = r.prepare(&format!(
        "SELECT p.id, p.name FROM projects p WHERE p.status = 'active' AND ({condition})
         ORDER BY p.last_used_at IS NULL, p.last_used_at DESC, p.name ASC"
    ))?;
    let projects = q
        .query_map([], |row| {
            Ok(ProjectOption {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q = r.prepare(
        "SELECT id, username, full_name FROM users WHERE is_active = 1 ORDER BY full_name, username",
    )?;
    let users = q
        .query_map([], |row| {
            let username: String = row.get(1)?;
            let full_name: Option<String> = row.get(2)?;
            Ok(UserOption {
                id: row.get(0)?,
                display_name: twb_tasks::store::display_name(&username, full_name.as_deref()),
                username,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(Options { projects, users })
}

/// The columns and tasks the board shows, for the project and people filters.
pub fn board(r: &Reader, user: &User, project_ids: &[i64], user_ids: &[i64]) -> Result<Board> {
    let column_project = if project_ids.len() == 1 {
        Some(project_ids[0])
    } else {
        None
    };
    let columns = columns_with_global_fallback(r, column_project)?;
    let complete_keys: HashSet<String> = {
        let mut set: HashSet<String> = ["done".to_owned()].into_iter().collect();
        let mut q = r.prepare(
            "SELECT \"key\" FROM kanban_columns WHERE is_active = 1 AND is_complete_state = 1",
        )?;
        for row in q.query_map([], |row| row.get::<_, String>(0))? {
            set.insert(row?);
        }
        set
    };

    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    if !user.is_admin && !user.can("view_all_tasks") {
        clauses.push(
            "(t.id IN (SELECT task_id FROM task_assignees WHERE user_id = ?) OR t.created_by = ?)"
                .to_owned(),
        );
        values.push(SqlValue::Integer(user.id));
        values.push(SqlValue::Integer(user.id));
    } else {
        // As the task list: a person with view_all_tasks sees only the tasks of the projects
        // they may open.
        let condition = user.scope(r)?.projects("t.project_id");
        if condition != "1=1" {
            clauses.push(condition);
        }
    }
    if !project_ids.is_empty() {
        clauses.push(format!(
            "t.project_id IN ({})",
            project_ids
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if !user_ids.is_empty() {
        clauses.push(format!(
            "t.id IN (SELECT task_id FROM task_assignees WHERE user_id IN ({}))",
            user_ids
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    let condition = if clauses.is_empty() {
        "1=1".to_owned()
    } else {
        clauses
            .iter()
            .map(|c| format!("({c})"))
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    let today = r.today_for(user)?;
    let sql = format!(
        "SELECT t.id, t.project_id, p.name, p.code, t.name, t.description, t.status, t.priority,
                t.due_date, t.estimated_hours, t.created_at,
                (SELECT coalesce(sum(te.duration_seconds), 0) FROM time_entries te
                 WHERE te.task_id = t.id AND te.end_time IS NOT NULL),
                (SELECT count(*) FROM task_checklist_items ci WHERE ci.task_id = t.id),
                (SELECT count(*) FROM task_checklist_items ci WHERE ci.task_id = t.id AND ci.is_done = 1)
         FROM tasks t JOIN projects p ON p.id = t.project_id
         WHERE {condition}
         ORDER BY CASE t.priority WHEN 'urgent' THEN 4 WHEN 'high' THEN 3 WHEN 'medium' THEN 2 ELSE 1 END DESC,
                  t.due_date ASC, t.created_at ASC, t.id ASC"
    );
    let mut q = r.prepare(&sql)?;
    let mut tasks = q
        .query_map(params_from_iter(values.iter()), |row| {
            let project_name: String = row.get(2)?;
            let code: Option<String> = row.get(3)?;
            let status: String = row.get(6)?;
            let priority: String = row.get(7)?;
            let due_date: Option<Date> = row.get(8)?;
            let estimated_hours: Option<Dec4> = row.get(9)?;
            let seconds: i64 = row.get(11)?;
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                project_name,
                code,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                status,
                priority,
                due_date,
                estimated_hours,
                row.get::<_, Instant>(10)?,
                seconds,
                row.get::<_, i64>(12)?,
                row.get::<_, i64>(13)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let ids: Vec<i64> = tasks.iter().map(|t| t.0).collect();
    let mut assignees = assignees_for(r, &ids)?;
    let mut out = Vec::with_capacity(tasks.len());
    for t in tasks.drain(..) {
        let total = twb_tasks::rules::hours(t.11)?;
        let progress = twb_tasks::rules::progress_percentage(total, t.9)?;
        let closed = complete_keys.contains(&t.6) || t.6 == "cancelled";
        let mine = assignees.remove(&t.0).unwrap_or_default();
        out.push(BoardTask {
            id: t.0,
            project_id: t.1,
            project_code: twb_tasks::rules::project_code(t.3.as_deref(), &t.2),
            project_name: t.2,
            name: t.4,
            description: t.5,
            is_overdue: t.8.is_some_and(|d| today > d) && !closed,
            status: t.6,
            priority_display: twb_tasks::rules::priority_display(&t.7),
            priority_class: twb_tasks::rules::priority_class(&t.7),
            priority: t.7,
            due_date: t.8,
            estimated_hours: t.9,
            created_at: t.10,
            progress_percentage: progress,
            assignee_ids: mine.iter().map(|a| a.id).collect(),
            assignees: mine,
            checklist_total: t.12,
            checklist_done: t.13,
        });
    }

    let Options { projects, users } = options(r, user)?;
    let active_timer_task_id: Option<i64> = r
        .query_row(
            "SELECT task_id FROM time_entries WHERE user_id = ?1 AND end_time IS NULL AND task_id IS NOT NULL
             ORDER BY start_time DESC, id DESC LIMIT 1",
            [user.id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(Board {
        columns,
        tasks: out,
        projects,
        users,
        active_timer_task_id,
    })
}
