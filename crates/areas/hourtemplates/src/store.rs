//! Reading and writing `time_entry_templates`. The rules are those of the old
//! `app/models/time_entry_template.py` and the two sets of old routes
//! (`app/routes/api_v1.py` Time Entry Templates and `app/routes/time_entry_templates.py`).

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Dec4, Error, Instant, ListQuery, Reader, Result, Tx, User};

/// A template as the old `TimeEntryTemplate.to_dict()` gave it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Template {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    /// In hours for the API, as the old `default_duration` property.
    pub default_duration: Option<Dec4>,
    pub default_duration_minutes: Option<i64>,
    pub default_notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
    pub usage_count: i64,
    pub last_used_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const SELECT: &str = "SELECT t.id, t.user_id, t.name, t.description, t.project_id, p.name,
    t.task_id, k.name, t.default_duration_minutes, t.default_notes, t.tags, t.billable,
    t.usage_count, t.last_used_at, t.created_at, t.updated_at
    FROM time_entry_templates t
    LEFT JOIN projects p ON p.id = t.project_id
    LEFT JOIN tasks k ON k.id = t.task_id";

fn clean(text: Option<String>) -> Option<String> {
    text.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Minutes to hours with the precision of `Dec4`.
fn hours_of(minutes: Option<i64>) -> Result<Option<Dec4>> {
    match minutes {
        None => Ok(None),
        Some(m) => Ok(Some(Dec4::from_int(m)?.div_to(Dec4::from_int(60)?, 4)?)),
    }
}

fn read(row: &Row) -> twb_core::rusqlite::Result<Template> {
    let minutes: Option<i64> = row.get(8)?;
    let duration = hours_of(minutes)
        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    Ok(Template {
        id: row.get(0)?,
        user_id: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        project_id: row.get(4)?,
        project_name: row.get(5)?,
        task_id: row.get(6)?,
        task_name: row.get(7)?,
        default_duration: duration,
        default_duration_minutes: minutes,
        default_notes: row.get(9)?,
        tags: row.get(10)?,
        billable: row.get(11)?,
        usage_count: row.get(12)?,
        last_used_at: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Template>> {
    Ok(
        r.query_row(&format!("{SELECT} WHERE t.id = ?1"), [id], read)
            .optional()?,
    )
}

pub fn get(r: &Reader, id: i64) -> Result<Template> {
    find(r, id)?.ok_or_else(|| Error::not_found("Template not found"))
}

/// The templates of one person, most recently used first (old `/templates` list).
pub fn list_own(r: &Reader, user_id: i64) -> Result<Vec<Template>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE t.user_id = ?1 ORDER BY t.last_used_at DESC, t.id DESC"
    ))?;
    let rows = q.query_map([user_id], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The paging block of the old Flask `paginate`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Pagination {
    pub page: u32,
    pub per_page: u32,
    #[ts(type = "number")]
    pub total: i64,
    pub pages: i64,
    pub has_next: bool,
    pub has_prev: bool,
    pub next_page: Option<u32>,
    pub prev_page: Option<u32>,
}

/// The reply of the old `GET /api/v1/time-entry-templates`: `templates` and `pagination`, plus the
/// usual `items`, `total`, `page` and `per_page` of the list contract.
#[derive(Debug, Clone, Serialize, TS)]
pub struct TemplatePage {
    pub items: Vec<Template>,
    pub templates: Vec<Template>,
    #[ts(type = "number")]
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub pagination: Pagination,
}

const SORTS: &[(&str, &str)] = &[
    ("name", "t.name"),
    ("created_at", "t.created_at"),
    ("updated_at", "t.updated_at"),
    ("last_used_at", "t.last_used_at"),
    ("usage_count", "t.usage_count"),
    ("default_duration_minutes", "t.default_duration_minutes"),
];

fn order(sort: Option<&str>) -> Result<String> {
    let wanted = sort.filter(|s| !s.is_empty()).unwrap_or("-created_at");
    let (name, direction) = match wanted.strip_prefix('-') {
        Some(n) => (n, "DESC"),
        None => (wanted, "ASC"),
    };
    let column = SORTS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, sql)| *sql)
        .ok_or_else(|| Error::field("sort", "This list cannot be sorted like that."))?;
    Ok(format!(" ORDER BY {column} {direction}, t.id {direction}"))
}

const SEARCH: &[&str] = &["t.name", "t.description", "t.default_notes", "t.tags"];

/// One page of the templates of a person, as `GET /api/v1/time-entry-templates` gave it.
pub fn page(r: &Reader, user_id: i64, query: &ListQuery) -> Result<TemplatePage> {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(50).clamp(1, 100);
    let mut clauses = vec!["t.user_id = ?".to_owned()];
    let mut values: Vec<Value> = vec![Value::Integer(user_id)];
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        let like = format!(
            "%{}%",
            q.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let any: Vec<String> = SEARCH
            .iter()
            .map(|c| format!("twb_lower({c}) LIKE twb_lower(?) ESCAPE '\\'"))
            .collect();
        clauses.push(format!("({})", any.join(" OR ")));
        for _ in SEARCH {
            values.push(Value::Text(like.clone()));
        }
    }
    let condition = clauses.join(" AND ");
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM time_entry_templates t WHERE {condition}"),
        params_from_iter(&values),
        |row| row.get(0),
    )?;
    let sql = format!(
        "{SELECT} WHERE {condition}{} LIMIT {per_page} OFFSET {}",
        order(query.sort.as_deref())?,
        (page as u64 - 1) * per_page as u64
    );
    let mut q = r.prepare(&sql)?;
    let items: Vec<Template> = q
        .query_map(params_from_iter(&values), read)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let pages = if per_page == 0 {
        0
    } else {
        (total + per_page as i64 - 1) / per_page as i64
    };
    let has_next = (page as i64) < pages;
    let has_prev = page > 1;
    Ok(TemplatePage {
        templates: items.clone(),
        items,
        total,
        page,
        per_page,
        pagination: Pagination {
            page,
            per_page,
            total,
            pages,
            has_next,
            has_prev,
            next_page: has_next.then_some(page + 1),
            prev_page: has_prev.then_some(page - 1),
        },
    })
}

