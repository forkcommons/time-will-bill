//! Reading and writing `issues`, the only table this area writes. Other tables (`clients`,
//! `projects`, `tasks`, `task_assignees`, `users`, `time_entries`) are read with SQL only; a task
//! made from an issue is written through `twb_tasks::save_task`.

use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as SqlValue;
use twb_core::rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Error, Instant, Reader, Result, Tx, User};

use crate::rules;

const SELECT: &str = "SELECT i.id, i.client_id, c.name, i.project_id, p.name, i.task_id, k.name,
    i.title, i.description, i.status, i.priority, i.submitted_by_client, i.client_submitter_name,
    i.client_submitter_email, i.assigned_to, au.username, i.created_by, cu.username, i.created_at,
    i.updated_at, i.resolved_at, i.closed_at
  FROM issues i
  LEFT JOIN clients c ON c.id = i.client_id
  LEFT JOIN projects p ON p.id = i.project_id
  LEFT JOIN tasks k ON k.id = i.task_id
  LEFT JOIN users au ON au.id = i.assigned_to
  LEFT JOIN users cu ON cu.id = i.created_by";

/// One issue as the old `Issue.to_dict()` sends it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Issue {
    pub id: i64,
    pub client_id: i64,
    pub client_name: Option<String>,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub status_display: String,
    pub priority: String,
    pub priority_display: String,
    pub priority_class: String,
    pub submitted_by_client: bool,
    pub client_submitter_name: Option<String>,
    pub client_submitter_email: Option<String>,
    pub assigned_to: Option<i64>,
    pub assigned_user: Option<String>,
    pub created_by: Option<i64>,
    pub creator: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub resolved_at: Option<Instant>,
    pub closed_at: Option<Instant>,
    pub is_open: bool,
    pub is_resolved: bool,
    pub is_closed: bool,
}

fn read_issue(row: &Row) -> twb_core::rusqlite::Result<Issue> {
    let status: String = row.get(9)?;
    let priority: String = row.get(10)?;
    Ok(Issue {
        id: row.get(0)?,
        client_id: row.get(1)?,
        client_name: row.get(2)?,
        project_id: row.get(3)?,
        project_name: row.get(4)?,
        task_id: row.get(5)?,
        task_name: row.get(6)?,
        title: row.get(7)?,
        description: row.get(8)?,
        status_display: rules::status_display(&status),
        priority_display: rules::priority_display(&priority),
        priority_class: rules::priority_class(&priority),
        is_open: rules::is_open(&status),
        is_resolved: rules::is_resolved(&status),
        is_closed: rules::is_closed(&status),
        status,
        priority,
        submitted_by_client: row.get(11)?,
        client_submitter_name: row.get(12)?,
        client_submitter_email: row.get(13)?,
        assigned_to: row.get(14)?,
        assigned_user: row.get(15)?,
        created_by: row.get(16)?,
        creator: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
        resolved_at: row.get(20)?,
        closed_at: row.get(21)?,
    })
}

pub fn find(r: &Connection, id: i64) -> Result<Option<Issue>> {
    Ok(
        r.query_row(&format!("{SELECT} WHERE i.id = ?1"), [id], read_issue)
            .optional()?,
    )
}

pub fn get(r: &Connection, id: i64) -> Result<Issue> {
    find(r, id)?.ok_or_else(|| Error::not_found("Issue not found"))
}

// ---------------------------------------------------------------------------
// Scope and access
// ---------------------------------------------------------------------------

