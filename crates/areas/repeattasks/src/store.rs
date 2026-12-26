//! Reading and writing `recurring_tasks` and `recurring_task_assignees`, the two tables of this area.
//! A task made from a template goes through the tasks area ([`twb_tasks::save_task`]).

use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as SqlValue;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Instant, ListQuery, Page, Reader, Result, Tx, User,
};

use crate::rules::{self, Frequency};

#[derive(Debug, Clone, Serialize, TS)]
pub struct Assignee {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecurringTask {
    pub id: i64,
    pub name: String,
    pub project_id: i64,
    pub project_name: Option<String>,
    pub frequency: Frequency,
    pub interval: i64,
    pub next_run_date: Date,
    pub end_date: Option<Date>,
    pub task_name_template: String,
    pub description: Option<String>,
    pub priority: String,
    pub estimated_hours: Option<Dec4>,
    pub assignee_ids: Vec<i64>,
    pub assigned_to: Option<i64>,
    pub assignees: Vec<Assignee>,
    pub is_active: bool,
    pub auto_assign: bool,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub last_created_at: Option<Instant>,
    pub tasks_created_count: i64,
}

const COLUMNS: &str =
    "r.id, r.name, r.project_id, p.name, r.frequency, r.interval, r.next_run_date, r.end_date,
    r.task_name_template, r.description, r.priority, r.estimated_hours, r.is_active, r.auto_assign,
    r.created_by, r.created_at, r.updated_at, r.last_created_at, r.tasks_created_count";
const FROM: &str = "recurring_tasks r LEFT JOIN projects p ON p.id = r.project_id";

fn read_row(row: &Row) -> twb_core::rusqlite::Result<RecurringTask> {
    Ok(RecurringTask {
        id: row.get(0)?,
        name: row.get(1)?,
        project_id: row.get(2)?,
        project_name: row.get(3)?,
        frequency: row.get(4)?,
        interval: row.get(5)?,
        next_run_date: row.get(6)?,
        end_date: row.get(7)?,
        task_name_template: row.get(8)?,
        description: row.get(9)?,
        priority: row.get(10)?,
        estimated_hours: row.get(11)?,
        assignee_ids: Vec::new(),
        assigned_to: None,
        assignees: Vec::new(),
        is_active: row.get(12)?,
        auto_assign: row.get(13)?,
        created_by: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        last_created_at: row.get(17)?,
        tasks_created_count: row.get(18)?,
    })
}

fn assignees_of(r: &Reader, id: i64) -> Result<Vec<Assignee>> {
    let mut q = r.prepare_cached(
        "SELECT u.id, u.username, u.full_name FROM recurring_task_assignees a JOIN users u ON u.id = a.user_id
         WHERE a.recurring_task_id = ?1 ORDER BY a.id",
    )?;
    let rows = q.query_map([id], |row| {
        let username: String = row.get(1)?;
        let full_name: Option<String> = row.get(2)?;
        Ok(Assignee {
            id: row.get(0)?,
            display_name: twb_tasks::store::display_name(&username, full_name.as_deref()),
            username,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn with_assignees(r: &Reader, task: &mut RecurringTask) -> Result<()> {
    let assignees = assignees_of(r, task.id)?;
    task.assignee_ids = assignees.iter().map(|a| a.id).collect();
    task.assigned_to = task.assignee_ids.first().copied();
    task.assignees = assignees;
    Ok(())
}

pub fn find(r: &Reader, id: i64) -> Result<Option<RecurringTask>> {
    let mut q = r.prepare(&format!("SELECT {COLUMNS} FROM {FROM} WHERE r.id = ?1"))?;
    let mut task = q.query_row([id], read_row).optional()?;
    drop(q);
    if let Some(task) = &mut task {
        with_assignees(r, task)?;
    }
    Ok(task)
}

pub fn get(r: &Reader, id: i64) -> Result<RecurringTask> {
    find(r, id)?.ok_or_else(|| Error::not_found("Recurring task not found"))
}

/// Only the creator or an admin may see and change a template.
fn manageable(r: &Reader, user: &User, id: i64) -> Result<RecurringTask> {
    let task = get(r, id)?;
    if !user.is_admin && task.created_by != user.id {
        return Err(Error::not_found("Recurring task not found"));
    }
    Ok(task)
}

fn like_pattern(text: &str) -> String {
    format!(
        "%{}%",
        text.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

/// `status`: `active` or `inactive`; `None` is all of them.
pub fn page(
    r: &Reader,
    user: &User,
    project_id: Option<i64>,
    active: Option<bool>,
    query: &ListQuery,
) -> Result<Page<RecurringTask>> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    if !user.is_admin {
        clauses.push("r.created_by = ?".to_owned());
        values.push(SqlValue::Integer(user.id));
    }
    if let Some(pid) = project_id {
        clauses.push("r.project_id = ?".to_owned());
        values.push(SqlValue::Integer(pid));
    }
    if let Some(active) = active {
        clauses.push("r.is_active = ?".to_owned());
        values.push(SqlValue::Integer(i64::from(active)));
    }
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        clauses.push(
            "(twb_lower(r.name) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(coalesce(r.description, '')) LIKE twb_lower(?) ESCAPE '\\')"
                .to_owned(),
        );
        let like = like_pattern(q);
        values.push(SqlValue::Text(like.clone()));
        values.push(SqlValue::Text(like));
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
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM recurring_tasks r WHERE {condition}"),
        params_from_iter(values.iter()),
        |row| row.get(0),
    )?;
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(100).clamp(1, 100);
    let wanted = query.sort.as_deref().unwrap_or("name");
    let (name, direction) = match wanted.strip_prefix('-') {
        Some(n) => (n, "DESC"),
        None => (wanted, "ASC"),
    };
    let column = match name {
        "name" => "r.name",
        "next_run_date" => "r.next_run_date",
        "created_at" => "r.created_at",
        "updated_at" => "r.updated_at",
        "tasks_created_count" => "r.tasks_created_count",
        _ => {
            return Err(Error::field(
                "sort",
                "This list cannot be sorted like that.",
            ));
        }
    };
    let mut page_values = values.clone();
    page_values.push(SqlValue::Integer(i64::from(per_page)));
    page_values.push(SqlValue::Integer(i64::from((page - 1) * per_page)));
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE {condition} ORDER BY {column} {direction}, r.id ASC LIMIT ? OFFSET ?"
    ))?;
    let mut items = q
        .query_map(params_from_iter(page_values.iter()), read_row)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    for task in &mut items {
        with_assignees(r, task)?;
    }
    Ok(Page {
        items,
        total,
        page,
        per_page,
    })
}

#[derive(Debug, Serialize, TS)]
pub struct ProjectOption {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct UserOption {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct Options {
    pub projects: Vec<ProjectOption>,
    pub users: Vec<UserOption>,
}

/// Active projects and active people for the form, as the old `_active_projects` and `_active_users`.
pub fn options(r: &Reader) -> Result<Options> {
    let mut q = r.prepare("SELECT id, name FROM projects WHERE status = 'active' ORDER BY name")?;
    let projects = q
        .query_map([], |row| {
            Ok(ProjectOption {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut q = r.prepare(
        "SELECT id, username, full_name FROM users WHERE is_active = 1 ORDER BY username",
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

fn required_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        Err(Error::field("name", "Enter a name for the recurring task."))
    } else {
        Ok(name.to_owned())
    }
}

fn template_or_name(raw: Option<&str>, name: &str) -> String {
    raw.map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(name)
        .to_owned()
}

fn clean_text(raw: Option<String>) -> Option<String> {
    raw.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn check_project(r: &Reader, id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM projects WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    if found.is_none() {
        return Err(Error::field("project_id", "Choose a project."));
    }
    Ok(())
}

fn check_users(r: &Reader, ids: &[i64]) -> Result<()> {
    for id in ids {
        let found: Option<i64> = r
            .query_row("SELECT id FROM users WHERE id = ?1", [id], |row| row.get(0))
            .optional()?;
        if found.is_none() {
            return Err(Error::field("assignee_ids", "Choose people from the list."));
        }
    }
    Ok(())
}

fn validated_interval(raw: Option<i64>) -> Result<i64> {
    match raw {
        None | Some(0) => Ok(1),
        Some(n) if n < 0 => Err(Error::field("interval", "The interval must be 1 or more.")),
        Some(n) => Ok(n),
    }
}

fn check_hours(raw: Option<Dec4>) -> Result<Option<Dec4>> {
    if raw.is_some_and(|h| h < Dec4::ZERO) {
        return Err(Error::field("estimated_hours", "Enter hours of 0 or more."));
    }
    Ok(raw)
}

fn set_assignees(tx: &Tx, task_id: i64, ids: &[i64], now: Instant) -> Result<()> {
    let mut q = tx.prepare(
        "SELECT user_id FROM recurring_task_assignees WHERE recurring_task_id = ?1 ORDER BY id",
    )?;
    let current: Vec<i64> = q
        .query_map([task_id], |row| row.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    for old in &current {
        if !ids.contains(old) {
            tx.execute(
                "DELETE FROM recurring_task_assignees WHERE recurring_task_id = ?1 AND user_id = ?2",
                params![task_id, old],
            )?;
        }
    }
    for id in ids {
        if !current.contains(id) {
            tx.execute(
                "INSERT INTO recurring_task_assignees (recurring_task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                params![task_id, id, now],
            )?;
        }
    }
    Ok(())
}

pub struct NewRecurringTask {
    pub name: String,
    pub project_id: Option<i64>,
    pub frequency: String,
    pub interval: Option<i64>,
    pub next_run_date: Option<Date>,
    pub end_date: Option<Date>,
    pub task_name_template: Option<String>,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub estimated_hours: Option<Dec4>,
    pub assignee_ids: Vec<i64>,
    pub auto_assign: bool,
}

pub fn create(tx: &Tx, user: &User, new: NewRecurringTask) -> Result<RecurringTask> {
    let name = required_name(&new.name)?;
    let project_id = new
        .project_id
        .ok_or_else(|| Error::field("project_id", "Choose a project."))?;
    check_project(tx, project_id)?;
    let frequency = Frequency::parse(&new.frequency)?;
    let interval = validated_interval(new.interval)?;
    let next_run_date = new
        .next_run_date
        .ok_or_else(|| Error::field("next_run_date", "Choose the next run date."))?;
    let task_name_template = template_or_name(new.task_name_template.as_deref(), &name);
    let description = clean_text(new.description);
    let priority = rules::priority(new.priority.as_deref().unwrap_or("medium"))?;
    let estimated_hours = check_hours(new.estimated_hours)?;
    check_users(tx, &new.assignee_ids)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO recurring_tasks (name, project_id, frequency, interval, next_run_date, end_date,
             task_name_template, description, priority, estimated_hours, is_active, auto_assign,
             created_by, created_at, updated_at, tasks_created_count)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11, ?12, ?13, ?13, 0)",
        params![
            name,
            project_id,
            frequency,
            interval,
            next_run_date,
            new.end_date,
            task_name_template,
            description,
            priority,
            estimated_hours,
            new.auto_assign,
            user.id,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    set_assignees(tx, id, &new.assignee_ids, now)?;
    let task = get(tx, id)?;
    tx.log(Change::created("recurring_task", id, &task.name).after(&task))?;
    tx.event_for(
        "recurring_task.created",
        json!({"id": id}),
        &Audience::new().user(user.id),
    )?;
    Ok(task)
}

/// A field that is `None` stays as it is. `Some(None)` clears it.
#[derive(Default)]
pub struct Edit {
    pub name: Option<String>,
    pub project_id: Option<i64>,
    pub frequency: Option<String>,
    pub interval: Option<i64>,
    pub next_run_date: Option<Date>,
    pub end_date: Option<Option<Date>>,
    pub task_name_template: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub priority: Option<String>,
    pub estimated_hours: Option<Option<Dec4>>,
    pub assignee_ids: Option<Vec<i64>>,
    pub auto_assign: Option<bool>,
}

pub fn update(tx: &Tx, user: &User, id: i64, edit: Edit) -> Result<RecurringTask> {
    let old = manageable(tx, user, id)?;
    let name = match edit.name {
        Some(raw) => required_name(&raw)?,
        None => old.name.clone(),
    };
    let project_id = match edit.project_id {
        Some(pid) => {
            check_project(tx, pid)?;
            pid
        }
        None => old.project_id,
    };
    let frequency = match edit.frequency {
        Some(raw) => Frequency::parse(&raw)?,
        None => old.frequency,
    };
    let interval = match edit.interval {
        Some(n) => validated_interval(Some(n))?,
        None => old.interval,
    };
    let next_run_date = edit.next_run_date.unwrap_or(old.next_run_date);
    let end_date = match edit.end_date {
        Some(value) => value,
        None => old.end_date,
    };
    let task_name_template = match edit.task_name_template {
        Some(Some(raw)) => template_or_name(Some(&raw), &name),
        Some(None) => name.clone(),
        None => old.task_name_template.clone(),
    };
    let description = match edit.description {
        Some(value) => clean_text(value),
        None => old.description.clone(),
    };
    let priority = match edit.priority {
        Some(raw) => rules::priority(&raw)?,
        None => old.priority.clone(),
    };
    let estimated_hours = match edit.estimated_hours {
        Some(value) => check_hours(value)?,
        None => old.estimated_hours,
    };
    let auto_assign = edit.auto_assign.unwrap_or(old.auto_assign);
    let now = tx.now();
    if let Some(ids) = &edit.assignee_ids {
        check_users(tx, ids)?;
        set_assignees(tx, id, ids, now)?;
    }
    tx.execute(
        "UPDATE recurring_tasks SET name = ?1, project_id = ?2, frequency = ?3, interval = ?4,
             next_run_date = ?5, end_date = ?6, task_name_template = ?7, description = ?8,
             priority = ?9, estimated_hours = ?10, auto_assign = ?11, updated_at = ?12 WHERE id = ?13",
        params![
            name,
            project_id,
            frequency,
            interval,
            next_run_date,
            end_date,
            task_name_template,
            description,
            priority,
            estimated_hours,
            auto_assign,
            now,
            id
        ],
    )?;
    let task = get(tx, id)?;
    tx.log(
        Change::updated("recurring_task", id, &task.name)
            .before(&old)
            .after(&task),
    )?;
    tx.event_for(
        "recurring_task.updated",
        json!({"id": id}),
        &Audience::new().user(old.created_by),
    )?;
    Ok(task)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = manageable(tx, user, id)?;
    tx.execute(
        "DELETE FROM recurring_task_assignees WHERE recurring_task_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM recurring_tasks WHERE id = ?1", [id])?;
    tx.log(Change::deleted("recurring_task", id, &old.name).before(&old))?;
    tx.event_for(
        "recurring_task.deleted",
        json!({"id": id}),
        &Audience::new().user(old.created_by),
    )
}

pub fn toggle(tx: &Tx, user: &User, id: i64) -> Result<RecurringTask> {
    let old = manageable(tx, user, id)?;
    let now = tx.now();
    tx.execute(
        "UPDATE recurring_tasks SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![!old.is_active, now, id],
    )?;
    let task = get(tx, id)?;
    tx.log(
        Change::updated("recurring_task", id, &task.name)
            .describe(if task.is_active {
                "Recurring task activated"
            } else {
                "Recurring task deactivated"
            })
            .before(&old)
            .after(&task),
    )?;
    tx.event_for(
        "recurring_task.updated",
        json!({"id": id}),
        &Audience::new().user(old.created_by),
    )?;
    Ok(task)
}

/// Makes a task now from the template, moves the next run date and counts it.
pub fn run_now(tx: &Tx, user: &User, id: i64) -> Result<(twb_tasks::store::Task, RecurringTask)> {
    let old = manageable(tx, user, id)?;
    if !old.is_active {
        return Err(Error::invalid("Recurring task is inactive"));
    }
    if let Some(end) = old.end_date
        && old.next_run_date > end
    {
        return Err(Error::invalid("Recurring task has passed its end date"));
    }
    let task_name = rules::task_name(&old.task_name_template, old.next_run_date);
    let assignee_ids = if old.auto_assign {
        vec![old.created_by]
    } else {
        old.assignee_ids.clone()
    };
    let priority = twb_tasks::rules::Priority::parse(&old.priority)?;
    let task = twb_tasks::save_task(
        tx,
        None,
        twb_tasks::store::TaskSave {
            id: None,
            name: Some(task_name),
            project_id: Some(old.project_id),
            description: old.description.clone(),
            status: Some("todo".to_owned()),
            priority: Some(priority),
            estimated_hours: old.estimated_hours,
            assignee_ids: Some(assignee_ids),
            created_by: Some(old.created_by),
            ..Default::default()
        },
    )?;
    let now = tx.now();
    let next = rules::next_run(old.next_run_date, old.frequency, old.interval)?;
    let active = !old.end_date.is_some_and(|end| next > end);
    tx.execute(
        "UPDATE recurring_tasks SET last_created_at = ?1, tasks_created_count = tasks_created_count + 1,
             next_run_date = ?2, is_active = ?3, updated_at = ?1 WHERE id = ?4",
        params![now, next, active, id],
    )?;
    let task_row = get(tx, id)?;
    tx.log(
        Change::updated("recurring_task", id, &task_row.name)
            .describe(format!("Task \"{}\" created from the template", task.name))
            .before(&old)
            .after(&task_row),
    )?;
    tx.event_for(
        "recurring_task.updated",
        json!({"id": id}),
        &Audience::new().user(old.created_by),
    )?;
    Ok((task, task_row))
}