pub struct NewTemplate {
    pub name: String,
    pub description: Option<String>,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub default_duration_minutes: Option<i64>,
    pub default_notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
}

fn check_project(r: &Reader, project_id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM projects WHERE id = ?1", [project_id], |x| {
            x.get(0)
        })
        .optional()?;
    if found.is_none() {
        return Err(Error::field("project_id", "Project not found"));
    }
    Ok(())
}

fn check_task(r: &Reader, task_id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM tasks WHERE id = ?1", [task_id], |x| {
            x.get(0)
        })
        .optional()?;
    if found.is_none() {
        return Err(Error::field("task_id", "Task not found"));
    }
    Ok(())
}

fn same_name(r: &Reader, user_id: i64, name: &str, except: Option<i64>) -> Result<Option<i64>> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM time_entry_templates WHERE user_id = ?1 AND name = ?2 AND id <> ?3 ORDER BY id LIMIT 1",
            params![user_id, name, except.unwrap_or(0)],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found)
}

fn duplicate(name: &str) -> Error {
    Error::conflict(format!("Template \"{name}\" already exists"))
}

pub fn create(tx: &Tx, user: &User, new: NewTemplate) -> Result<Template> {
    let name = new.name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "Template name is required"));
    }
    if same_name(tx, user.id, &name, None)?.is_some() {
        return Err(duplicate(&name));
    }
    if let Some(project_id) = new.project_id {
        check_project(tx, project_id)?;
    }
    if let Some(task_id) = new.task_id {
        check_task(tx, task_id)?;
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO time_entry_templates (user_id, name, description, project_id, task_id,
             default_duration_minutes, default_notes, tags, billable, usage_count, last_used_at,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, NULL, ?10, ?10)",
        params![
            user.id,
            name,
            clean(new.description),
            new.project_id,
            new.task_id,
            new.default_duration_minutes,
            clean(new.default_notes),
            clean(new.tags),
            new.billable,
            now
        ],
    )?;
    let template = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("time_entry_template", template.id, &template.name).after(&template))?;
    tx.event_for(
        "time_entry_template.created",
        serde_json::json!({"id": template.id, "user_id": user.id, "template_id": template.id, "template_name": template.name}),
        &Audience::new().user(user.id),
    )?;
    Ok(template)
}

/// A field that is `None` stays. `Some(None)` removes the value.
#[derive(Default)]
pub struct Edit {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub project_id: Option<Option<i64>>,
    pub task_id: Option<Option<i64>>,
    pub default_duration_minutes: Option<Option<i64>>,
    pub default_notes: Option<Option<String>>,
    pub tags: Option<Option<String>>,
    pub billable: Option<bool>,
}