fn in_clause(column: &str, ids: &[i64]) -> String {
    if ids.is_empty() {
        "0=1".to_owned()
    } else {
        format!(
            "{column} IN ({})",
            ids.iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

fn id_column(r: &Connection, sql: &str, user_id: i64) -> Result<Vec<i64>> {
    let mut q = r.prepare(sql)?;
    let rows = q.query_map([user_id], |x| x.get::<_, i64>(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn time_projects(r: &Connection, user_id: i64) -> Result<Vec<i64>> {
    id_column(
        r,
        "SELECT DISTINCT project_id FROM time_entries WHERE user_id = ?1 AND project_id IS NOT NULL",
        user_id,
    )
}

fn task_projects(r: &Connection, user_id: i64) -> Result<Vec<i64>> {
    id_column(
        r,
        "SELECT DISTINCT t.project_id FROM tasks t JOIN task_assignees a ON a.task_id = t.id
         WHERE a.user_id = ?1 AND t.project_id IS NOT NULL",
        user_id,
    )
}

fn union(a: &[i64], b: &[i64]) -> Vec<i64> {
    let mut out = a.to_vec();
    for id in b {
        if !out.contains(id) {
            out.push(*id);
        }
    }
    out
}

fn clients_of_projects(r: &Connection, projects: &[i64]) -> Result<Vec<i64>> {
    if projects.is_empty() {
        return Ok(Vec::new());
    }
    let mut q = r.prepare(&format!(
        "SELECT DISTINCT client_id FROM projects WHERE {} AND client_id IS NOT NULL",
        in_clause("id", projects)
    ))?;
    let rows = q.query_map([], |x| x.get::<_, i64>(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// `get_accessible_project_and_client_ids_for_user`: projects the person logs time on or has a
/// task in, and the clients of those projects.
pub fn accessible_ids(r: &Connection, user_id: i64) -> Result<(Vec<i64>, Vec<i64>)> {
    let projects = union(&time_projects(r, user_id)?, &task_projects(r, user_id)?);
    let clients = clients_of_projects(r, &projects)?;
    Ok((projects, clients))
}

/// `_require_issue_access`: admin, the "all" permission for this action, the person assigned, or
/// a person who works on the client or project of the issue. Else "not found".
pub fn require_access(r: &Connection, user: &User, issue: &Issue, edit: bool) -> Result<()> {
    if user.is_admin {
        return Ok(());
    }
    let permission = if edit {
        "edit_all_issues"
    } else {
        "view_all_issues"
    };
    if user.can(permission) {
        return Ok(());
    }
    if issue.assigned_to == Some(user.id) {
        return Ok(());
    }
    let (projects, clients) = accessible_ids(r, user.id)?;
    let seen = issue.project_id.is_some_and(|p| projects.contains(&p))
        || clients.contains(&issue.client_id);
    if seen {
        return Ok(());
    }
    let message = if edit {
        "You do not have permission to edit this issue."
    } else {
        "You do not have permission to view this issue."
    };
    Err(Error::not_found(message))
}

/// The WHERE part of the issue list of the old screen.
fn list_scope(r: &Connection, user: &User) -> Result<Option<String>> {
    if user.is_admin || user.can("view_all_issues") {
        return Ok(None);
    }
    let (projects, clients) = accessible_ids(r, user.id)?;
    Ok(Some(format!(
        "(i.assigned_to = {} OR {} OR {})",
        user.id,
        in_clause("i.client_id", &clients),
        in_clause("i.project_id", &projects)
    )))
}

/// The WHERE part of the count cards of the old screen (it counted the projects with time entries
/// for the project part, and the clients of those and of the task projects).
fn stats_scope(r: &Connection, user: &User) -> Result<Option<String>> {
    if user.is_admin || user.can("view_all_issues") {
        return Ok(None);
    }
    let times = time_projects(r, user.id)?;
    let tasks = task_projects(r, user.id)?;
    let clients = clients_of_projects(r, &union(&times, &tasks))?;
    Ok(Some(format!(
        "(i.assigned_to = {} OR {} OR {})",
        user.id,
        in_clause("i.client_id", &clients),
        in_clause("i.project_id", &times)
    )))
}

/// May this person edit the client? `user_can_edit_client`.
pub fn can_edit_client(r: &Connection, user: &User, client_id: i64) -> Result<bool> {
    if user.is_admin {
        return Ok(true);
    }
    let created_by: Option<Option<i64>> = r
        .query_row(
            "SELECT created_by FROM clients WHERE id = ?1",
            [client_id],
            |x| x.get(0),
        )
        .optional()?;
    let Some(created_by) = created_by else {
        return Ok(false);
    };
    Ok(user.can("edit_all_clients")
        || user.can("edit_clients")
        || (user.can("edit_own_clients") && created_by == Some(user.id)))
}

/// May this person edit the project? `user_can_edit_project`.
pub fn can_edit_project(r: &Connection, user: &User, project_id: i64) -> Result<bool> {
    if user.is_admin {
        return Ok(true);
    }
    let created_by: Option<Option<i64>> = r
        .query_row(
            "SELECT created_by FROM projects WHERE id = ?1",
            [project_id],
            |x| x.get(0),
        )
        .optional()?;
    let Some(created_by) = created_by else {
        return Ok(false);
    };
    Ok(user.can("edit_all_projects")
        || user.can("edit_projects")
        || (user.can("edit_own_projects") && created_by == Some(user.id)))
}

// ---------------------------------------------------------------------------
// Lists
// ---------------------------------------------------------------------------

/// The filters of the old screen list.
#[derive(Debug, Default, Clone)]
pub struct ScreenFilter {
    pub status: Option<String>,
    pub priority: Option<String>,
    pub client_id: Option<i64>,
    pub project_id: Option<i64>,
    pub assigned_to: Option<i64>,
    /// `Issue.get_issues_by_task`: only the issues linked to one task.
    pub task_id: Option<i64>,
    /// `Issue.get_open_issues`: open and in progress issues.
    pub open: bool,
    pub search: Option<String>,
}

fn like_pattern(text: &str) -> String {
    format!(
        "%{}%",
        text.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

fn order_for(sort: Option<&str>) -> Result<String> {
    let Some(sort) = sort.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok("i.priority DESC, i.created_at DESC, i.id DESC".to_owned());
    };
    let (name, direction) = match sort.strip_prefix('-') {
        Some(name) => (name, "DESC"),
        None => (sort, "ASC"),
    };
    let column = match name {
        "priority" => "i.priority",
        "created_at" => "i.created_at",
        "updated_at" => "i.updated_at",
        "title" => "i.title",
        "status" => "i.status",
        "id" => "i.id",
        _ => {
            return Err(Error::field(
                "sort",
                "This list cannot be sorted like that.",
            ));
        }
    };
    Ok(format!("{column} {direction}, i.id DESC"))
}

pub fn screen_page(
    r: &Connection,
    user: &User,
    filter: &ScreenFilter,
    page: u32,
    per_page: u32,
    sort: Option<&str>,
) -> Result<(Vec<Issue>, i64)> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    if let Some(scope) = list_scope(r, user)? {
        clauses.push(scope);
    }
    if let Some(status) = filter
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push("i.status = ?".to_owned());
        values.push(SqlValue::Text(status.to_owned()));
    }
    if let Some(priority) = filter
        .priority
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push("i.priority = ?".to_owned());
        values.push(SqlValue::Text(priority.to_owned()));
    }
    if let Some(client_id) = filter.client_id {
        clauses.push("i.client_id = ?".to_owned());
        values.push(SqlValue::Integer(client_id));
    }
    if let Some(project_id) = filter.project_id {
        clauses.push("i.project_id = ?".to_owned());
        values.push(SqlValue::Integer(project_id));
    }
    if let Some(assigned_to) = filter.assigned_to {
        clauses.push("i.assigned_to = ?".to_owned());
        values.push(SqlValue::Integer(assigned_to));
    }
    if let Some(task_id) = filter.task_id {
        clauses.push("i.task_id = ?".to_owned());
        values.push(SqlValue::Integer(task_id));
    }
    if filter.open {
        clauses.push("i.status IN ('open', 'in_progress')".to_owned());
    }
    if let Some(search) = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push(
            "(twb_lower(i.title) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(coalesce(i.description, '')) LIKE twb_lower(?) ESCAPE '\\')"
                .to_owned(),
        );
        let pattern = like_pattern(search);
        values.push(SqlValue::Text(pattern.clone()));
        values.push(SqlValue::Text(pattern));
    }
    let where_sql = if clauses.is_empty() {
        "1=1".to_owned()
    } else {
        clauses.join(" AND ")
    };
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM issues i WHERE {where_sql}"),
        params_from_iter(values.iter()),
        |x| x.get(0),
    )?;
    let page = page.max(1);
    let per_page = per_page.clamp(1, 100);
    let order = order_for(sort)?;
    let mut query_values = values;
    query_values.push(SqlValue::Integer(i64::from(per_page)));
    query_values.push(SqlValue::Integer(i64::from((page - 1) * per_page)));
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE {where_sql} ORDER BY {order} LIMIT ? OFFSET ?"
    ))?;
    let rows = q.query_map(params_from_iter(query_values.iter()), read_issue)?;
    let items = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    Ok((items, total))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct IssueStats {
    pub total_issues: i64,
    pub open_issues: i64,
    pub resolved_issues: i64,
    pub closed_issues: i64,
}

pub fn screen_stats(r: &Connection, user: &User) -> Result<IssueStats> {
    let base = stats_scope(r, user)?.unwrap_or_else(|| "1=1".to_owned());
    let count = |extra: &str| -> Result<i64> {
        Ok(r.query_row(
            &format!("SELECT count(*) FROM issues i WHERE {base}{extra}"),
            [],
            |x| x.get(0),
        )?)
    };
    Ok(IssueStats {
        total_issues: count("")?,
        open_issues: count(" AND i.status IN ('open', 'in_progress')")?,
        resolved_issues: count(" AND i.status = 'resolved'")?,
        closed_issues: count(" AND i.status = 'closed'")?,
    })
}

/// The list of the old API v1 door: scope by the clients and projects the person may see, newest
/// change first. `page` starts at 1; `per_page` is the old default 50.
pub fn api_list(
    r: &Connection,
    user: &User,
    project_id: Option<i64>,
    client_id: Option<i64>,
    status: Option<&str>,
    page: u32,
    per_page: u32,
) -> Result<(Vec<Issue>, i64)> {
    let scope = user.scope(r)?;
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    if let Some(project_id) = project_id {
        clauses.push("i.project_id = ?".to_owned());
        values.push(SqlValue::Integer(project_id));
    } else if let Some(projects) = &scope.projects {
        clauses.push(in_clause("i.project_id", projects));
    }
    if let Some(client_id) = client_id {
        clauses.push("i.client_id = ?".to_owned());
        values.push(SqlValue::Integer(client_id));
    } else if let Some(clients) = &scope.clients {
        clauses.push(in_clause("i.client_id", clients));
    }
    if let Some(status) = status.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push("i.status = ?".to_owned());
        values.push(SqlValue::Text(status.to_owned()));
    }
    let where_sql = if clauses.is_empty() {
        "1=1".to_owned()
    } else {
        clauses.join(" AND ")
    };
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM issues i WHERE {where_sql}"),
        params_from_iter(values.iter()),
        |x| x.get(0),
    )?;
    let page = page.max(1);
    let per_page = per_page.clamp(1, 100);
    let mut query_values = values;
    query_values.push(SqlValue::Integer(i64::from(per_page)));
    query_values.push(SqlValue::Integer(i64::from((page - 1) * per_page)));
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE {where_sql} ORDER BY i.updated_at DESC, i.id DESC LIMIT ? OFFSET ?"
    ))?;
    let rows = q.query_map(params_from_iter(query_values.iter()), read_issue)?;
    let items = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    Ok((items, total))
}

