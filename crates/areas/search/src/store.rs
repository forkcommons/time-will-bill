//! The global search of the old program (app/services/global_search_service.py), the old
//! app/utils/search.py utility and the mention list (`/api/users/search`).

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::{Date, Dec4, Instant, Reader, Result, User};

use crate::rules;

#[derive(Debug, Clone, Serialize, TS)]
pub struct SearchResult {
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    #[serde(rename = "category")]
    pub category: String,
    pub id: i64,
    pub title: String,
    pub description: String,
    pub url: String,
    pub badge: String,
}

fn project_results(r: &Reader, user: &User, like: &str, limit: i64) -> Result<Vec<SearchResult>> {
    let scope = user.scope(r)?;
    let sql = format!(
        "SELECT p.id, p.name, p.description FROM projects p
         WHERE p.status = 'active'
           AND (twb_lower(p.name) LIKE twb_lower(?1) OR twb_lower(p.description) LIKE twb_lower(?1))
           AND {}
         ORDER BY p.name, p.id LIMIT ?2",
        scope.projects("p.id")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![like, limit], |x| {
        Ok(SearchResult {
            kind: "project".to_owned(),
            category: "project".to_owned(),
            id: x.get(0)?,
            title: x.get(1)?,
            description: x.get::<_, Option<String>>(2)?.unwrap_or_default(),
            url: format!("/projects/{}", x.get::<_, i64>(0)?),
            badge: "Project".to_owned(),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn restricted(user: &User) -> bool {
    user.roles.iter().any(|role| role == "subcontractor")
}

fn portal_client(user: &User) -> bool {
    user.client_portal_enabled && user.client_id.is_some()
}

fn task_results(r: &Reader, user: &User, like: &str, limit: i64) -> Result<Vec<SearchResult>> {
    let scope = user.scope(r)?;
    let assignment = if !user.is_admin
        && !user.can("view_all_tasks")
        && !restricted(user)
        && !portal_client(user)
    {
        format!(
            " AND (t.id IN (SELECT task_id FROM task_assignees WHERE user_id = {})
                    OR t.created_by = {})",
            user.id, user.id
        )
    } else {
        String::new()
    };
    let sql = format!(
        "SELECT t.id, t.name, p.name, t.status FROM tasks t JOIN projects p ON p.id = t.project_id
         WHERE p.status = 'active'
           AND (twb_lower(t.name) LIKE twb_lower(?1) OR twb_lower(t.description) LIKE twb_lower(?1))
           AND {}{assignment}
         ORDER BY t.name, t.id LIMIT ?2",
        scope.projects("p.id")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![like, limit], |x| {
        let id: i64 = x.get(0)?;
        let name: String = x.get(1)?;
        let project: Option<String> = x.get(2)?;
        let status: Option<String> = x.get(3)?;
        let badge = match status.as_deref() {
            Some(s) if !s.is_empty() => rules::title_case(s),
            _ => "Task".to_owned(),
        };
        Ok(SearchResult {
            kind: "task".to_owned(),
            category: "task".to_owned(),
            id,
            title: name,
            description: project.unwrap_or_else(|| "No Project".to_owned()),
            url: format!("/tasks/{id}"),
            badge,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn client_results(r: &Reader, user: &User, like: &str, limit: i64) -> Result<Vec<SearchResult>> {
    let scope = user.scope(r)?;
    let sql = format!(
        "SELECT c.id, c.name, c.description, c.contact_person, c.email FROM clients c
         WHERE (twb_lower(c.name) LIKE twb_lower(?1) OR twb_lower(c.email) LIKE twb_lower(?1)
                OR twb_lower(c.description) LIKE twb_lower(?1) OR twb_lower(c.contact_person) LIKE twb_lower(?1))
           AND {}
         ORDER BY c.name, c.id LIMIT ?2",
        scope.clients("c.id")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![like, limit], |x| {
        let id: i64 = x.get(0)?;
        let description: Option<String> = x.get(2)?;
        let contact: Option<String> = x.get(3)?;
        let email: Option<String> = x.get(4)?;
        let description = description
            .filter(|s| !s.is_empty())
            .or_else(|| contact.filter(|s| !s.is_empty()))
            .or_else(|| email.filter(|s| !s.is_empty()))
            .unwrap_or_default();
        Ok(SearchResult {
            kind: "client".to_owned(),
            category: "client".to_owned(),
            id,
            title: x.get(1)?,
            description,
            url: format!("/clients/{id}"),
            badge: "Client".to_owned(),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn entry_results(r: &Reader, user: &User, like: &str, limit: i64) -> Result<Vec<SearchResult>> {
    let owner = if user.is_admin {
        String::new()
    } else {
        format!(" AND e.user_id = {}", user.id)
    };
    let sql = format!(
        "SELECT e.id, p.name, k.name, e.notes, e.tags, coalesce(e.duration_seconds, 0)
         FROM time_entries e LEFT JOIN projects p ON p.id = e.project_id
             LEFT JOIN tasks k ON k.id = e.task_id
         WHERE e.end_time IS NOT NULL
           AND (twb_lower(e.notes) LIKE twb_lower(?1) OR twb_lower(e.tags) LIKE twb_lower(?1)){owner}
         ORDER BY e.start_time DESC, e.id DESC LIMIT ?2"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![like, limit], |x| {
        let id: i64 = x.get(0)?;
        let project: Option<String> = x.get(1)?;
        let task: Option<String> = x.get(2)?;
        let notes: Option<String> = x.get(3)?;
        let tags: Option<String> = x.get(4)?;
        let seconds: i64 = x.get(5)?;
        let mut parts: Vec<String> = Vec::new();
        if let Some(project) = project.filter(|s| !s.is_empty()) {
            parts.push(project);
        }
        if let Some(task) = task.filter(|s| !s.is_empty()) {
            parts.push(format!("• {task}"));
        }
        let title = if parts.is_empty() {
            "Time Entry".to_owned()
        } else {
            parts.join(" ")
        };
        let mut description: String = notes
            .as_deref()
            .map(|n| n.chars().take(100).collect())
            .unwrap_or_default();
        if let Some(tags) = tags.filter(|t| !t.is_empty()) {
            description.push_str(&format!(" [{tags}]"));
        }
        Ok(SearchResult {
            kind: "entry".to_owned(),
            category: "entry".to_owned(),
            id,
            title,
            description,
            url: format!("/time-entries/{id}/edit"),
            badge: rules::duration_formatted(seconds),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The old `run_global_search`: results and the error text of each domain that failed.
pub fn run_global_search(
    r: &Reader,
    user: &User,
    query: &str,
    limit: i64,
    types_filter: &str,
) -> Result<(Vec<SearchResult>, BTreeMap<String, String>)> {
    let limit = rules::clamp_limit(limit);
    let types = rules::parse_types(types_filter);
    let like = rules::like_pattern(query);
    let mut results = Vec::new();
    let mut errors = BTreeMap::new();
    if types.contains(&"project") {
        match project_results(r, user, &like, limit) {
            Ok(mut list) => results.append(&mut list),
            Err(_) => {
                errors.insert("projects".to_owned(), "Search failed".to_owned());
            }
        }
    }
    if types.contains(&"task") {
        match task_results(r, user, &like, limit) {
            Ok(mut list) => results.append(&mut list),
            Err(_) => {
                errors.insert("tasks".to_owned(), "Search failed".to_owned());
            }
        }
    }
    if types.contains(&"client") {
        match client_results(r, user, &like, limit) {
            Ok(mut list) => results.append(&mut list),
            Err(_) => {
                errors.insert("clients".to_owned(), "Search failed".to_owned());
            }
        }
    }
    if types.contains(&"entry") {
        match entry_results(r, user, &like, limit) {
            Ok(mut list) => results.append(&mut list),
            Err(_) => {
                errors.insert("entries".to_owned(), "Search failed".to_owned());
            }
        }
    }
    Ok((results, errors))
}

// ---------------------------------------------------------------- old app/utils/search.py

fn utility_projects(r: &Reader, query: &str, limit: i64) -> Result<Vec<Value>> {
    let like = rules::like_pattern(query);
    let mut q = r.prepare(
        "SELECT p.id, p.name, p.description, p.status FROM projects p
         WHERE twb_lower(p.name) LIKE twb_lower(?1) OR twb_lower(p.description) LIKE twb_lower(?1)
         ORDER BY p.name, p.id LIMIT ?2",
    )?;
    let rows = q.query_map(params![like, limit], |x| {
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "name": x.get::<_, String>(1)?,
            "description": x.get::<_, Option<String>>(2)?,
            "status": x.get::<_, String>(3)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn utility_time_entries(
    r: &Reader,
    query: &str,
    user_id: Option<i64>,
    limit: i64,
) -> Result<Vec<Value>> {
    let like = rules::like_pattern(query);
    let mut q = r.prepare(
        "SELECT e.id, e.user_id, e.project_id, e.start_time, coalesce(e.duration_seconds, 0), e.notes, e.tags
         FROM time_entries e
         WHERE (twb_lower(e.notes) LIKE twb_lower(?1) OR twb_lower(e.tags) LIKE twb_lower(?1))
           AND (?2 IS NULL OR e.user_id = ?2)
         ORDER BY e.start_time DESC, e.id DESC LIMIT ?3",
    )?;
    let rows = q.query_map(params![like, user_id, limit], |x| {
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "user_id": x.get::<_, i64>(1)?,
            "project_id": x.get::<_, Option<i64>>(2)?,
            "start_time": x.get::<_, Instant>(3)?,
            "duration_seconds": x.get::<_, i64>(4)?,
            "notes": x.get::<_, Option<String>>(5)?,
            "tags": x.get::<_, Option<String>>(6)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn utility_tasks(r: &Reader, query: &str, limit: i64) -> Result<Vec<Value>> {
    let like = rules::like_pattern(query);
    let mut q = r.prepare(
        "SELECT t.id, t.project_id, t.name, t.status FROM tasks t
         WHERE twb_lower(t.name) LIKE twb_lower(?1) OR twb_lower(t.description) LIKE twb_lower(?1)
         ORDER BY t.priority DESC, t.created_at DESC, t.id DESC LIMIT ?2",
    )?;
    let rows = q.query_map(params![like, limit], |x| {
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "project_id": x.get::<_, i64>(1)?,
            "name": x.get::<_, String>(2)?,
            "status": x.get::<_, String>(3)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn utility_invoices(r: &Reader, query: &str, limit: i64) -> Result<Vec<Value>> {
    let like = rules::like_pattern(query);
    let mut q = r.prepare(
        "SELECT i.id, i.invoice_number, i.printed_number, i.client_name FROM invoices i
         WHERE twb_lower(i.invoice_number) LIKE twb_lower(?1)
            OR twb_lower(i.printed_number) LIKE twb_lower(?1)
            OR twb_lower(i.client_name) LIKE twb_lower(?1)
         ORDER BY i.created_at DESC, i.id DESC LIMIT ?2",
    )?;
    let rows = q.query_map(params![like, limit], |x| {
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "invoice_number": x.get::<_, Option<String>>(1)?,
            "printed_number": x.get::<_, Option<String>>(2)?,
            "client_name": x.get::<_, Option<String>>(3)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn utility_clients(r: &Reader, query: &str, limit: i64) -> Result<Vec<Value>> {
    let like = rules::like_pattern(query);
    let mut q = r.prepare(
        "SELECT c.id, c.name, c.email FROM clients c
         WHERE twb_lower(c.name) LIKE twb_lower(?1) OR twb_lower(c.email) LIKE twb_lower(?1)
            OR twb_lower(c.description) LIKE twb_lower(?1) OR twb_lower(c.contact_person) LIKE twb_lower(?1)
         ORDER BY c.name, c.id LIMIT ?2",
    )?;
    let rows = q.query_map(params![like, limit], |x| {
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "name": x.get::<_, String>(1)?,
            "email": x.get::<_, Option<String>>(2)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The old `global_search(query, user_id, limit_per_type)`: hits of each kind, `limit` each.
pub fn global_search(
    r: &Reader,
    user_id: Option<i64>,
    query: &str,
    limit_per_type: i64,
) -> Result<Value> {
    Ok(json!({
        "projects": utility_projects(r, query, limit_per_type)?,
        "time_entries": utility_time_entries(r, query, user_id, limit_per_type)?,
        "tasks": utility_tasks(r, query, limit_per_type)?,
        "invoices": utility_invoices(r, query, limit_per_type)?,
        "clients": utility_clients(r, query, limit_per_type)?,
    }))
}

// ---------------------------------------------------------------- /api/users/search

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserHit {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

/// Active people for the mention list, by user name or full name.
pub fn users_for_mentions(r: &Reader, q: Option<&str>) -> Result<Vec<UserHit>> {
    let needle = q.unwrap_or("").trim().to_lowercase();
    let like = format!("%{needle}%");
    let mut query = r.prepare(
        "SELECT id, username, coalesce(nullif(trim(full_name), ''), username) FROM users
         WHERE is_active = 1 AND (?1 = '' OR twb_lower(username) LIKE ?2 OR twb_lower(coalesce(full_name, '')) LIKE ?2)
         ORDER BY username LIMIT 500",
    )?;
    let rows = query.query_map(params![needle, like], |x| {
        Ok(UserHit {
            id: x.get(0)?,
            username: x.get(1)?,
            display_name: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- /search page entries

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SearchEntry {
    pub id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub client_name: Option<String>,
    pub task_name: Option<String>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: i64,
    pub duration_hours: Dec4,
    pub duration_formatted: String,
    pub notes: Option<String>,
    pub tags: Option<String>,
}

/// The finished entries of one person whose notes or tags hold `query`, newest first.
pub fn my_entries(
    r: &Reader,
    user_id: i64,
    query: &str,
    page: u32,
    per_page: u32,
) -> Result<(Vec<SearchEntry>, i64)> {
    let q = query.trim();
    if q.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let like = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let condition = "e.user_id = ?1 AND e.end_time IS NOT NULL
        AND (twb_lower(e.notes) LIKE twb_lower(?2) ESCAPE '\\' OR twb_lower(e.tags) LIKE twb_lower(?2) ESCAPE '\\')";
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM time_entries e WHERE {condition}"),
        params![user_id, like],
        |x| x.get(0),
    )?;
    let page = page.max(1);
    let per_page = per_page.clamp(1, 100);
    let offset = ((page - 1) as i64) * per_page as i64;
    let mut stmt = r.prepare(&format!(
        "SELECT e.id, e.project_id, p.name, c.name, k.name, e.work_date, e.start_time, e.end_time,
                coalesce(e.duration_seconds, 0), e.notes, e.tags
         FROM time_entries e LEFT JOIN projects p ON p.id = e.project_id
             LEFT JOIN clients c ON c.id = coalesce(e.client_id, p.client_id)
             LEFT JOIN tasks k ON k.id = e.task_id
         WHERE {condition}
         ORDER BY e.start_time DESC, e.id DESC LIMIT ?3 OFFSET ?4"
    ))?;
    let rows = stmt.query_map(params![user_id, like, per_page as i64, offset], |x| {
        let seconds: i64 = x.get(8)?;
        Ok(SearchEntry {
            id: x.get(0)?,
            project_id: x.get(1)?,
            project_name: x.get(2)?,
            client_name: x.get(3)?,
            task_name: x.get(4)?,
            work_date: x.get(5)?,
            start_time: x.get(6)?,
            end_time: x.get(7)?,
            duration_seconds: seconds,
            duration_hours: Dec4::hours_from_seconds(seconds)
                .and_then(|h| h.round_to(2))
                .unwrap_or(Dec4::ZERO),
            duration_formatted: rules::duration_formatted(seconds),
            notes: x.get(9)?,
            tags: x.get(10)?,
        })
    })?;
    let items = rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok((items, total))
}