/// Only the owner or an admin may change a template (as the old API v1).
fn own_or_admin(template: &Template, actor: &User) -> Result<()> {
    if template.user_id != actor.id && !actor.is_admin {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::FORBIDDEN,
            "forbidden",
            "Access denied",
        ));
    }
    Ok(())
}

pub fn update(tx: &Tx, actor: &User, id: i64, edit: Edit) -> Result<Template> {
    let old = get(tx, id)?;
    own_or_admin(&old, actor)?;
    let name = match edit.name {
        Some(raw) => {
            let trimmed = raw.trim().to_owned();
            if trimmed.is_empty() {
                return Err(Error::field("name", "Template name is required"));
            }
            trimmed
        }
        None => old.name.clone(),
    };
    if name != old.name && same_name(tx, old.user_id, &name, Some(id))?.is_some() {
        return Err(duplicate(&name));
    }
    let project_id = match edit.project_id {
        Some(value) => value,
        None => old.project_id,
    };
    let task_id = match edit.task_id {
        Some(value) => value,
        None => old.task_id,
    };
    if let Some(pid) = project_id {
        check_project(tx, pid)?;
    }
    if let Some(tid) = task_id {
        check_task(tx, tid)?;
    }
    let description = match edit.description {
        Some(value) => clean(value),
        None => old.description.clone(),
    };
    let duration = match edit.default_duration_minutes {
        Some(value) => value,
        None => old.default_duration_minutes,
    };
    let notes = match edit.default_notes {
        Some(value) => clean(value),
        None => old.default_notes.clone(),
    };
    let tags = match edit.tags {
        Some(value) => clean(value),
        None => old.tags.clone(),
    };
    let billable = edit.billable.unwrap_or(old.billable);
    tx.execute(
        "UPDATE time_entry_templates SET name = ?1, description = ?2, project_id = ?3, task_id = ?4,
             default_duration_minutes = ?5, default_notes = ?6, tags = ?7, billable = ?8, updated_at = ?9
         WHERE id = ?10",
        params![
            name,
            description,
            project_id,
            task_id,
            duration,
            notes,
            tags,
            billable,
            tx.now(),
            id
        ],
    )?;
    let template = get(tx, id)?;
    tx.log(
        Change::updated("time_entry_template", id, &template.name)
            .before(&old)
            .after(&template),
    )?;
    tx.event_for(
        "time_entry_template.updated",
        serde_json::json!({"id": id, "user_id": old.user_id, "template_id": id, "template_name": template.name}),
        &Audience::new().user(old.user_id),
    )?;
    Ok(template)
}

pub fn delete(tx: &Tx, actor: &User, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    own_or_admin(&old, actor)?;
    tx.execute("DELETE FROM time_entry_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("time_entry_template", id, &old.name).before(&old))?;
    tx.event_for(
        "time_entry_template.deleted",
        serde_json::json!({"id": id, "user_id": old.user_id, "template_id": id, "template_name": old.name}),
        &Audience::new().user(old.user_id),
    )?;
    Ok(())
}

/// Records that a person used the template (old `record_usage`).
pub fn record_usage(tx: &Tx, user: &User, id: i64) -> Result<Template> {
    let old = get(tx, id)?;
    if old.user_id != user.id {
        return Err(Error::not_found("Template not found"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE time_entry_templates SET usage_count = usage_count + 1, last_used_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let template = get(tx, id)?;
    tx.log(
        Change::updated("time_entry_template", id, &template.name)
            .describe(format!("Used time entry template \"{}\"", template.name))
            .before(&old)
            .after(&template),
    )?;
    tx.event_for(
        "time_entry_template.used",
        serde_json::json!({
            "id": id, "user_id": user.id, "template_id": id,
            "template_name": template.name, "usage_count": template.usage_count
        }),
        &Audience::new().user(user.id),
    )?;
    Ok(template)
}

/// Listener for `time_entry.template_used` (time area): counts one use of a template.
pub fn on_template_used(tx: &Tx, payload: &serde_json::Value) -> Result<serde_json::Value> {
    let id = payload
        .get("id")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| Error::internal("time_entry.template_used needs id"))?;
    let user_id = payload
        .get("user_id")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| Error::internal("time_entry.template_used needs user_id"))?;
    tx.execute(
        "UPDATE time_entry_templates SET usage_count = usage_count + 1, last_used_at = ?1, updated_at = ?1
         WHERE id = ?2 AND user_id = ?3",
        params![tx.now(), id, user_id],
    )?;
    Ok(serde_json::Value::Null)
}