// ---------------------------------------------------------------------------
// Options and the view page
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientOption {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectOption {
    pub id: i64,
    pub name: String,
    pub client_id: i64,
    pub client_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserOption {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct IssueOptions {
    pub clients: Vec<ClientOption>,
    pub projects: Vec<ProjectOption>,
    pub users: Vec<UserOption>,
    pub locked_client: Option<ClientOption>,
}

pub fn active_clients(r: &Connection) -> Result<Vec<ClientOption>> {
    let mut q = r.prepare(
        "SELECT id, name FROM clients WHERE status = 'active' ORDER BY name ASC, id ASC LIMIT 500",
    )?;
    let rows = q.query_map([], |x| {
        Ok(ClientOption {
            id: x.get(0)?,
            name: x.get(1)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn active_projects(r: &Connection) -> Result<Vec<ProjectOption>> {
    let mut q = r.prepare(
        "SELECT p.id, p.name, p.client_id, c.name FROM projects p LEFT JOIN clients c ON c.id = p.client_id
         WHERE p.status = 'active' ORDER BY p.name ASC, p.id ASC LIMIT 500",
    )?;
    let rows = q.query_map([], |x| {
        Ok(ProjectOption {
            id: x.get(0)?,
            name: x.get(1)?,
            client_id: x.get(2)?,
            client_name: x.get(3)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn projects_of_client(r: &Connection, client_id: i64) -> Result<Vec<ProjectOption>> {
    let mut q = r.prepare(
        "SELECT p.id, p.name, p.client_id, c.name FROM projects p LEFT JOIN clients c ON c.id = p.client_id
         WHERE p.client_id = ?1 AND p.status = 'active' ORDER BY p.name ASC, p.id ASC LIMIT 500",
    )?;
    let rows = q.query_map([client_id], |x| {
        Ok(ProjectOption {
            id: x.get(0)?,
            name: x.get(1)?,
            client_id: x.get(2)?,
            client_name: x.get(3)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn active_users(r: &Connection) -> Result<Vec<UserOption>> {
    let mut q = r.prepare(
        "SELECT id, username, full_name FROM users WHERE is_active = 1 ORDER BY username ASC LIMIT 200",
    )?;
    let rows = q.query_map([], |x| {
        let username: String = x.get(1)?;
        let full_name: Option<String> = x.get(2)?;
        let display_name = full_name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| username.clone());
        Ok(UserOption {
            id: x.get(0)?,
            username,
            display_name,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn locked_client_id(r: &Reader) -> Result<Option<i64>> {
    let id: i64 = r.setting("locked_client_id")?;
    Ok((id != 0).then_some(id))
}

pub fn options(r: &Reader) -> Result<IssueOptions> {
    let locked_client = match locked_client_id(r)? {
        Some(id) => r
            .query_row(
                "SELECT id, name FROM clients WHERE id = ?1 AND status = 'active'",
                [id],
                |x| {
                    Ok(ClientOption {
                        id: x.get(0)?,
                        name: x.get(1)?,
                    })
                },
            )
            .optional()?,
        None => None,
    };
    Ok(IssueOptions {
        clients: active_clients(r)?,
        projects: active_projects(r)?,
        users: active_users(r)?,
        locked_client,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RelatedTask {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub status_display: String,
}

pub fn related_tasks(r: &Reader, project_id: i64) -> Result<Vec<RelatedTask>> {
    let columns = twb_tasks::store::status_columns(r)?;
    let mut q = r.prepare(
        "SELECT id, name, status FROM tasks WHERE project_id = ?1
         ORDER BY created_at DESC, id DESC LIMIT 20",
    )?;
    let rows = q.query_map([project_id], |x| {
        let status: String = x.get(2)?;
        Ok(RelatedTask {
            id: x.get(0)?,
            name: x.get(1)?,
            status_display: twb_tasks::rules::status_display(&columns, project_id, &status),
            status,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------------------
// Creating and changing
// ---------------------------------------------------------------------------

pub struct NewIssue {
    pub client_id: i64,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub submitted_by_client: bool,
    pub client_submitter_name: Option<String>,
    pub client_submitter_email: Option<String>,
    pub assigned_to: Option<i64>,
    pub created_by: Option<i64>,
}

fn clean_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn emit_event(tx: &Tx, name: &str, issue: &Issue, actor_id: Option<i64>) -> Result<()> {
    tx.event_for(
        name,
        json!({
            "id": issue.id,
            "client_id": issue.client_id,
            "project_id": issue.project_id,
            "user_id": actor_id,
        }),
        &Audience::new().client(issue.client_id),
    )
}

pub fn create(tx: &Tx, new: NewIssue) -> Result<Issue> {
    let title = new.title.trim().to_owned();
    let description = new.description.as_deref().and_then(clean_text);
    let status = new.status.trim();
    let status = if status.is_empty() { "open" } else { status };
    let priority = new.priority.trim();
    let priority = if priority.is_empty() {
        "medium"
    } else {
        priority
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO issues (client_id, project_id, task_id, title, description, status, priority,
             submitted_by_client, client_submitter_name, client_submitter_email, assigned_to,
             created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        params![
            new.client_id,
            new.project_id,
            new.task_id,
            title,
            description,
            status,
            priority,
            new.submitted_by_client,
            new.client_submitter_name,
            new.client_submitter_email,
            new.assigned_to,
            new.created_by,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let issue = get(tx, id)?;
    tx.log(Change::created("issue", id, &issue.title).after(&issue))?;
    emit_event(tx, "issue.created", &issue, new.created_by)?;
    Ok(issue)
}

/// The changes of the old API v1 update. Absent keys stay; `Some(None)` removes a value.
#[derive(Debug, Default)]
pub struct ApiChange {
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub project_id: Option<Option<i64>>,
    pub client_id: Option<i64>,
    pub assigned_to: Option<Option<i64>>,
}

pub fn api_update(tx: &Tx, id: i64, change: ApiChange) -> Result<Issue> {
    let old = get(tx, id)?;
    let title = change
        .title
        .map(|t| t.trim().to_owned())
        .unwrap_or_else(|| old.title.clone());
    let description = match change.description {
        Some(d) => d.as_deref().and_then(clean_text),
        None => old.description.clone(),
    };
    let status = change
        .status
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| old.status.clone());
    let priority = change
        .priority
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| old.priority.clone());
    let project_id = match change.project_id {
        Some(value) => value,
        None => old.project_id,
    };
    let client_id = change.client_id.unwrap_or(old.client_id);
    let assigned_to = match change.assigned_to {
        Some(value) => value,
        None => old.assigned_to,
    };
    tx.execute(
        "UPDATE issues SET title = ?1, description = ?2, status = ?3, priority = ?4, project_id = ?5,
             client_id = ?6, assigned_to = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            title,
            description,
            status,
            priority,
            project_id,
            client_id,
            assigned_to,
            tx.now(),
            id
        ],
    )?;
    let issue = get(tx, id)?;
    tx.log(
        Change::updated("issue", id, &issue.title)
            .before(&old)
            .after(&issue),
    )?;
    emit_event(tx, "issue.updated", &issue, tx.actor().user_id)?;
    Ok(issue)
}

/// The form of the old edit page.
pub struct ScreenEdit {
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub project_id: Option<i64>,
    pub assigned_to: Option<i64>,
}

pub fn screen_update(tx: &Tx, user: &User, id: i64, edit: ScreenEdit) -> Result<Issue> {
    let old = get(tx, id)?;
    require_access(tx, user, &old, true)?;
    let title = edit.title.trim().to_owned();
    if title.is_empty() {
        return Err(Error::field("title", "Title is required."));
    }
    if let Some(project_id) = edit.project_id
        && project_id != old.project_id.unwrap_or_default()
    {
        let project = project_of(tx, project_id)?;
        if project.is_none_or(|client_id| client_id != old.client_id) {
            return Err(Error::field(
                "project_id",
                "Project must belong to the same client.",
            ));
        }
    }
    let description = edit.description.as_deref().and_then(clean_text);
    let status = edit.status.trim();
    let status = if status.is_empty() { "open" } else { status };
    let priority = edit.priority.trim();
    let priority = if priority.is_empty() {
        "medium"
    } else {
        priority
    };
    let now = tx.now();
    let resolved_at = if status == "resolved" && old.resolved_at.is_none() {
        Some(now)
    } else {
        old.resolved_at
    };
    let closed_at = if status == "closed" && old.closed_at.is_none() {
        Some(now)
    } else {
        old.closed_at
    };
    tx.execute(
        "UPDATE issues SET title = ?1, description = ?2, status = ?3, priority = ?4, project_id = ?5,
             assigned_to = ?6, resolved_at = ?7, closed_at = ?8, updated_at = ?9 WHERE id = ?10",
        params![
            title,
            description,
            status,
            priority,
            edit.project_id,
            edit.assigned_to,
            resolved_at,
            closed_at,
            now,
            id
        ],
    )?;
    let issue = get(tx, id)?;
    tx.log(
        Change::updated("issue", id, &issue.title)
            .before(&old)
            .after(&issue),
    )?;
    emit_event(tx, "issue.updated", &issue, Some(user.id))?;
    Ok(issue)
}

fn project_of(r: &Connection, project_id: i64) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT client_id FROM projects WHERE id = ?1",
        [project_id],
        |x| x.get(0),
    )
    .optional()?)
}

pub fn set_status(tx: &Tx, user: &User, id: i64, raw: &str) -> Result<Issue> {
    if raw.trim().is_empty() {
        return Err(Error::field("status", "Status is required."));
    }
    let old = get(tx, id)?;
    require_access(tx, user, &old, true)?;
    let status = raw.trim();
    if let Some(message) = rules::transition_error(&old.status, status) {
        return Err(Error::conflict(message));
    }
    let now = tx.now();
    let resolved_at = if status == "resolved" {
        Some(now)
    } else {
        old.resolved_at
    };
    let closed_at = if status == "closed" {
        Some(now)
    } else {
        old.closed_at
    };
    tx.execute(
        "UPDATE issues SET status = ?1, resolved_at = ?2, closed_at = ?3, updated_at = ?4 WHERE id = ?5",
        params![status, resolved_at, closed_at, now, id],
    )?;
    let issue = get(tx, id)?;
    tx.log(
        Change::updated("issue", id, &issue.title)
            .describe(format!("Status: {}", rules::status_display(status)))
            .before(&old)
            .after(&issue),
    )?;
    emit_event(tx, "issue.updated", &issue, Some(user.id))?;
    Ok(issue)
}

pub fn set_priority(tx: &Tx, user: &User, id: i64, raw: &str) -> Result<Issue> {
    let priority = raw.trim();
    if priority.is_empty() {
        return Err(Error::field("priority", "Priority is required."));
    }
    let old = get(tx, id)?;
    require_access(tx, user, &old, true)?;
    rules::check_priority(priority)?;
    tx.execute(
        "UPDATE issues SET priority = ?1, updated_at = ?2 WHERE id = ?3",
        params![priority, tx.now(), id],
    )?;
    let issue = get(tx, id)?;
    tx.log(
        Change::updated("issue", id, &issue.title)
            .describe(format!("Priority: {}", rules::priority_display(priority)))
            .before(&old)
            .after(&issue),
    )?;
    emit_event(tx, "issue.updated", &issue, Some(user.id))?;
    Ok(issue)
}

pub fn assign(tx: &Tx, user: &User, id: i64, assigned_to: Option<i64>) -> Result<Issue> {
    let old = get(tx, id)?;
    require_access(tx, user, &old, true)?;
    if let Some(user_id) = assigned_to {
        let found: Option<i64> = tx
            .query_row("SELECT id FROM users WHERE id = ?1", [user_id], |x| {
                x.get(0)
            })
            .optional()?;
        if found.is_none() {
            return Err(Error::field("user_id", "User not found"));
        }
    }
    tx.execute(
        "UPDATE issues SET assigned_to = ?1, updated_at = ?2 WHERE id = ?3",
        params![assigned_to, tx.now(), id],
    )?;
    let issue = get(tx, id)?;
    tx.log(
        Change::updated("issue", id, &issue.title)
            .describe("Assigned")
            .before(&old)
            .after(&issue),
    )?;
    emit_event(tx, "issue.updated", &issue, Some(user.id))?;
    Ok(issue)
}

pub fn link_task(tx: &Tx, user: &User, id: i64, task_id: Option<i64>) -> Result<Issue> {
    let old = get(tx, id)?;
    require_access(tx, user, &old, true)?;
    let task_id = task_id.ok_or_else(|| Error::field("task_id", "Please select a task."))?;
    let task_client: Option<i64> = tx
        .query_row(
            "SELECT p.client_id FROM tasks t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
            [task_id],
            |x| x.get(0),
        )
        .optional()?;
    let Some(task_client) = task_client else {
        return Err(Error::field("task_id", "Task not found"));
    };
    if task_client != old.client_id {
        return Err(Error::field(
            "task_id",
            "Task must belong to a project from the same client",
        ));
    }
    tx.execute(
        "UPDATE issues SET task_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![task_id, tx.now(), id],
    )?;
    let issue = get(tx, id)?;
    tx.log(
        Change::updated("issue", id, &issue.title)
            .describe("Linked to a task")
            .before(&old)
            .after(&issue),
    )?;
    emit_event(tx, "issue.updated", &issue, Some(user.id))?;
    Ok(issue)
}

pub fn create_task(
    tx: &Tx,
    user: &User,
    id: i64,
    project_id: Option<i64>,
    assigned_to: Option<i64>,
) -> Result<(Issue, i64)> {
    let old = get(tx, id)?;
    require_access(tx, user, &old, true)?;
    let project_id =
        project_id.ok_or_else(|| Error::field("project_id", "Please select a project."))?;
    let client_id = project_of(tx, project_id)?
        .ok_or_else(|| Error::field("project_id", "Project not found"))?;
    if client_id != old.client_id {
        return Err(Error::field(
            "project_id",
            "Project must belong to the same client",
        ));
    }
    if let Some(user_id) = assigned_to {
        let found: Option<i64> = tx
            .query_row("SELECT id FROM users WHERE id = ?1", [user_id], |x| {
                x.get(0)
            })
            .optional()?;
        if found.is_none() {
            return Err(Error::field("assigned_to", "User not found"));
        }
    }
    let priority = twb_tasks::rules::Priority::parse(&old.priority)
        .unwrap_or(twb_tasks::rules::Priority::Medium);
    let task = twb_tasks::save_task(
        tx,
        None,
        twb_tasks::store::TaskSave {
            id: None,
            name: Some(format!("Issue: {}", old.title)),
            project_id: Some(project_id),
            description: Some(format!(
                "Created from issue #{}\n\n{}",
                old.id,
                old.description.clone().unwrap_or_default()
            )),
            status: Some("todo".to_owned()),
            priority: Some(priority),
            assignee_ids: Some(assigned_to.into_iter().collect()),
            created_by: Some(user.id),
            ..twb_tasks::store::TaskSave::default()
        },
    )?;
    tx.execute(
        "UPDATE issues SET task_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![task.id, tx.now(), id],
    )?;
    let issue = get(tx, id)?;
    tx.log(
        Change::updated("issue", id, &issue.title)
            .describe(format!("Task #{} created from the issue", task.id))
            .before(&old)
            .after(&issue),
    )?;
    emit_event(tx, "issue.updated", &issue, Some(user.id))?;
    Ok((issue, task.id))
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    tx.execute("DELETE FROM issues WHERE id = ?1", [id])?;
    tx.log(Change::deleted("issue", id, &old.title).before(&old))?;
    emit_event(tx, "issue.deleted", &old, Some(user.id))
}
