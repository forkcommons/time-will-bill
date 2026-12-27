//! Reading and writing the task tables: tasks, task_assignees, task_checklist_items,
//! task_dependencies, milestones. Other tables (projects, users, time_entries, kanban_columns,
//! custom_field_definitions, core_events) are read with SQL only.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::rusqlite::types::Value as SqlValue;
use twb_core::rusqlite::{self, OptionalExtension, Row, params, params_from_iter};
use twb_core::{
    App, Audience, Change, Date, Dec4, Error, Instant, ListQuery, Mail, Page, Reader, Result, Tx,
    User,
};

use crate::rules::{
    self, DefaultBillable, DependencyType, MilestoneStatus, Priority, StatusColumn, StatusFilter,
};

// ---------------------------------------------------------------------------
// Types sent to the screens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Assignee {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Task {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub project_code: String,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub status_display: String,
    pub priority: String,
    pub priority_display: String,
    pub priority_class: String,
    pub estimated_hours: Option<Dec4>,
    pub hourly_rate: Option<Dec4>,
    pub due_date: Option<Date>,
    pub created_by: i64,
    pub creator: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub started_at: Option<Instant>,
    pub completed_at: Option<Instant>,
    pub color: Option<String>,
    pub tags: Option<String>,
    pub tag_list: Vec<String>,
    pub custom_fields: Value,
    pub milestone_id: Option<i64>,
    pub milestone_name: Option<String>,
    pub default_billable: DefaultBillable,
    pub assignee_ids: Vec<i64>,
    pub assignees: Vec<Assignee>,
    pub assigned_to: Option<i64>,
    pub assigned_user: Option<String>,
    pub total_hours: Dec4,
    pub total_billable_hours: Dec4,
    pub progress_percentage: Dec4,
    pub is_active: bool,
    pub is_overdue: bool,
    pub is_blocked: bool,
    pub blocker_ids: Vec<i64>,
    pub dependent_ids: Vec<i64>,
    pub checklist_total: i64,
    pub checklist_done: i64,
    pub checklist_progress: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChecklistItem {
    pub id: i64,
    pub task_id: i64,
    pub text: String,
    pub is_done: bool,
    pub position: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChecklistState {
    pub items: Vec<ChecklistItem>,
    pub total: i64,
    pub done: i64,
    pub progress: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Dependency {
    pub id: i64,
    pub task_id: i64,
    pub depends_on_id: i64,
    pub dependency_type: DependencyType,
    pub depends_on_name: String,
    pub depends_on_status: String,
    pub depends_on_status_display: String,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DependentTask {
    pub id: i64,
    pub task_id: i64,
    pub name: String,
    pub status: String,
    pub status_display: String,
    pub dependency_type: DependencyType,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SiblingTask {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskTimeEntry {
    pub id: i64,
    pub user_id: i64,
    pub user_name: String,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: i64,
    pub notes: Option<String>,
    pub billable: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskHistory {
    pub id: i64,
    pub action: String,
    pub user_name: Option<String>,
    pub description: Option<String>,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskPermissions {
    pub edit: bool,
    pub delete: bool,
    pub manage: bool,
    pub assign: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskDetail {
    pub task: Task,
    pub checklist: ChecklistState,
    pub blocked_by: Vec<Dependency>,
    pub blocks: Vec<DependentTask>,
    pub siblings: Vec<SiblingTask>,
    pub time_entries: Vec<TaskTimeEntry>,
    pub history: Vec<TaskHistory>,
    pub permissions: TaskPermissions,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Milestone {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub due_date: Option<Date>,
    pub status: MilestoneStatus,
    pub status_display: String,
    pub created_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub task_count: i64,
    pub completed_task_count: i64,
    pub progress_percentage: i64,
    pub is_overdue: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectBrief {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub client_name: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MilestoneList {
    pub project: ProjectBrief,
    pub milestones: Vec<Milestone>,
    pub can_edit: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MilestoneDetail {
    pub milestone: Milestone,
    pub project: ProjectBrief,
    pub can_edit: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UpcomingDeadline {
    pub task_id: i64,
    pub task_name: String,
    pub project_id: i64,
    pub project_name: Option<String>,
    pub due_date: String,
    pub priority: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectOption {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub client_id: i64,
    pub client_name: Option<String>,
    pub status: String,
    pub color: Option<String>,
    pub billable: bool,
    pub created_by: Option<i64>,
    pub can_edit_rates: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserOption {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct KanbanColumnOption {
    pub project_id: Option<i64>,
    pub key: String,
    pub label: String,
    pub position: i64,
    pub is_complete_state: bool,
    pub wip_limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MilestoneOption {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CustomFieldOption {
    pub field_key: String,
    pub label: String,
    pub description: Option<String>,
    pub is_mandatory: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskOptions {
    pub projects: Vec<ProjectOption>,
    pub users: Vec<UserOption>,
    pub kanban_columns: Vec<KanbanColumnOption>,
    pub milestones: Vec<MilestoneOption>,
    pub tags: Vec<String>,
    pub custom_fields: Vec<CustomFieldOption>,
}

// ---------------------------------------------------------------------------
// Inputs for this area and for other areas
// ---------------------------------------------------------------------------

pub struct NewTask {
    pub name: String,
    pub project_id: i64,
    pub description: Option<String>,
    pub priority: Priority,
    pub status: Option<String>,
    pub estimated_hours: Option<Dec4>,
    pub hourly_rate: Option<Dec4>,
    pub due_date: Option<Date>,
    pub assignee_ids: Vec<i64>,
    pub tags: Option<String>,
    pub color: Option<String>,
    pub milestone_id: Option<i64>,
    pub default_billable: DefaultBillable,
    pub custom_fields: Option<Map<String, Value>>,
    pub created_by: Option<i64>,
}

#[derive(Default)]
pub struct TaskEdit {
    pub name: Option<String>,
    pub project_id: Option<i64>,
    pub description: Option<Option<String>>,
    pub status: Option<String>,
    pub priority: Option<Priority>,
    pub estimated_hours: Option<Option<Dec4>>,
    pub hourly_rate: Option<Option<Dec4>>,
    pub due_date: Option<Option<Date>>,
    pub assignee_ids: Option<Vec<i64>>,
    pub tags: Option<Option<String>>,
    pub milestone_id: Option<Option<i64>>,
    pub color: Option<Option<String>>,
    pub default_billable: Option<DefaultBillable>,
    pub custom_fields: Option<Map<String, Value>>,
}

/// What another area (Kanban, Gantt, repeating tasks) gives to [`save_task`].
/// With `id` None a new task is made (name and project_id are needed). With `id` Some only the fields
/// that are `Some` change. `user` None means the program itself (a job), which skips the permission checks.
#[derive(Debug, Default, Clone)]
pub struct TaskSave {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub project_id: Option<i64>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub priority: Option<Priority>,
    pub estimated_hours: Option<Dec4>,
    pub due_date: Option<Date>,
    pub assignee_ids: Option<Vec<i64>>,
    pub tags: Option<String>,
    pub milestone_id: Option<i64>,
    pub color: Option<String>,
    pub default_billable: Option<DefaultBillable>,
    pub created_by: Option<i64>,
}

/// Saves a task for another area. Creates when `input.id` is None, changes it otherwise.
pub fn save_task(tx: &Tx, user: Option<&User>, input: TaskSave) -> Result<Task> {
    match input.id {
        None => {
            let name = input
                .name
                .ok_or_else(|| Error::field("name", "Task name is required"))?;
            let project_id = input
                .project_id
                .ok_or_else(|| Error::field("project_id", "project_id is required"))?;
            create(
                tx,
                user,
                NewTask {
                    name,
                    project_id,
                    description: input.description,
                    priority: input.priority.unwrap_or(Priority::Medium),
                    status: input.status,
                    estimated_hours: input.estimated_hours,
                    hourly_rate: None,
                    due_date: input.due_date,
                    assignee_ids: input.assignee_ids.unwrap_or_default(),
                    tags: input.tags,
                    color: input.color,
                    milestone_id: input.milestone_id,
                    default_billable: input.default_billable.unwrap_or(DefaultBillable::Project),
                    custom_fields: None,
                    created_by: input.created_by,
                },
            )
        }
        Some(id) => update(
            tx,
            user,
            id,
            TaskEdit {
                name: input.name,
                project_id: input.project_id,
                description: input.description.map(Some),
                status: input.status,
                priority: input.priority,
                estimated_hours: input.estimated_hours.map(Some),
                hourly_rate: None,
                due_date: input.due_date.map(Some),
                assignee_ids: input.assignee_ids,
                tags: input.tags.map(Some),
                milestone_id: input.milestone_id.map(Some),
                color: input.color.map(Some),
                default_billable: input.default_billable,
                custom_fields: None,
            },
        )
        .map(|(task, _)| task),
    }
}

// ---------------------------------------------------------------------------
// Filters for lists
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct TaskFilters {
    pub status: StatusFilter,
    pub priority: Option<String>,
    pub project_ids: Vec<i64>,
    pub assigned_to_ids: Vec<i64>,
    pub tags: Vec<String>,
    pub milestone_id: Option<i64>,
    pub overdue: bool,
    pub mine: bool,
    pub task_type: Option<String>,
    pub search: Option<String>,
}

struct Where {
    clauses: Vec<String>,
    values: Vec<SqlValue>,
}

impl Where {
    fn new() -> Where {
        Where {
            clauses: Vec::new(),
            values: Vec::new(),
        }
    }

    fn push(&mut self, clause: &str) {
        self.clauses.push(clause.to_owned());
    }

    fn bind(&mut self, clause: &str, value: impl Into<SqlValue>) {
        self.clauses.push(clause.to_owned());
        self.values.push(value.into());
    }

    fn sql(&self) -> String {
        if self.clauses.is_empty() {
            "1=1".to_owned()
        } else {
            self.clauses
                .iter()
                .map(|c| format!("({c})"))
                .collect::<Vec<_>>()
                .join(" AND ")
        }
    }
}

fn join_ids(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

fn like(text: &str) -> String {
    format!(
        "%{}%",
        text.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

fn add_visibility(w: &mut Where, r: &Reader, user: &User) -> Result<()> {
    if user.is_admin {
        return Ok(());
    }
    if user.can("view_all_tasks") {
        let scope = user.scope(r)?;
        match scope.projects {
            None => {}
            Some(ids) if ids.is_empty() => w.push("0=1"),
            Some(ids) => w.push(&format!("t.project_id IN ({})", join_ids(&ids))),
        }
    } else {
        let uid = user.id;
        w.push(&format!(
            "(t.created_by = {uid} OR EXISTS (SELECT 1 FROM task_assignees ta WHERE ta.task_id = t.id AND ta.user_id = {uid}))"
        ));
    }
    Ok(())
}

fn build_where(r: &Reader, user: &User, filters: &TaskFilters, query: &ListQuery) -> Result<Where> {
    let mut w = Where::new();
    add_visibility(&mut w, r, user)?;
    let today = r.today_for(user)?;

    if filters.exclude_statuses() {
        w.push("t.status NOT IN ('done', 'cancelled')");
    } else if !filters.status.statuses.is_empty() {
        let marks = vec!["?"; filters.status.statuses.len()].join(", ");
        w.clauses.push(format!("t.status IN ({marks})"));
        for status in &filters.status.statuses {
            w.values.push(SqlValue::Text(status.clone()));
        }
    } else if let Some(status) = &filters.status.status {
        w.bind("t.status = ?", status.clone());
    }
    if let Some(priority) = filters.priority.as_deref().filter(|p| !p.is_empty()) {
        w.bind("t.priority = ?", priority.to_owned());
    }
    if !filters.project_ids.is_empty() {
        w.push(&format!(
            "t.project_id IN ({})",
            join_ids(&filters.project_ids)
        ));
    }
    if !filters.assigned_to_ids.is_empty() {
        w.push(&format!(
            "EXISTS (SELECT 1 FROM task_assignees ta WHERE ta.task_id = t.id AND ta.user_id IN ({}))",
            join_ids(&filters.assigned_to_ids)
        ));
    }
    if let Some(milestone_id) = filters.milestone_id {
        w.bind("t.milestone_id = ?", milestone_id);
    }
    if !filters.tags.is_empty() {
        let mut parts = Vec::new();
        for tag in &filters.tags {
            parts.push("twb_lower(t.tags) LIKE twb_lower(?) ESCAPE '\\'".to_owned());
            w.values.push(SqlValue::Text(like(tag)));
        }
        w.push(&parts.join(" OR "));
    }
    if filters.overdue {
        w.bind(
            "t.due_date IS NOT NULL AND t.due_date < ?",
            today.to_string(),
        );
        w.push("t.status IN ('todo', 'in_progress', 'review')");
    }
    if filters.mine {
        let uid = user.id;
        match filters.task_type.as_deref() {
            Some("assigned") => w.push(&format!(
                "EXISTS (SELECT 1 FROM task_assignees ta WHERE ta.task_id = t.id AND ta.user_id = {uid})"
            )),
            Some("created") => w.push(&format!("t.created_by = {uid}")),
            _ => w.push(&format!(
                "(t.created_by = {uid} OR EXISTS (SELECT 1 FROM task_assignees ta WHERE ta.task_id = t.id AND ta.user_id = {uid}))"
            )),
        }
    }
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            filters
                .search
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    if let Some(search) = search {
        let pattern = like(search);
        w.clauses.push(
            "twb_lower(t.name) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(t.description) LIKE twb_lower(?) ESCAPE '\\'"
                .to_owned(),
        );
        w.values.push(SqlValue::Text(pattern.clone()));
        w.values.push(SqlValue::Text(pattern));
    }
    Ok(w)
}

impl TaskFilters {
    fn exclude_statuses(&self) -> bool {
        !self.status.exclude_statuses.is_empty()
    }
}

const PRIORITY_WEIGHT: &str = "CASE t.priority WHEN 'urgent' THEN 4 WHEN 'high' THEN 3 WHEN 'medium' THEN 2 WHEN 'low' THEN 1 ELSE 0 END";
const TRACKED_SECONDS: &str = "(SELECT COALESCE(SUM(te.duration_seconds), 0) FROM time_entries te WHERE te.task_id = t.id AND te.end_time IS NOT NULL)";

fn order_sql(sort: Option<&str>) -> Result<String> {
    let Some(wanted) = sort.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(format!(
            " ORDER BY {PRIORITY_WEIGHT} DESC, (t.due_date IS NULL) ASC, t.due_date ASC, t.created_at ASC, t.id ASC"
        ));
    };
    let (name, dir) = match wanted.strip_prefix('-') {
        Some(n) => (n, "DESC"),
        None => (wanted, "ASC"),
    };
    let column = match name {
        "name" => "t.name",
        "project" => "p.name",
        "status" => "t.status",
        "priority" => PRIORITY_WEIGHT,
        "due_date" => "(t.due_date IS NULL), t.due_date",
        "estimated_hours" => "(t.estimated_hours IS NULL), t.estimated_hours",
        "total_hours" => TRACKED_SECONDS,
        "created_at" => "t.created_at",
        "updated_at" => "t.updated_at",
        "id" => "t.id",
        _ => {
            return Err(Error::field(
                "sort",
                "This list cannot be sorted like that.",
            ));
        }
    };
    Ok(format!(" ORDER BY {column} {dir}, t.id ASC"))
}

// ---------------------------------------------------------------------------
// Reading tasks
// ---------------------------------------------------------------------------

const SELECT_COLUMNS: &str = "t.id, t.project_id, p.name, p.code, t.name, t.description, t.status, t.priority,
    t.estimated_hours, t.hourly_rate, t.due_date, t.created_by, u.username, u.full_name,
    t.created_at, t.updated_at, t.started_at, t.completed_at, t.color, t.tags, t.custom_fields,
    t.milestone_id, ms.name, t.default_billable,
    COALESCE((SELECT SUM(te.duration_seconds) FROM time_entries te WHERE te.task_id = t.id AND te.end_time IS NOT NULL), 0),
    COALESCE((SELECT SUM(te.duration_seconds) FROM time_entries te WHERE te.task_id = t.id AND te.end_time IS NOT NULL AND te.billable = 1), 0),
    (SELECT COUNT(*) FROM task_checklist_items ci WHERE ci.task_id = t.id),
    (SELECT COUNT(*) FROM task_checklist_items ci WHERE ci.task_id = t.id AND ci.is_done = 1),
    CASE WHEN EXISTS (SELECT 1 FROM task_dependencies d JOIN tasks b ON b.id = d.depends_on_id WHERE d.task_id = t.id AND b.status <> 'cancelled' AND NOT (b.status = 'done' OR COALESCE((SELECT c.is_complete_state FROM kanban_columns c WHERE c.is_active = 1 AND c.key = b.status AND (c.project_id = b.project_id OR c.project_id IS NULL) ORDER BY (c.project_id IS NULL) ASC, c.position ASC, c.id ASC LIMIT 1), 0) = 1)) THEN 1 ELSE 0 END,
    COALESCE((SELECT group_concat(x.id, ',') FROM (SELECT d.depends_on_id AS id FROM task_dependencies d WHERE d.task_id = t.id ORDER BY d.id) x), ''),
    COALESCE((SELECT group_concat(x.id, ',') FROM (SELECT d.task_id AS id FROM task_dependencies d WHERE d.depends_on_id = t.id ORDER BY d.id) x), '')";

const FROM: &str = " FROM tasks t JOIN projects p ON p.id = t.project_id
    LEFT JOIN users u ON u.id = t.created_by LEFT JOIN milestones ms ON ms.id = t.milestone_id";

struct TaskRow {
    id: i64,
    project_id: i64,
    project_name: String,
    project_code: Option<String>,
    name: String,
    description: Option<String>,
    status: String,
    priority: String,
    estimated_hours: Option<Dec4>,
    hourly_rate: Option<Dec4>,
    due_date: Option<Date>,
    created_by: i64,
    creator_username: Option<String>,
    creator_full_name: Option<String>,
    created_at: Instant,
    updated_at: Instant,
    started_at: Option<Instant>,
    completed_at: Option<Instant>,
    color: Option<String>,
    tags: Option<String>,
    custom_fields: Option<String>,
    milestone_id: Option<i64>,
    milestone_name: Option<String>,
    default_billable: DefaultBillable,
    total_seconds: i64,
    billable_seconds: i64,
    checklist_total: i64,
    checklist_done: i64,
    blocked: i64,
    blocker_ids: String,
    dependent_ids: String,
}

fn task_row(x: &Row) -> rusqlite::Result<TaskRow> {
    Ok(TaskRow {
        id: x.get(0)?,
        project_id: x.get(1)?,
        project_name: x.get(2)?,
        project_code: x.get(3)?,
        name: x.get(4)?,
        description: x.get(5)?,
        status: x.get(6)?,
        priority: x.get(7)?,
        estimated_hours: x.get(8)?,
        hourly_rate: x.get(9)?,
        due_date: x.get(10)?,
        created_by: x.get(11)?,
        creator_username: x.get(12)?,
        creator_full_name: x.get(13)?,
        created_at: x.get(14)?,
        updated_at: x.get(15)?,
        started_at: x.get(16)?,
        completed_at: x.get(17)?,
        color: x.get(18)?,
        tags: x.get(19)?,
        custom_fields: x.get(20)?,
        milestone_id: x.get(21)?,
        milestone_name: x.get(22)?,
        default_billable: x.get(23)?,
        total_seconds: x.get(24)?,
        billable_seconds: x.get(25)?,
        checklist_total: x.get(26)?,
        checklist_done: x.get(27)?,
        blocked: x.get(28)?,
        blocker_ids: x.get(29)?,
        dependent_ids: x.get(30)?,
    })
}

pub fn display_name(username: &str, full_name: Option<&str>) -> String {
    match full_name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => username.to_owned(),
    }
}

fn parse_ids(text: &str) -> Vec<i64> {
    text.split(',')
        .filter_map(|p| p.trim().parse::<i64>().ok())
        .collect()
}

fn to_task(
    row: TaskRow,
    columns: &[StatusColumn],
    today: Date,
    assignees: Vec<Assignee>,
) -> Result<Task> {
    let total_hours = rules::hours(row.total_seconds)?;
    let total_billable_hours = rules::hours(row.billable_seconds)?;
    let progress_percentage = rules::progress_percentage(total_hours, row.estimated_hours)?;
    let custom_fields = row
        .custom_fields
        .as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let closed = rules::is_closed_with(columns, row.project_id, &row.status);
    let is_overdue = row.due_date.is_some_and(|d| today > d) && !closed;
    let assignee_ids: Vec<i64> = assignees.iter().map(|a| a.id).collect();
    let assigned_to = assignee_ids.first().copied();
    let assigned_user = assignees.first().map(|a| a.username.clone());
    let checklist_progress = rules::whole_percent(row.checklist_done, row.checklist_total);
    Ok(Task {
        id: row.id,
        project_id: row.project_id,
        project_code: rules::project_code(row.project_code.as_deref(), &row.project_name),
        project_name: row.project_name,
        name: row.name,
        description: row.description,
        status_display: rules::status_display(columns, row.project_id, &row.status),
        priority_display: rules::priority_display(&row.priority),
        priority_class: rules::priority_class(&row.priority),
        priority: row.priority,
        status: row.status,
        estimated_hours: row.estimated_hours,
        hourly_rate: row.hourly_rate,
        due_date: row.due_date,
        created_by: row.created_by,
        creator: row
            .creator_username
            .as_deref()
            .map(|name| display_name(name, row.creator_full_name.as_deref())),
        created_at: row.created_at,
        updated_at: row.updated_at,
        started_at: row.started_at,
        completed_at: row.completed_at,
        color: row.color,
        tag_list: rules::tag_list(row.tags.as_deref()),
        tags: row.tags,
        custom_fields,
        milestone_id: row.milestone_id,
        milestone_name: row.milestone_name,
        default_billable: row.default_billable,
        assignee_ids,
        assignees,
        assigned_to,
        assigned_user,
        total_hours,
        total_billable_hours,
        progress_percentage,
        is_active: !closed,
        is_overdue,
        is_blocked: row.blocked != 0,
        blocker_ids: parse_ids(&row.blocker_ids),
        dependent_ids: parse_ids(&row.dependent_ids),
        checklist_total: row.checklist_total,
        checklist_done: row.checklist_done,
        checklist_progress,
    })
}

fn assignees_for(r: &Reader, task_ids: &[i64]) -> Result<HashMap<i64, Vec<Assignee>>> {
    let mut map: HashMap<i64, Vec<Assignee>> = HashMap::new();
    if task_ids.is_empty() {
        return Ok(map);
    }
    let list = join_ids(task_ids);
    let mut q = r.prepare(&format!(
        "SELECT ta.task_id, u.id, u.username, u.full_name FROM task_assignees ta
         JOIN users u ON u.id = ta.user_id WHERE ta.task_id IN ({list}) ORDER BY ta.id ASC"
    ))?;
    let rows = q.query_map([], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, String>(2)?,
            x.get::<_, Option<String>>(3)?,
        ))
    })?;
    for row in rows {
        let (task_id, id, username, full_name) = row?;
        map.entry(task_id).or_default().push(Assignee {
            id,
            display_name: display_name(&username, full_name.as_deref()),
            username,
        });
    }
    Ok(map)
}

/// Active Kanban columns (project ones and global ones), ordered by position.
pub fn status_columns(r: &Reader) -> Result<Vec<StatusColumn>> {
    let mut q = r.prepare(
        "SELECT project_id, \"key\", label, is_complete_state, wip_limit FROM kanban_columns
         WHERE is_active = 1 ORDER BY position ASC, id ASC",
    )?;
    let rows = q.query_map([], |x| {
        Ok(StatusColumn {
            project_id: x.get(0)?,
            key: x.get(1)?,
            label: x.get(2)?,
            is_complete_state: x.get(3)?,
            wip_limit: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn find(r: &Reader, id: i64, today: Date) -> Result<Option<Task>> {
    let columns = status_columns(r)?;
    let mut q = r.prepare(&format!("SELECT {SELECT_COLUMNS}{FROM} WHERE t.id = ?1"))?;
    let row = q.query_row([id], task_row).optional()?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut map = assignees_for(r, &[id])?;
    let assignees = map.remove(&id).unwrap_or_default();
    Ok(Some(to_task(row, &columns, today, assignees)?))
}

pub fn get(r: &Reader, id: i64, today: Date) -> Result<Task> {
    find(r, id, today)?.ok_or_else(|| Error::not_found("Task not found"))
}

/// The stored columns of a task, for checks before a change.
#[derive(Debug, Clone)]
pub struct RawTask {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub estimated_hours: Option<Dec4>,
    pub hourly_rate: Option<Dec4>,
    pub due_date: Option<Date>,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub started_at: Option<Instant>,
    pub completed_at: Option<Instant>,
    pub color: Option<String>,
    pub tags: Option<String>,
    pub custom_fields: Option<String>,
    pub milestone_id: Option<i64>,
    pub default_billable: DefaultBillable,
}

fn raw_from_row(x: &Row) -> rusqlite::Result<RawTask> {
    Ok(RawTask {
        id: x.get(0)?,
        project_id: x.get(1)?,
        project_name: x.get(2)?,
        name: x.get(3)?,
        description: x.get(4)?,
        status: x.get(5)?,
        priority: x.get(6)?,
        estimated_hours: x.get(7)?,
        hourly_rate: x.get(8)?,
        due_date: x.get(9)?,
        created_by: x.get(10)?,
        created_at: x.get(11)?,
        updated_at: x.get(12)?,
        started_at: x.get(13)?,
        completed_at: x.get(14)?,
        color: x.get(15)?,
        tags: x.get(16)?,
        custom_fields: x.get(17)?,
        milestone_id: x.get(18)?,
        default_billable: x.get(19)?,
    })
}

fn find_raw(r: &Reader, id: i64) -> Result<Option<RawTask>> {
    Ok(r.query_row(
        "SELECT t.id, t.project_id, p.name, t.name, t.description, t.status, t.priority, t.estimated_hours,
                t.hourly_rate, t.due_date, t.created_by, t.created_at, t.updated_at, t.started_at,
                t.completed_at, t.color, t.tags, t.custom_fields, t.milestone_id, t.default_billable
         FROM tasks t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
        [id],
        raw_from_row,
    )
    .optional()?)
}

fn require_raw(r: &Reader, id: i64) -> Result<RawTask> {
    find_raw(r, id)?.ok_or_else(|| Error::not_found("Task not found"))
}

// ---------------------------------------------------------------------------
// Projects, permissions and access
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ProjectInfo {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub client_id: i64,
    pub client_name: Option<String>,
    pub status: String,
    pub color: Option<String>,
    pub billable: bool,
    pub created_by: Option<i64>,
}

fn project(r: &Reader, id: i64) -> Result<Option<ProjectInfo>> {
    Ok(r.query_row(
        "SELECT p.id, p.name, p.code, p.client_id, c.name, p.status, p.color, p.billable, p.created_by
         FROM projects p LEFT JOIN clients c ON c.id = p.client_id WHERE p.id = ?1",
        [id],
        |x| {
            let name: String = x.get(1)?;
            let code: Option<String> = x.get(2)?;
            Ok(ProjectInfo {
                id: x.get(0)?,
                code: rules::project_code(code.as_deref(), &name),
                name,
                client_id: x.get(3)?,
                client_name: x.get(4)?,
                status: x.get(5)?,
                color: x.get(6)?,
                billable: x.get(7)?,
                created_by: x.get(8)?,
            })
        },
    )
    .optional()?)
}

fn brief(p: &ProjectInfo) -> ProjectBrief {
    ProjectBrief {
        id: p.id,
        name: p.name.clone(),
        code: p.code.clone(),
        client_name: p.client_name.clone(),
        status: p.status.clone(),
    }
}

/// `_can_edit_project`: admin or a project-edit permission.
pub fn can_edit_project(user: &User, project: &ProjectInfo) -> bool {
    user.is_admin
        || user.can("edit_projects")
        || user.can("edit_all_projects")
        || (user.can("edit_own_projects") && project.created_by == Some(user.id))
}

fn scope_allows_project(r: &Reader, user: &User, project_id: i64) -> Result<bool> {
    Ok(user.is_admin || user.scope(r)?.allows_project(project_id))
}

/// `user_can_log_time_on_project`: the projects this person may put time (and tasks) on.
fn may_track(r: &Reader, user: &User, project_id: i64) -> Result<bool> {
    Ok(match user.time_project_ids(r)? {
        None => true,
        Some(ids) => ids.contains(&project_id),
    })
}

#[derive(Debug, Clone, Copy)]
pub struct TaskAccess {
    pub view: bool,
    pub edit: bool,
    pub delete: bool,
    pub manage: bool,
    pub assign: bool,
}

/// The rights of a person on a task, or None when there is no such task.
pub fn task_access(r: &Reader, user: &User, id: i64) -> Result<Option<TaskAccess>> {
    match find_raw(r, id)? {
        Some(raw) => Ok(Some(access_for(r, user, &raw)?)),
        None => Ok(None),
    }
}

pub fn access_for(r: &Reader, user: &User, task: &RawTask) -> Result<TaskAccess> {
    let assigned: i64 = r.query_row(
        "SELECT count(*) FROM task_assignees WHERE task_id = ?1 AND user_id = ?2",
        params![task.id, user.id],
        |x| x.get(0),
    )?;
    let is_assignee = assigned > 0;
    let p = project(r, task.project_id)?;
    let project_editor = p.as_ref().is_some_and(|p| can_edit_project(user, p));
    let scope = user.scope(r)?;
    let view = user.is_admin
        || task.created_by == user.id
        || is_assignee
        || (user.can("view_all_tasks") && scope.allows_project(task.project_id));
    let edit = user.is_admin
        || user.can("edit_all_tasks")
        || (task.created_by == user.id && user.can("edit_own_tasks"))
        || project_editor;
    let delete = user.is_admin
        || user.can("delete_all_tasks")
        || (task.created_by == user.id && user.can("delete_own_tasks"))
        || project_editor;
    let manage =
        user.is_admin || is_assignee || task.created_by == user.id || user.can("edit_all_tasks");
    let assign = edit || user.can("assign_tasks");
    Ok(TaskAccess {
        view,
        edit,
        delete,
        manage,
        assign,
    })
}

// ---------------------------------------------------------------------------
// Small checks
// ---------------------------------------------------------------------------

fn check_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Task name is required"));
    }
    if name.chars().count() > 200 {
        return Err(Error::field(
            "name",
            "Task name cannot be longer than 200 characters.",
        ));
    }
    Ok(name.to_owned())
}

fn clean_description(raw: Option<String>) -> Option<String> {
    let text = raw?.trim().chars().take(5000).collect::<String>();
    let text = text.trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

fn check_estimated(value: Option<Dec4>) -> Result<Option<Dec4>> {
    match value {
        Some(d) if d.is_negative() => Err(Error::field(
            "estimated_hours",
            "Estimated hours cannot be negative.",
        )),
        other => Ok(other),
    }
}

fn clean_rate(value: Option<Dec4>) -> Result<Option<Dec4>> {
    let Some(rate) = value else {
        return Ok(None);
    };
    let bad = || Error::field("hourly_rate", "Invalid hourly rate format");
    if rate.is_negative() {
        return Err(bad());
    }
    let rounded = rate.round_to(2)?;
    if rounded > Dec4::parse("9999999.99")? {
        return Err(bad());
    }
    Ok(Some(rounded))
}

fn normalize_ids(ids: &[i64]) -> Vec<i64> {
    let mut out = Vec::new();
    for id in ids {
        if !out.contains(id) {
            out.push(*id);
        }
    }
    out
}

fn check_users_exist(r: &Reader, ids: &[i64]) -> Result<()> {
    for id in ids {
        let n: i64 = r.query_row("SELECT count(*) FROM users WHERE id = ?1", [id], |x| {
            x.get(0)
        })?;
        if n == 0 {
            return Err(Error::field("assignee_ids", "Selected user does not exist"));
        }
    }
    Ok(())
}

fn validate_milestone(r: &Reader, milestone_id: i64, project_id: i64) -> Result<()> {
    let n: i64 = r.query_row(
        "SELECT count(*) FROM milestones WHERE id = ?1 AND project_id = ?2",
        params![milestone_id, project_id],
        |x| x.get(0),
    )?;
    if n == 0 {
        return Err(Error {
            code: "invalid_milestone",
            ..Error::field(
                "milestone_id",
                "Milestone must belong to the task's project",
            )
        });
    }
    Ok(())
}

fn milestone_in_project(r: &Reader, milestone_id: i64, project_id: i64) -> Result<bool> {
    let n: i64 = r.query_row(
        "SELECT count(*) FROM milestones WHERE id = ?1 AND project_id = ?2",
        params![milestone_id, project_id],
        |x| x.get(0),
    )?;
    Ok(n > 0)
}

fn has_other_users_time(r: &Reader, task_id: i64, user_id: i64) -> Result<bool> {
    let n: i64 = r.query_row(
        "SELECT count(*) FROM time_entries WHERE task_id = ?1 AND user_id <> ?2",
        params![task_id, user_id],
        |x| x.get(0),
    )?;
    Ok(n > 0)
}

fn cf_definitions(r: &Reader) -> Result<Vec<CustomFieldOption>> {
    let mut q = r.prepare(
        "SELECT field_key, label, description, is_mandatory FROM custom_field_definitions
         WHERE entity_type = 'task' AND is_active = 1 ORDER BY \"order\" ASC, id ASC",
    )?;
    let rows = q.query_map([], |x| {
        Ok(CustomFieldOption {
            field_key: x.get(0)?,
            label: x.get(1)?,
            description: x.get(2)?,
            is_mandatory: x.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn merge_custom_fields(
    r: &Reader,
    existing: Option<&str>,
    incoming: Option<&Map<String, Value>>,
) -> Result<Option<String>> {
    let mut map: Map<String, Value> = existing
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default();
    if let Some(incoming) = incoming {
        for (key, value) in incoming {
            match value {
                Value::Null => {
                    map.remove(key);
                }
                Value::String(text) if text.trim().is_empty() => {
                    map.remove(key);
                }
                Value::String(_) | Value::Bool(_) | Value::Number(_) => {
                    map.insert(key.clone(), value.clone());
                }
                _ => {
                    return Err(Error::field(
                        "custom_fields",
                        "Custom field values must be text.",
                    ));
                }
            }
        }
    }
    let enforce = incoming.is_some();
    for def in cf_definitions(r)?.into_iter().filter(|_| enforce) {
        if def.is_mandatory {
            let present = map.get(&def.field_key).is_some_and(|v| match v {
                Value::Null => false,
                Value::String(text) => !text.trim().is_empty(),
                _ => true,
            });
            if !present {
                return Err(Error::field(
                    format!("custom_field_{}", def.field_key),
                    format!("Custom field '{}' is required", def.label),
                ));
            }
        }
    }
    if map.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Value::Object(map).to_string()))
    }
}

fn event_task(task: &Task) -> Value {
    json!({
        "id": task.id,
        "name": task.name,
        "status": task.status,
        "project_id": task.project_id,
        "assigned_to": task.assigned_to,
    })
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

struct MailTarget {
    email: Option<String>,
    full_name: Option<String>,
    username: String,
    email_on: bool,
    task_on: bool,
}

fn notify_assigned(tx: &Tx, task: &Task, actor: &User, added: &[i64]) -> Result<()> {
    let base: String = tx.setting("app_base_url")?;
    for uid in added {
        if *uid == actor.id {
            continue;
        }
        let row = tx
            .query_row(
                "SELECT email, full_name, username, email_notifications, notification_task_assigned
                 FROM users WHERE id = ?1",
                [uid],
                |x| {
                    Ok(MailTarget {
                        email: x.get(0)?,
                        full_name: x.get(1)?,
                        username: x.get(2)?,
                        email_on: x.get(3)?,
                        task_on: x.get(4)?,
                    })
                },
            )
            .optional()?;
        let Some(MailTarget {
            email,
            full_name,
            username,
            email_on,
            task_on,
        }) = row
        else {
            continue;
        };
        if !email_on || !task_on {
            continue;
        }
        let Some(email) = email.map(|e| e.trim().to_owned()).filter(|e| !e.is_empty()) else {
            continue;
        };
        let display = display_name(&username, full_name.as_deref());
        let url = if base.trim().is_empty() {
            None
        } else {
            Some(format!(
                "{}/tasks/{}",
                base.trim().trim_end_matches('/'),
                task.id
            ))
        };
        let due = task
            .due_date
            .map(|d| d.to_string())
            .unwrap_or_else(|| "Not set".to_owned());
        let description = task
            .description
            .clone()
            .unwrap_or_else(|| "No description provided".to_owned());
        let mut text = format!(
            "Hello {display},\n\n{} has assigned you to a task.\n\nTask Details:\n- Task: {}\n- Project: {}\n- Priority: {}\n- Due Date: {due}\n- Status: {}\n\nDescription:\n{description}\n",
            actor.display_name(),
            task.name,
            task.project_name,
            task.priority_display,
            task.status
        );
        if let Some(url) = &url {
            text.push_str(&format!("\nView task: {url}\n"));
        }
        text.push_str("\n---\nTime Will Bill - Time Tracking & Project Management\n");
        let link = url
            .as_ref()
            .map(|u| format!("<p><a href=\"{}\">View task</a></p>", escape_html(u)))
            .unwrap_or_default();
        let html = format!(
            "<p>Hello {},</p><p>{} has assigned you to a task.</p><ul><li>Task: {}</li><li>Project: {}</li><li>Priority: {}</li><li>Due Date: {}</li><li>Status: {}</li></ul><p>Description:</p><p>{}</p>{link}",
            escape_html(&display),
            escape_html(actor.display_name()),
            escape_html(&task.name),
            escape_html(&task.project_name),
            escape_html(&task.priority_display),
            escape_html(&due),
            escape_html(&task.status),
            escape_html(&description).replace('\n', "<br>")
        );
        let mail = Mail {
            to: vec![email],
            subject: format!("You've been assigned to task: {}", task.name),
            text,
            html: Some(html),
            ..Mail::default()
        };
        tx.mail(&mail)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Status changes
// ---------------------------------------------------------------------------

fn wip_violation(
    r: &Reader,
    columns: &[StatusColumn],
    project_id: i64,
    status: &str,
    exclude_id: Option<i64>,
) -> Result<Option<String>> {
    let Some(column) = rules::column_for_status(columns, project_id, status) else {
        return Ok(None);
    };
    let Some(limit) = column.wip_limit.filter(|n| *n > 0) else {
        return Ok(None);
    };
    let count: i64 = r.query_row(
        "SELECT count(*) FROM tasks WHERE project_id = ?1 AND status = ?2 AND id <> ?3",
        params![project_id, status, exclude_id.unwrap_or(0)],
        |x| x.get(0),
    )?;
    if count + 1 > limit {
        Ok(Some(format!(
            "Column \"{}\" has reached its work-in-progress limit ({} tasks).",
            column.label, limit
        )))
    } else {
        Ok(None)
    }
}

struct StatusPlan {
    status: String,
    started_at: Option<Instant>,
    completed_at: Option<Instant>,
    changed: bool,
}

fn plan_status_change(
    r: &Reader,
    old: &RawTask,
    project_id: i64,
    new_status: &str,
    columns: &[StatusColumn],
    now: Instant,
) -> Result<StatusPlan> {
    let valid = rules::valid_statuses(columns, project_id);
    if !valid.iter().any(|v| v == new_status) {
        return Err(Error::field("status", "Invalid status"));
    }
    if new_status == old.status {
        return Ok(StatusPlan {
            status: old.status.clone(),
            started_at: old.started_at,
            completed_at: old.completed_at,
            changed: false,
        });
    }
    if let Some(message) = wip_violation(r, columns, project_id, new_status, Some(old.id))? {
        return Err(Error {
            code: "WIP_LIMIT",
            ..Error::conflict(message)
        });
    }
    let mut started_at = old.started_at;
    let mut completed_at = old.completed_at;
    let old_complete = rules::is_complete(columns, project_id, &old.status);
    let new_complete = rules::is_complete(columns, project_id, new_status);
    if new_status == "in_progress" {
        if old_complete {
            completed_at = None;
            if started_at.is_none() {
                started_at = Some(now);
            }
        } else {
            let mut q = r.prepare(
                "SELECT b.name, b.status, b.project_id FROM task_dependencies d
                 JOIN tasks b ON b.id = d.depends_on_id
                 WHERE d.task_id = ?1 ORDER BY d.id",
            )?;
            let blockers: Vec<(String, String, i64)> = q
                .query_map([old.id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?;
            // A blocker that reached its project's complete state no longer blocks.
            let names: Vec<String> = blockers
                .into_iter()
                .filter(|(_, status, block_project)| {
                    !rules::is_closed_with(columns, *block_project, status)
                })
                .map(|(name, _, _)| name)
                .collect();
            if !names.is_empty() {
                return Err(Error::invalid(format!(
                    "Cannot start a blocked task. Waiting on: {}",
                    names.join(", ")
                )));
            }
            started_at = Some(now);
        }
    } else if new_complete {
        if old.status == "cancelled" {
            return Err(Error::invalid("Cannot complete a cancelled task"));
        }
        if !old_complete {
            completed_at = Some(now);
        }
    } else if new_status == "cancelled" {
        if old_complete {
            return Err(Error::invalid("Cannot cancel a completed task"));
        }
    } else if old_complete {
        completed_at = None;
    }
    Ok(StatusPlan {
        status: new_status.to_owned(),
        started_at,
        completed_at,
        changed: true,
    })
}

fn emit_status_events(
    tx: &Tx,
    columns: &[StatusColumn],
    task: &Task,
    old_status: &str,
    actor_id: i64,
) -> Result<()> {
    let payload = json!({
        "id": task.id,
        "task_id": task.id,
        "project_id": task.project_id,
        "user_id": actor_id,
        "old_status": old_status,
        "new_status": task.status,
        "task": event_task(task),
    });
    tx.event_for(
        "task.status_changed",
        payload.clone(),
        &Audience::new().project(task.project_id),
    )?;
    if rules::is_complete(columns, task.project_id, &task.status) {
        tx.event_for(
            "task.completed",
            payload,
            &Audience::new().project(task.project_id),
        )?;
    }
    Ok(())
}

pub fn change_status(tx: &Tx, user: &User, id: i64, new_status: &str) -> Result<Task> {
    let today = tx.today_for(user)?;
    let old = require_raw(tx, id)?;
    let access = access_for(tx, user, &old)?;
    if !access.view {
        return Err(Error::not_found("Task not found"));
    }
    if !access.manage {
        return Err(Error::forbidden());
    }
    let old_task = get(tx, id, today)?;
    let columns = status_columns(tx)?;
    let now = tx.now();
    let plan = plan_status_change(tx, &old, old.project_id, new_status.trim(), &columns, now)?;
    if !plan.changed {
        return Ok(old_task);
    }
    tx.execute(
        "UPDATE tasks SET status = ?1, started_at = ?2, completed_at = ?3, updated_at = ?4 WHERE id = ?5",
        params![plan.status, plan.started_at, plan.completed_at, now, id],
    )?;
    let task = get(tx, id, today)?;
    tx.log(
        Change::updated("task", id, &task.name)
            .describe(format!("Task moved from {} to {}", old.status, task.status))
            .before(&old_task)
            .after(&task),
    )?;
    emit_status_events(tx, &columns, &task, &old.status, user.id)?;
    Ok(task)
}

pub fn change_priority(tx: &Tx, user: &User, id: i64, priority: Priority) -> Result<Task> {
    let today = tx.today_for(user)?;
    let old = require_raw(tx, id)?;
    let access = access_for(tx, user, &old)?;
    if !access.view {
        return Err(Error::not_found("Task not found"));
    }
    if !access.edit {
        return Err(Error::forbidden());
    }
    let old_task = get(tx, id, today)?;
    let now = tx.now();
    tx.execute(
        "UPDATE tasks SET priority = ?1, updated_at = ?2 WHERE id = ?3",
        params![priority.as_str(), now, id],
    )?;
    let task = get(tx, id, today)?;
    tx.log(
        Change::updated("task", id, &task.name)
            .describe(format!(
                "Task priority updated to {}",
                task.priority_display
            ))
            .before(&old_task)
            .after(&task),
    )?;
    tx.event_for(
        "task.updated",
        json!({"id": id, "task_id": id, "project_id": task.project_id, "user_id": user.id, "task": event_task(&task)}),
        &Audience::new().project(task.project_id),
        )?;
    Ok(task)
}

// ---------------------------------------------------------------------------
// Create, update, delete, assignees
// ---------------------------------------------------------------------------

fn insert_assignees(tx: &Tx, task_id: i64, ids: &[i64], now: Instant) -> Result<()> {
    let mut q = tx.prepare_cached(
        "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
    )?;
    for id in ids {
        q.execute(params![task_id, id, now])?;
    }
    Ok(())
}

struct AssigneeDiff {
    added: Vec<i64>,
    changed: bool,
}

fn apply_assignees(tx: &Tx, task_id: i64, new_ids: &[i64], now: Instant) -> Result<AssigneeDiff> {
    let current: Vec<i64> = {
        let mut q =
            tx.prepare("SELECT user_id FROM task_assignees WHERE task_id = ?1 ORDER BY id")?;
        q.query_map([task_id], |x| x.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut removed = false;
    for old in &current {
        if !new_ids.contains(old) {
            tx.execute(
                "DELETE FROM task_assignees WHERE task_id = ?1 AND user_id = ?2",
                params![task_id, old],
            )?;
            removed = true;
        }
    }
    let mut added = Vec::new();
    for id in new_ids {
        if !current.contains(id) {
            tx.execute(
                "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                params![task_id, id, now],
            )?;
            added.push(*id);
        }
    }
    Ok(AssigneeDiff {
        changed: removed || !added.is_empty(),
        added,
    })
}

fn create(tx: &Tx, user: Option<&User>, new: NewTask) -> Result<Task> {
    if let Some(user) = user {
        user.require("create_tasks")?;
    }
    let name = check_name(&new.name)?;
    let p = project(tx, new.project_id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    if let Some(user) = user
        && !may_track(tx, user, p.id)?
    {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have access to this project",
        ));
    }
    let created_by = user
        .map(|u| u.id)
        .or(new.created_by)
        .ok_or_else(|| Error::internal("a task needs a creator"))?;
    let columns = status_columns(tx)?;
    let valid = rules::valid_statuses(&columns, p.id);
    let status = new
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| valid.iter().any(|v| v == s))
        .unwrap_or("todo")
        .to_owned();
    let estimated_hours = check_estimated(new.estimated_hours)?;
    let mut hourly_rate = None;
    if user.is_none() || user.is_some_and(|u| u.see_prices() && can_edit_project(u, &p)) {
        hourly_rate = clean_rate(new.hourly_rate)?;
    }
    let description = clean_description(new.description);
    let tags = rules::clean_tags(new.tags.as_deref());
    let color = rules::clean_color(new.color.as_deref())?;
    if let Some(milestone_id) = new.milestone_id {
        validate_milestone(tx, milestone_id, p.id)?;
    }
    let custom_fields = merge_custom_fields(tx, None, new.custom_fields.as_ref())?;
    let assignee_ids = normalize_ids(&new.assignee_ids);
    check_users_exist(tx, &assignee_ids)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO tasks (project_id, name, description, status, priority, estimated_hours, hourly_rate,
             due_date, created_by, created_at, updated_at, color, tags, custom_fields, milestone_id, default_billable)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            p.id,
            name,
            description,
            status,
            new.priority.as_str(),
            estimated_hours,
            hourly_rate,
            new.due_date,
            created_by,
            now,
            color,
            tags,
            custom_fields,
            new.milestone_id,
            new.default_billable.as_str(),
        ],
    )?;
    let id = tx.last_insert_rowid();
    insert_assignees(tx, id, &assignee_ids, now)?;
    let today = tx.today()?;
    let task = get(tx, id, today)?;
    tx.log(
        Change::created("task", id, &task.name)
            .describe(format!(
                "Created task \"{}\" in project \"{}\"",
                task.name, p.name
            ))
            .after(&task),
    )?;
    tx.event_for(
        "task.created",
        json!({
            "id": id,
            "task_id": id,
            "project_id": p.id,
            "created_by": created_by,
            "priority": task.priority,
            "user_id": user.map(|u| u.id),
            "task": event_task(&task),
        }),
        &Audience::new().project(p.id),
    )?;
    if !assignee_ids.is_empty() {
        tx.event_for(
            "task.assigned",
            json!({
                "id": id,
                "task_id": id,
                "project_id": p.id,
                "user_id": user.map(|u| u.id),
                "assignee_ids": assignee_ids,
                "task": event_task(&task),
            }),
            &Audience::new().project(p.id),
        )?;
        if let Some(actor) = user {
            notify_assigned(tx, &task, actor, &assignee_ids)?;
        }
    }
    Ok(task)
}

fn update(
    tx: &Tx,
    user: Option<&User>,
    id: i64,
    edit: TaskEdit,
) -> Result<(Task, twb_time::store::MovedHours)> {
    let old = require_raw(tx, id)?;
    if let Some(user) = user {
        let access = access_for(tx, user, &old)?;
        if !access.view {
            return Err(Error::not_found("Task not found"));
        }
        if !access.edit {
            return Err(Error::forbidden());
        }
    }
    let today = match user {
        Some(user) => tx.today_for(user)?,
        None => tx.today()?,
    };
    let old_task = get(tx, id, today)?;
    let name = match edit.name {
        Some(raw) => check_name(&raw)?,
        None => old.name.clone(),
    };
    let mut project_id = old.project_id;
    let mut project_changed = false;
    let mut moved_hours = twb_time::store::MovedHours::default();
    if let Some(pid) = edit.project_id
        && pid != old.project_id
    {
        let new_project = project(tx, pid)?.ok_or_else(|| {
            Error::field(
                "project_id",
                "Selected project does not exist or is inactive",
            )
        })?;
        if new_project.status != "active" {
            return Err(Error::field(
                "project_id",
                "Selected project does not exist or is inactive",
            ));
        }
        if let Some(user) = user {
            if !may_track(tx, user, pid)? {
                return Err(Error::field(
                    "project_id",
                    "You do not have access to the selected project",
                ));
            }
            if !user.is_admin && has_other_users_time(tx, id, user.id)? {
                return Err(Error::invalid(
                    "Other people have time on this task. Ask an administrator to move it.",
                ));
            }
        }
        project_id = pid;
        project_changed = true;
    }
    let milestone_id = match edit.milestone_id {
        Some(value) => {
            if let Some(m) = value {
                validate_milestone(tx, m, project_id)?;
            }
            value
        }
        None => match old.milestone_id {
            Some(m) if project_changed && !milestone_in_project(tx, m, project_id)? => None,
            other => other,
        },
    };
    let priority = edit.priority.map(|p| p.as_str().to_owned());
    let estimated_hours = match edit.estimated_hours {
        Some(value) => check_estimated(value)?,
        None => old.estimated_hours,
    };
    let can_rate = match user {
        None => true,
        Some(u) => {
            u.see_prices()
                && match project(tx, project_id)? {
                    Some(p) => can_edit_project(u, &p),
                    None => false,
                }
        }
    };
    let hourly_rate = if can_rate {
        match edit.hourly_rate {
            Some(value) => clean_rate(value)?,
            None => old.hourly_rate,
        }
    } else {
        old.hourly_rate
    };
    let due_date = match edit.due_date {
        Some(value) => value,
        None => old.due_date,
    };
    let description = match edit.description {
        Some(value) => clean_description(value),
        None => old.description.clone(),
    };
    let tags = match edit.tags {
        Some(value) => rules::clean_tags(value.as_deref()),
        None => old.tags.clone(),
    };
    let color = match edit.color {
        Some(value) => rules::clean_color(value.as_deref())?,
        None => old.color.clone(),
    };
    let default_billable = edit.default_billable.unwrap_or(old.default_billable);
    let custom_fields = match edit.custom_fields.as_ref() {
        Some(incoming) => merge_custom_fields(tx, old.custom_fields.as_deref(), Some(incoming))?,
        None => old.custom_fields.clone(),
    };
    let columns = status_columns(tx)?;
    let now = tx.now();
    let mut status = old.status.clone();
    let mut started_at = old.started_at;
    let mut completed_at = old.completed_at;
    let mut status_changed = false;
    if let Some(new_status) = edit.status.as_deref() {
        let plan = plan_status_change(tx, &old, project_id, new_status.trim(), &columns, now)?;
        if plan.changed {
            status = plan.status;
            started_at = plan.started_at;
            completed_at = plan.completed_at;
            status_changed = true;
        }
    }
    let assignee_change = edit.assignee_ids.map(|ids| normalize_ids(&ids));
    if let Some(ids) = &assignee_change {
        check_users_exist(tx, ids)?;
    }
    tx.execute(
        "UPDATE tasks SET project_id = ?1, name = ?2, description = ?3, status = ?4, priority = ?5,
             estimated_hours = ?6, hourly_rate = ?7, due_date = ?8, updated_at = ?9, started_at = ?10,
             completed_at = ?11, color = ?12, tags = ?13, custom_fields = ?14, milestone_id = ?15,
             default_billable = ?16 WHERE id = ?17",
        params![
            project_id,
            name,
            description,
            status,
            priority.unwrap_or(old.priority.clone()),
            estimated_hours,
            hourly_rate,
            due_date,
            now,
            started_at,
            completed_at,
            color,
            tags,
            custom_fields,
            milestone_id,
            default_billable.as_str(),
            id,
        ],
    )?;
    if project_changed {
        moved_hours = twb_time::store::move_task_hours(tx, id, project_id)?;
    }
    let diff = match &assignee_change {
        Some(ids) => Some(apply_assignees(tx, id, ids, now)?),
        None => None,
    };
    let task = get(tx, id, today)?;
    tx.log(
        Change::updated("task", id, &task.name)
            .describe(format!("Updated task \"{}\"", task.name))
            .before(&old_task)
            .after(&task),
    )?;
    let mut payload = json!({
        "id": id,
        "task_id": id,
        "project_id": task.project_id,
        "user_id": user.map(|u| u.id),
        "task": event_task(&task),
    });
    if project_changed {
        payload["old_project_id"] = json!(old.project_id);
        payload["new_project_id"] = json!(task.project_id);
    }
    tx.event_for(
        "task.updated",
        payload,
        &Audience::new().project(task.project_id),
    )?;
    if status_changed {
        let actor_id = user.map(|u| u.id).unwrap_or(0);
        emit_status_events(tx, &columns, &task, &old.status, actor_id)?;
    }
    if let Some(diff) = diff
        && diff.changed
    {
        tx.event_for(
            "task.assigned",
            json!({
                "id": id,
                "task_id": id,
                "project_id": task.project_id,
                "user_id": user.map(|u| u.id),
                "assignee_ids": task.assignee_ids,
                "task": event_task(&task),
            }),
            &Audience::new().project(task.project_id),
        )?;
        if let Some(actor) = user {
            notify_assigned(tx, &task, actor, &diff.added)?;
        }
    }
    Ok((task, moved_hours))
}

pub fn create_task(tx: &Tx, user: &User, new: NewTask) -> Result<Task> {
    create(tx, Some(user), new)
}

pub fn update_task(
    tx: &Tx,
    user: &User,
    id: i64,
    edit: TaskEdit,
) -> Result<(Task, twb_time::store::MovedHours)> {
    update(tx, Some(user), id, edit)
}

pub fn assign(tx: &Tx, user: &User, id: i64, ids: &[i64]) -> Result<Task> {
    let today = tx.today_for(user)?;
    let old = require_raw(tx, id)?;
    let access = access_for(tx, user, &old)?;
    if !access.view {
        return Err(Error::not_found("Task not found"));
    }
    if !access.assign {
        return Err(Error::forbidden());
    }
    let ids = normalize_ids(ids);
    check_users_exist(tx, &ids)?;
    let old_task = get(tx, id, today)?;
    let now = tx.now();
    let diff = apply_assignees(tx, id, &ids, now)?;
    if !diff.changed {
        return Ok(old_task);
    }
    tx.execute(
        "UPDATE tasks SET updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let task = get(tx, id, today)?;
    tx.log(
        Change::updated("task", id, &task.name)
            .describe("Task assignees changed")
            .before(&old_task)
            .after(&task),
    )?;
    tx.event_for(
        "task.assigned",
        json!({
            "id": id,
            "task_id": id,
            "project_id": task.project_id,
            "user_id": user.id,
            "assignee_ids": task.assignee_ids,
            "task": event_task(&task),
        }),
        &Audience::new().project(task.project_id),
    )?;
    notify_assigned(tx, &task, user, &diff.added)?;
    Ok(task)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = require_raw(tx, id)?;
    let access = access_for(tx, user, &old)?;
    if !access.view {
        return Err(Error::not_found("Task not found"));
    }
    if !access.delete {
        return Err(Error::forbidden());
    }
    let today = tx.today_for(user)?;
    let old_task = get(tx, id, today)?;
    let entries: i64 = tx.query_row(
        "SELECT count(*) FROM time_entries WHERE task_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if entries > 0 {
        return Err(Error::conflict(format!(
            "This task has {entries} time entries. Move or delete the hours before deleting the task."
        )));
    }
    let comments: i64 = tx.query_row(
        "SELECT count(*) FROM comments WHERE task_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if comments > 0 {
        return Err(Error::conflict(format!(
            "This task has {comments} comments. Delete its comments before deleting the task."
        )));
    }
    tx.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("task", id, &old_task.name)
            .describe(format!("Deleted task \"{}\"", old_task.name))
            .before(&old_task),
    )?;
    tx.event_for(
        "task.deleted",
        json!({"id": id, "task_id": id, "project_id": old_task.project_id, "user_id": user.id}),
        &Audience::new().project(old_task.project_id),
    )?;
    Ok(())
}

/// The old project delete removed the project's tasks, their assignees, checklist items and
/// dependencies, and its milestones. The `projects` area calls this inside its own transaction
/// (through the registry `ProjectDelete` hook).
pub fn delete_for_project(tx: &Tx, project_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM task_assignees WHERE task_id IN (SELECT id FROM tasks WHERE project_id = ?1)",
        [project_id],
    )?;
    tx.execute(
        "DELETE FROM task_checklist_items WHERE task_id IN (SELECT id FROM tasks WHERE project_id = ?1)",
        [project_id],
    )?;
    tx.execute(
        "DELETE FROM task_dependencies WHERE task_id IN (SELECT id FROM tasks WHERE project_id = ?1)
            OR depends_on_id IN (SELECT id FROM tasks WHERE project_id = ?1)",
        [project_id],
    )?;
    tx.execute("DELETE FROM tasks WHERE project_id = ?1", [project_id])?;
    tx.execute("DELETE FROM milestones WHERE project_id = ?1", [project_id])?;
    Ok(())
}

struct CopiedTask {
    id: i64,
    name: String,
    description: Option<String>,
    priority: String,
    estimated_hours: Option<Dec4>,
    hourly_rate: Option<Dec4>,
    due_date: Option<Date>,
    color: Option<String>,
    tags: Option<String>,
    custom_fields: Option<String>,
    external_ref: Option<String>,
}

/// Copies the tasks of a project, with who was assigned to each, into a new project (the old
/// project copy). The `projects` area calls this inside its own transaction (`ProjectCopy`).
pub fn copy_for_project(tx: &Tx, from: i64, to: i64, actor_id: i64) -> Result<()> {
    let now = tx.now();
    let mut q = tx.prepare(
        "SELECT id, name, description, priority, estimated_hours, hourly_rate, due_date, color, tags,
                custom_fields, external_ref
         FROM tasks WHERE project_id = ?1 ORDER BY id",
    )?;
    let tasks: Vec<CopiedTask> = q
        .query_map([from], |x| {
            Ok(CopiedTask {
                id: x.get(0)?,
                name: x.get(1)?,
                description: x.get(2)?,
                priority: x.get(3)?,
                estimated_hours: x.get(4)?,
                hourly_rate: x.get(5)?,
                due_date: x.get(6)?,
                color: x.get(7)?,
                tags: x.get(8)?,
                custom_fields: x.get(9)?,
                external_ref: x.get(10)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    drop(q);
    for task in tasks {
        tx.execute(
            "INSERT INTO tasks (project_id, name, description, status, priority, estimated_hours, hourly_rate,
                 due_date, created_by, created_at, updated_at, color, tags, custom_fields, external_ref, milestone_id)
             VALUES (?1, ?2, ?3, 'todo', ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10, ?11, ?12, ?13, NULL)",
            params![
                to,
                task.name,
                task.description,
                task.priority,
                task.estimated_hours,
                task.hourly_rate,
                task.due_date,
                actor_id,
                now,
                task.color,
                task.tags,
                task.custom_fields,
                task.external_ref,
            ],
        )?;
        let new_task_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at)
             SELECT ?1, user_id, ?2 FROM task_assignees WHERE task_id = ?3",
            params![new_task_id, now, task.id],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Lists, detail and export
// ---------------------------------------------------------------------------

pub fn page(
    r: &Reader,
    user: &User,
    filters: &TaskFilters,
    query: &ListQuery,
) -> Result<Page<Task>> {
    let w = build_where(r, user, filters, query)?;
    let condition = w.sql();
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(50).clamp(1, 100);
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM tasks t WHERE {condition}"),
        params_from_iter(w.values.iter()),
        |x| x.get(0),
    )?;
    let offset = i64::from(page - 1) * i64::from(per_page);
    let sql = format!(
        "SELECT {SELECT_COLUMNS}{FROM} WHERE {condition}{} LIMIT ? OFFSET ?",
        order_sql(query.sort.as_deref())?
    );
    let mut values = w.values.clone();
    values.push(SqlValue::Integer(i64::from(per_page)));
    values.push(SqlValue::Integer(offset));
    let mut q = r.prepare(&sql)?;
    let rows: Vec<TaskRow> = q
        .query_map(params_from_iter(values.iter()), task_row)?
        .collect::<rusqlite::Result<_>>()?;
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    let mut map = assignees_for(r, &ids)?;
    let columns = status_columns(r)?;
    let today = r.today_for(user)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.id;
        let assignees = map.remove(&id).unwrap_or_default();
        items.push(to_task(row, &columns, today, assignees)?);
    }
    Ok(Page {
        items,
        total,
        page,
        per_page,
    })
}

fn all_matching(
    r: &Reader,
    user: &User,
    filters: &TaskFilters,
    query: &ListQuery,
) -> Result<Vec<Task>> {
    let w = build_where(r, user, filters, query)?;
    let sql = format!(
        "SELECT {SELECT_COLUMNS}{FROM} WHERE {}{}",
        w.sql(),
        order_sql(query.sort.as_deref())?
    );
    let mut q = r.prepare(&sql)?;
    let rows: Vec<TaskRow> = q
        .query_map(params_from_iter(w.values.iter()), task_row)?
        .collect::<rusqlite::Result<_>>()?;
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    let mut map = assignees_for(r, &ids)?;
    let columns = status_columns(r)?;
    let today = r.today_for(user)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.id;
        let assignees = map.remove(&id).unwrap_or_default();
        out.push(to_task(row, &columns, today, assignees)?);
    }
    Ok(out)
}

pub fn checklist_state(r: &Reader, task_id: i64) -> Result<ChecklistState> {
    let mut q = r.prepare(
        "SELECT id, task_id, text, is_done, position, created_at, updated_at
         FROM task_checklist_items WHERE task_id = ?1 ORDER BY position ASC, id ASC",
    )?;
    let items: Vec<ChecklistItem> = q
        .query_map([task_id], |x| {
            Ok(ChecklistItem {
                id: x.get(0)?,
                task_id: x.get(1)?,
                text: x.get(2)?,
                is_done: x.get(3)?,
                position: x.get(4)?,
                created_at: x.get(5)?,
                updated_at: x.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let total = items.len() as i64;
    let done = items.iter().filter(|i| i.is_done).count() as i64;
    Ok(ChecklistState {
        progress: rules::whole_percent(done, total),
        items,
        total,
        done,
    })
}

fn blocked_by(
    r: &Reader,
    columns: &[StatusColumn],
    task_id: i64,
    project_id: i64,
) -> Result<Vec<Dependency>> {
    let mut q = r.prepare(
        "SELECT d.id, d.task_id, d.depends_on_id, d.dependency_type, b.name, b.status, d.created_at
         FROM task_dependencies d JOIN tasks b ON b.id = d.depends_on_id
         WHERE d.task_id = ?1 ORDER BY d.id",
    )?;
    let rows = q.query_map([task_id], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, DependencyType>(3)?,
            x.get::<_, String>(4)?,
            x.get::<_, String>(5)?,
            x.get::<_, Instant>(6)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, task_id, depends_on_id, dependency_type, name, status, created_at) = row?;
        let display = rules::status_display(columns, project_id, &status);
        out.push(Dependency {
            id,
            task_id,
            depends_on_id,
            dependency_type,
            depends_on_name: name,
            depends_on_status: status,
            depends_on_status_display: display,
            created_at,
        });
    }
    Ok(out)
}

fn blocks(
    r: &Reader,
    columns: &[StatusColumn],
    task_id: i64,
    project_id: i64,
) -> Result<Vec<DependentTask>> {
    let mut q = r.prepare(
        "SELECT d.id, d.task_id, b.name, b.status, d.dependency_type
         FROM task_dependencies d JOIN tasks b ON b.id = d.task_id
         WHERE d.depends_on_id = ?1 ORDER BY d.id",
    )?;
    let rows = q.query_map([task_id], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, String>(2)?,
            x.get::<_, String>(3)?,
            x.get::<_, DependencyType>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, dependent_id, name, status, dependency_type) = row?;
        let display = rules::status_display(columns, project_id, &status);
        out.push(DependentTask {
            id,
            task_id: dependent_id,
            name,
            status_display: display,
            status,
            dependency_type,
        });
    }
    Ok(out)
}

fn task_history(r: &Reader, task_id: i64) -> Result<Vec<TaskHistory>> {
    let mut q = r.prepare(
        "SELECT a.id, a.action, u.username, u.full_name, a.change_description, a.created_at
         FROM audit_logs a LEFT JOIN users u ON u.id = a.user_id
         WHERE a.entity_type = 'task' AND a.entity_id = ?1 ORDER BY a.id DESC LIMIT 20",
    )?;
    let rows = q.query_map([task_id], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, Option<String>>(2)?,
            x.get::<_, Option<String>>(3)?,
            x.get::<_, Option<String>>(4)?,
            x.get::<_, Instant>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, action, username, full_name, description, created_at) = row?;
        let user_name = username.map(|n| display_name(&n, full_name.as_deref()));
        out.push(TaskHistory {
            id,
            action,
            user_name,
            description,
            created_at,
        });
    }
    Ok(out)
}

fn task_time_entries(r: &Reader, task_id: i64) -> Result<Vec<TaskTimeEntry>> {
    let mut q = r.prepare(
        "SELECT te.id, te.user_id, u.username, u.full_name, te.work_date, te.start_time, te.end_time,
                COALESCE(te.duration_seconds, 0), te.notes, te.billable
         FROM time_entries te LEFT JOIN users u ON u.id = te.user_id
         WHERE te.task_id = ?1 ORDER BY te.start_time DESC, te.id DESC LIMIT 100",
    )?;
    let rows = q.query_map([task_id], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, i64>(1)?,
            x.get::<_, Option<String>>(2)?,
            x.get::<_, Option<String>>(3)?,
            x.get::<_, Date>(4)?,
            x.get::<_, Instant>(5)?,
            x.get::<_, Option<Instant>>(6)?,
            x.get::<_, i64>(7)?,
            x.get::<_, Option<String>>(8)?,
            x.get::<_, bool>(9)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (
            id,
            user_id,
            username,
            full_name,
            work_date,
            start_time,
            end_time,
            duration_seconds,
            notes,
            billable,
        ) = row?;
        let user_name = username
            .as_deref()
            .map(|n| display_name(n, full_name.as_deref()))
            .unwrap_or_default();
        out.push(TaskTimeEntry {
            id,
            user_id,
            user_name,
            work_date,
            start_time,
            end_time,
            duration_seconds,
            notes,
            billable,
        });
    }
    Ok(out)
}

pub fn detail(r: &Reader, user: &User, id: i64) -> Result<TaskDetail> {
    let today = r.today_for(user)?;
    let raw = require_raw(r, id)?;
    let access = access_for(r, user, &raw)?;
    if !access.view {
        return Err(Error::not_found("Task not found"));
    }
    let task = get(r, id, today)?;
    let columns = status_columns(r)?;
    let checklist = checklist_state(r, id)?;
    let blocked_by = blocked_by(r, &columns, id, task.project_id)?;
    let blocks = blocks(r, &columns, id, task.project_id)?;
    let siblings: Vec<SiblingTask> = {
        let mut q = r.prepare(
            "SELECT id, name FROM tasks WHERE project_id = ?1 AND id <> ?2 ORDER BY name ASC, id ASC",
        )?;
        q.query_map(params![task.project_id, id], |x| {
            Ok(SiblingTask {
                id: x.get(0)?,
                name: x.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?
    };
    Ok(TaskDetail {
        task,
        checklist,
        blocked_by,
        blocks,
        siblings,
        time_entries: task_time_entries(r, id)?,
        history: task_history(r, id)?,
        permissions: TaskPermissions {
            edit: access.edit,
            delete: access.delete,
            manage: access.manage,
            assign: access.assign,
        },
    })
}

pub fn export(
    r: &Reader,
    user: &User,
    filters: &TaskFilters,
    query: &ListQuery,
) -> Result<twb_core::table::Table> {
    use twb_core::table::{Cell, Column, Table};
    let tasks = all_matching(r, user, filters, query)?;
    let tz = r.zone_of(user)?;
    let mut table = Table::new(
        "Tasks",
        vec![
            Column::new("id", "ID"),
            Column::new("name", "Name"),
            Column::new("description", "Description"),
            Column::new("project", "Project"),
            Column::new("status", "Status"),
            Column::new("priority", "Priority"),
            Column::new("tags", "Tags"),
            Column::new("assigned_to", "Assigned To"),
            Column::new("created_by", "Created By"),
            Column::new("due_date", "Due Date"),
            Column::new("estimated_hours", "Estimated Hours"),
            Column::new("tracked_hours", "Tracked Hours"),
            Column::new("created_at", "Created At"),
            Column::new("updated_at", "Updated At"),
        ],
    );
    for task in &tasks {
        let stamp = |instant: Instant| instant.local(tz).format("%Y-%m-%d %H:%M:%S").to_string();
        let assigned = task
            .assignees
            .iter()
            .map(|a| a.display_name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        table.row(vec![
            Cell::from(task.id),
            Cell::from(task.name.clone()),
            Cell::from(task.description.clone().unwrap_or_default()),
            Cell::from(task.project_name.clone()),
            Cell::from(task.status.clone()),
            Cell::from(task.priority.clone()),
            Cell::from(task.tags.clone().unwrap_or_default()),
            Cell::from(assigned),
            Cell::from(task.creator.clone().unwrap_or_default()),
            Cell::from(task.due_date.map(|d| d.to_string()).unwrap_or_default()),
            match task.estimated_hours {
                Some(v) => Cell::from(v),
                None => Cell::Empty,
            },
            if task.total_hours.is_zero() {
                Cell::Empty
            } else {
                Cell::from(task.total_hours)
            },
            Cell::from(stamp(task.created_at)),
            Cell::from(stamp(task.updated_at)),
        ]);
    }
    Ok(table)
}

// ---------------------------------------------------------------------------
// Checklist
// ---------------------------------------------------------------------------

fn task_for_manage(r: &Reader, user: &User, task_id: i64) -> Result<RawTask> {
    let raw = require_raw(r, task_id)?;
    let access = access_for(r, user, &raw)?;
    if !access.view {
        return Err(Error::not_found("Task not found"));
    }
    if !access.manage {
        return Err(Error::forbidden());
    }
    Ok(raw)
}

fn checklist_item(r: &Reader, item_id: i64) -> Result<ChecklistItem> {
    r.query_row(
        "SELECT id, task_id, text, is_done, position, created_at, updated_at
         FROM task_checklist_items WHERE id = ?1",
        [item_id],
        |x| {
            Ok(ChecklistItem {
                id: x.get(0)?,
                task_id: x.get(1)?,
                text: x.get(2)?,
                is_done: x.get(3)?,
                position: x.get(4)?,
                created_at: x.get(5)?,
                updated_at: x.get(6)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Checklist item not found"))
}

pub fn checklist_add(
    tx: &Tx,
    user: &User,
    task_id: i64,
    text: &str,
) -> Result<(ChecklistItem, ChecklistState)> {
    task_for_manage(tx, user, task_id)?;
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::field("text", "Checklist item text is required"));
    }
    let text: String = text.chars().take(500).collect();
    let max_position: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position), -1) FROM task_checklist_items WHERE task_id = ?1",
        [task_id],
        |x| x.get(0),
    )?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO task_checklist_items (task_id, text, is_done, position, created_at, updated_at)
         VALUES (?1, ?2, 0, ?3, ?4, ?4)",
        params![task_id, text, max_position + 1, now],
    )?;
    let item = checklist_item(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("task_checklist_item", item.id, &item.text).after(&item))?;
    Ok((item.clone(), checklist_state(tx, task_id)?))
}

pub fn checklist_toggle(
    tx: &Tx,
    user: &User,
    item_id: i64,
) -> Result<(ChecklistItem, ChecklistState)> {
    let item = checklist_item(tx, item_id)?;
    task_for_manage(tx, user, item.task_id)?;
    let now = tx.now();
    tx.execute(
        "UPDATE task_checklist_items SET is_done = ?1, updated_at = ?2 WHERE id = ?3",
        params![!item.is_done, now, item_id],
    )?;
    let new = checklist_item(tx, item_id)?;
    tx.log(
        Change::updated("task_checklist_item", item_id, &new.text)
            .before(&item)
            .after(&new),
    )?;
    Ok((new.clone(), checklist_state(tx, item.task_id)?))
}

pub fn checklist_edit(
    tx: &Tx,
    user: &User,
    item_id: i64,
    text: &str,
) -> Result<(ChecklistItem, ChecklistState)> {
    let item = checklist_item(tx, item_id)?;
    task_for_manage(tx, user, item.task_id)?;
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::field("text", "Checklist item text is required"));
    }
    let text: String = text.chars().take(500).collect();
    let now = tx.now();
    tx.execute(
        "UPDATE task_checklist_items SET text = ?1, updated_at = ?2 WHERE id = ?3",
        params![text, now, item_id],
    )?;
    let new = checklist_item(tx, item_id)?;
    tx.log(
        Change::updated("task_checklist_item", item_id, &new.text)
            .before(&item)
            .after(&new),
    )?;
    Ok((new.clone(), checklist_state(tx, item.task_id)?))
}

pub fn checklist_delete(tx: &Tx, user: &User, item_id: i64) -> Result<ChecklistState> {
    let item = checklist_item(tx, item_id)?;
    task_for_manage(tx, user, item.task_id)?;
    tx.execute("DELETE FROM task_checklist_items WHERE id = ?1", [item_id])?;
    tx.log(Change::deleted("task_checklist_item", item_id, &item.text).before(&item))?;
    checklist_state(tx, item.task_id)
}

pub fn checklist_reorder(
    tx: &Tx,
    user: &User,
    task_id: i64,
    item_ids: &[i64],
) -> Result<ChecklistState> {
    task_for_manage(tx, user, task_id)?;
    let state = checklist_state(tx, task_id)?;
    let current: Vec<i64> = state.items.iter().map(|i| i.id).collect();
    let mut ordered: Vec<i64> = Vec::new();
    for id in item_ids {
        if current.contains(id) && !ordered.contains(id) {
            ordered.push(*id);
        }
    }
    for id in &current {
        if !ordered.contains(id) {
            ordered.push(*id);
        }
    }
    let mut q = tx.prepare_cached("UPDATE task_checklist_items SET position = ?1 WHERE id = ?2")?;
    for (position, id) in ordered.iter().enumerate() {
        q.execute(params![position as i64, id])?;
    }
    let after = checklist_state(tx, task_id)?;
    tx.log(
        Change::updated("task_checklist", task_id, "Checklist")
            .describe("Task checklist reordered")
            .before(&state)
            .after(&after),
    )?;
    Ok(after)
}

// ---------------------------------------------------------------------------
// Dependencies
// ---------------------------------------------------------------------------

fn would_create_cycle(r: &Reader, task_id: i64, depends_on_id: i64) -> Result<bool> {
    if task_id == depends_on_id {
        return Ok(true);
    }
    let mut visited: HashSet<i64> = HashSet::new();
    let mut stack = vec![depends_on_id];
    let mut q = r.prepare("SELECT depends_on_id FROM task_dependencies WHERE task_id = ?1")?;
    while let Some(current) = stack.pop() {
        if current == task_id {
            return Ok(true);
        }
        if !visited.insert(current) {
            continue;
        }
        let blockers: Vec<i64> = q
            .query_map([current], |x| x.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        stack.extend(blockers);
    }
    Ok(false)
}

pub fn dependency_add(
    tx: &Tx,
    user: &User,
    task_id: i64,
    depends_on_id: Option<i64>,
    dependency_type: &str,
) -> Result<Vec<Dependency>> {
    let raw = task_for_manage(tx, user, task_id)?;
    let depends_on_id = depends_on_id
        .ok_or_else(|| Error::field("depends_on_id", "Select a task this one depends on"))?;
    let blocker = find_raw(tx, depends_on_id)?.ok_or_else(|| {
        Error::field(
            "depends_on_id",
            "Dependency must be another task in the same project",
        )
    })?;
    if blocker.project_id != raw.project_id {
        return Err(Error::field(
            "depends_on_id",
            "Dependency must be another task in the same project",
        ));
    }
    if depends_on_id == task_id {
        return Err(Error::field(
            "depends_on_id",
            "A task cannot depend on itself",
        ));
    }
    let already: i64 = tx.query_row(
        "SELECT count(*) FROM task_dependencies WHERE task_id = ?1 AND depends_on_id = ?2",
        params![task_id, depends_on_id],
        |x| x.get(0),
    )?;
    if already > 0 {
        return Err(Error {
            code: "duplicate_dependency",
            ..Error::conflict("That dependency already exists")
        });
    }
    if would_create_cycle(tx, task_id, depends_on_id)? {
        return Err(Error::field(
            "depends_on_id",
            "That dependency would create a cycle",
        ));
    }
    let kind =
        DependencyType::parse(dependency_type.trim()).unwrap_or(DependencyType::FinishToStart);
    tx.execute(
        "INSERT INTO task_dependencies (task_id, depends_on_id, dependency_type, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![task_id, depends_on_id, kind, tx.now()],
    )?;
    let id = tx.last_insert_rowid();
    let added = json!({
        "id": id,
        "task_id": task_id,
        "depends_on_id": depends_on_id,
        "dependency_type": kind,
    });
    tx.log(
        Change::created(
            "task_dependency",
            id,
            format!("{} -> {}", raw.name, blocker.name),
        )
        .describe(format!("Added dependency on \"{}\"", blocker.name))
        .after(&added),
    )?;
    let columns = status_columns(tx)?;
    blocked_by(tx, &columns, task_id, raw.project_id)
}

pub fn dependency_delete(tx: &Tx, user: &User, task_id: i64, dep_id: i64) -> Result<()> {
    let raw = task_for_manage(tx, user, task_id)?;
    let found: Option<(i64, DependencyType)> = tx
        .query_row(
            "SELECT depends_on_id, dependency_type FROM task_dependencies WHERE id = ?1 AND task_id = ?2",
            params![dep_id, task_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let Some((depends_on_id, dependency_type)) = found else {
        return Err(Error::not_found("Dependency not found"));
    };
    let gone = json!({
        "id": dep_id,
        "task_id": task_id,
        "depends_on_id": depends_on_id,
        "dependency_type": dependency_type,
    });
    tx.execute("DELETE FROM task_dependencies WHERE id = ?1", [dep_id])?;
    tx.log(
        Change::deleted("task_dependency", dep_id, &raw.name)
            .describe(format!("Removed dependency {dep_id}"))
            .before(&gone),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Milestones
// ---------------------------------------------------------------------------

fn milestone_is_overdue(due_date: Option<Date>, status: MilestoneStatus, today: Date) -> bool {
    if status == MilestoneStatus::Completed {
        return false;
    }
    due_date.is_some_and(|d| today > d)
}

fn next_milestone_status(
    old: MilestoneStatus,
    total: i64,
    done: i64,
    is_overdue: bool,
) -> MilestoneStatus {
    if old == MilestoneStatus::Completed {
        return old;
    }
    if total > 0 && done == total {
        return MilestoneStatus::Completed;
    }
    if is_overdue {
        return MilestoneStatus::Missed;
    }
    if done > 0 || total > 0 {
        return MilestoneStatus::InProgress;
    }
    MilestoneStatus::Upcoming
}

struct MilestoneRow {
    id: i64,
    project_id: i64,
    name: String,
    description: Option<String>,
    due_date: Option<Date>,
    status: MilestoneStatus,
    created_by: Option<i64>,
    created_at: Instant,
    updated_at: Instant,
    task_count: i64,
    completed_task_count: i64,
}

fn milestone_rows(r: &Reader, where_sql: &str, id: Option<i64>) -> Result<Vec<MilestoneRow>> {
    let sql = format!(
        "SELECT m.id, m.project_id, m.name, m.description, m.due_date, m.status, m.created_by,
                m.created_at, m.updated_at,
                (SELECT count(*) FROM tasks t WHERE t.milestone_id = m.id)
         FROM milestones m WHERE {where_sql}
         ORDER BY (m.due_date IS NULL) ASC, m.due_date ASC, m.created_at ASC, m.id ASC"
    );
    let mut q = r.prepare(&sql)?;
    let map = |x: &Row| {
        Ok(MilestoneRow {
            id: x.get(0)?,
            project_id: x.get(1)?,
            name: x.get(2)?,
            description: x.get(3)?,
            due_date: x.get(4)?,
            status: x.get(5)?,
            created_by: x.get(6)?,
            created_at: x.get(7)?,
            updated_at: x.get(8)?,
            task_count: x.get(9)?,
            completed_task_count: 0,
        })
    };
    let mut rows: Vec<MilestoneRow> = match id {
        Some(id) => q.query_map([id], map)?.collect::<rusqlite::Result<_>>()?,
        None => q.query_map([], map)?.collect::<rusqlite::Result<_>>()?,
    };
    // A task counts as done when it reached its project's complete state (MONEY.md rule 6).
    let columns = status_columns(r)?;
    let mut statuses = r.prepare("SELECT status FROM tasks WHERE milestone_id = ?1")?;
    for row in &mut rows {
        let list: Vec<String> = statuses
            .query_map([row.id], |x| x.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        row.completed_task_count = list
            .iter()
            .filter(|status| rules::is_complete(&columns, row.project_id, status))
            .count() as i64;
    }
    Ok(rows)
}

fn to_milestone(row: MilestoneRow, today: Date) -> Milestone {
    let is_overdue = milestone_is_overdue(row.due_date, row.status, today);
    Milestone {
        id: row.id,
        project_id: row.project_id,
        name: row.name,
        description: row.description,
        due_date: row.due_date,
        status_display: rules::milestone_status_display(row.status).to_owned(),
        status: row.status,
        created_by: row.created_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
        progress_percentage: rules::whole_percent(row.completed_task_count, row.task_count),
        task_count: row.task_count,
        completed_task_count: row.completed_task_count,
        is_overdue,
    }
}

/// Lists the milestones of a project and brings their status up to date (as the old page did).
pub fn milestones(tx: &Tx, user: &User, project_id: i64) -> Result<MilestoneList> {
    let p = project(tx, project_id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    if !scope_allows_project(tx, user, project_id)? {
        return Err(Error::not_found("Project not found"));
    }
    let today = tx.today_for(user)?;
    let rows = milestone_rows(tx, "m.project_id = ?1", Some(project_id))?;
    let now = tx.now();
    let mut out = Vec::with_capacity(rows.len());
    for mut row in rows {
        let was_overdue = milestone_is_overdue(row.due_date, row.status, today);
        let next = next_milestone_status(
            row.status,
            row.task_count,
            row.completed_task_count,
            was_overdue,
        );
        if next != row.status {
            tx.execute(
                "UPDATE milestones SET status = ?1, updated_at = ?2 WHERE id = ?3",
                params![next, now, row.id],
            )?;
            tx.log(
                Change::updated("milestone", row.id, &row.name)
                    .describe(format!("Milestone status {} -> {}", row.status, next))
                    .before(&json!({"status": row.status, "updated_at": row.updated_at}))
                    .after(&json!({"status": next, "updated_at": now})),
            )?;
            row.status = next;
            row.updated_at = now;
        }
        out.push(to_milestone(row, today));
    }
    Ok(MilestoneList {
        can_edit: can_edit_project(user, &p),
        project: brief(&p),
        milestones: out,
    })
}

pub fn milestone_detail(r: &Reader, user: &User, id: i64) -> Result<MilestoneDetail> {
    let today = r.today_for(user)?;
    let row = milestone_rows(r, "m.id = ?1", Some(id))?
        .into_iter()
        .next()
        .ok_or_else(|| Error::not_found("Milestone not found"))?;
    let p = project(r, row.project_id)?.ok_or_else(|| Error::not_found("Milestone not found"))?;
    if !scope_allows_project(r, user, p.id)? {
        return Err(Error::not_found("Milestone not found"));
    }
    Ok(MilestoneDetail {
        milestone: to_milestone(row, today),
        can_edit: can_edit_project(user, &p),
        project: brief(&p),
    })
}

pub struct NewMilestone {
    pub name: String,
    pub description: Option<String>,
    pub due_date: Option<Date>,
    pub status: Option<String>,
}

pub fn create_milestone(
    tx: &Tx,
    user: &User,
    project_id: i64,
    input: NewMilestone,
) -> Result<Milestone> {
    let p = project(tx, project_id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    if !scope_allows_project(tx, user, project_id)? {
        return Err(Error::not_found("Project not found"));
    }
    if !can_edit_project(user, &p) {
        return Err(Error::forbidden());
    }
    let name = check_name(&input.name)?;
    let description = clean_description(input.description);
    let status = input
        .status
        .as_deref()
        .and_then(|s| MilestoneStatus::parse(s.trim()).ok())
        .unwrap_or(MilestoneStatus::Upcoming);
    let now = tx.now();
    tx.execute(
        "INSERT INTO milestones (project_id, name, description, due_date, status, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![project_id, name, description, input.due_date, status, user.id, now],
    )?;
    let id = tx.last_insert_rowid();
    let today = tx.today_for(user)?;
    let milestone = milestone_by_id(tx, id, today)?;
    tx.log(
        Change::created("milestone", id, &milestone.name)
            .describe(format!("Created milestone \"{}\"", milestone.name))
            .after(&milestone),
    )?;
    Ok(milestone)
}

fn milestone_by_id(r: &Reader, id: i64, today: Date) -> Result<Milestone> {
    let row = milestone_rows(r, "m.id = ?1", Some(id))?
        .into_iter()
        .next()
        .ok_or_else(|| Error::not_found("Milestone not found"))?;
    Ok(to_milestone(row, today))
}

pub struct MilestoneEdit {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub due_date: Option<Option<Date>>,
    pub status: Option<String>,
}

pub fn update_milestone(tx: &Tx, user: &User, id: i64, edit: MilestoneEdit) -> Result<Milestone> {
    let today = tx.today_for(user)?;
    let old = milestone_by_id(tx, id, today)?;
    let p = project(tx, old.project_id)?.ok_or_else(|| Error::not_found("Milestone not found"))?;
    if !scope_allows_project(tx, user, old.project_id)? {
        return Err(Error::not_found("Milestone not found"));
    }
    if !can_edit_project(user, &p) {
        return Err(Error::forbidden());
    }
    let name = match edit.name {
        Some(raw) => check_name(&raw)?,
        None => old.name.clone(),
    };
    let description = match edit.description {
        Some(value) => clean_description(value),
        None => old.description.clone(),
    };
    let due_date = match edit.due_date {
        Some(value) => value,
        None => old.due_date,
    };
    let status = match edit
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => MilestoneStatus::parse(text).unwrap_or(old.status),
        None => old.status,
    };
    let now = tx.now();
    tx.execute(
        "UPDATE milestones SET name = ?1, description = ?2, due_date = ?3, status = ?4, updated_at = ?5 WHERE id = ?6",
        params![name, description, due_date, status, now, id],
    )?;
    let milestone = milestone_by_id(tx, id, today)?;
    tx.log(
        Change::updated("milestone", id, &milestone.name)
            .describe(format!("Updated milestone \"{}\"", milestone.name))
            .before(&old)
            .after(&milestone),
    )?;
    Ok(milestone)
}

pub fn delete_milestone(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let today = tx.today_for(user)?;
    let old = milestone_by_id(tx, id, today)?;
    let p = project(tx, old.project_id)?.ok_or_else(|| Error::not_found("Milestone not found"))?;
    if !scope_allows_project(tx, user, old.project_id)? {
        return Err(Error::not_found("Milestone not found"));
    }
    if !can_edit_project(user, &p) {
        return Err(Error::forbidden());
    }
    tx.execute(
        "UPDATE tasks SET milestone_id = NULL WHERE milestone_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM milestones WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("milestone", id, &old.name)
            .describe(format!("Deleted milestone \"{}\"", old.name))
            .before(&old),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Deadlines and the daily job
// ---------------------------------------------------------------------------

pub fn upcoming_deadlines(r: &Reader, user: &User) -> Result<Vec<UpcomingDeadline>> {
    let today = r.today_for(user)?;
    let horizon = today.add_days(2);
    let mut w = Where::new();
    add_visibility(&mut w, r, user)?;
    w.bind("t.due_date >= ?", today.to_string());
    w.bind("t.due_date <= ?", horizon.to_string());
    let sql = format!(
        "SELECT t.id, t.name, t.project_id, p.name, t.due_date, t.priority, t.status
         FROM tasks t JOIN projects p ON p.id = t.project_id
         WHERE p.status = 'active' AND t.due_date IS NOT NULL
               AND t.status IN ('todo', 'in_progress', 'review') AND {}
         ORDER BY t.due_date ASC, {PRIORITY_WEIGHT} DESC, t.name ASC LIMIT 20",
        w.sql()
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(w.values.iter()), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, Option<String>>(3)?,
            x.get::<_, Date>(4)?,
            x.get::<_, String>(5)?,
            x.get::<_, String>(6)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (task_id, task_name, project_id, project_name, due_date, priority, status) = row?;
        out.push(UpcomingDeadline {
            task_id,
            task_name,
            project_id,
            project_name,
            due_date: format!("{due_date}T23:59:59Z"),
            priority,
            status,
        });
    }
    Ok(out)
}

/// The job `check_task_deadlines`: warns workflow rules about tasks due tomorrow. Safe to run twice:
/// one warning per task and person a day.
pub async fn deadline_check(app: App) -> Result<()> {
    let plan: Vec<(i64, i64)> = app
        .read(|r| {
            let today = r.today()?;
            let tomorrow = today.add_days(1);
            let mut q = r.prepare(
                "SELECT t.id, t.created_by FROM tasks t WHERE t.due_date = ?1 AND t.status NOT IN ('done', 'cancelled') ORDER BY t.id",
            )?;
            let tasks: Vec<(i64, i64)> = q
                .query_map([tomorrow], |x| Ok((x.get(0)?, x.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let day_start = format!("{today}T00:00:00Z");
            let mut out = Vec::new();
            for (task_id, created_by) in tasks {
                let mut a = r.prepare("SELECT user_id FROM task_assignees WHERE task_id = ?1 ORDER BY id")?;
                let assignees: Vec<i64> = a
                    .query_map([task_id], |x| x.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                let users = if assignees.is_empty() {
                    vec![created_by]
                } else {
                    assignees
                };
                for uid in users {
                    let seen: i64 = r.query_row(
                        "SELECT count(*) FROM core_events WHERE name = 'task.deadline_approaching'
                         AND json_extract(payload, '$.task_id') = ?1 AND json_extract(payload, '$.user_id') = ?2
                         AND created_at >= ?3",
                        params![task_id, uid, day_start],
                        |x| x.get(0),
                    )?;
                    if seen == 0 {
                        out.push((task_id, uid));
                    }
                }
            }
            Ok(out)
        })
        .await?;
    if plan.is_empty() {
        return Ok(());
    }
    let today = app.read(|r| r.today()).await?;
    app.write(move |tx| {
        for (task_id, uid) in plan {
            let task = get(tx, task_id, today)?;
            tx.event_for(
                "task.deadline_approaching",
                json!({
                    "id": task_id,
                    "user_id": uid,
                    "task_id": task_id,
                    "project_id": task.project_id,
                    "old_status": Value::Null,
                    "new_status": task.status,
                    "task": event_task(&task),
                }),
                &Audience::new().project(task.project_id),
            )?;
        }
        Ok(())
    })
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Options for the screens
// ---------------------------------------------------------------------------

pub fn options(r: &Reader, user: &User) -> Result<TaskOptions> {
    let track = user.time_project_ids(r)?;
    let project_scope = match &track {
        None => String::new(),
        Some(ids) if ids.is_empty() => " AND 0=1".to_owned(),
        Some(ids) => format!(" AND p.id IN ({})", join_ids(ids)),
    };
    let projects: Vec<ProjectOption> = {
        let mut q = r.prepare(&format!(
            "SELECT p.id, p.name, p.code, p.client_id, c.name, p.status, p.color, p.billable, p.created_by
             FROM projects p LEFT JOIN clients c ON c.id = p.client_id
             WHERE p.status = 'active'{project_scope}
             ORDER BY (p.last_used_at IS NULL) ASC, p.last_used_at DESC, p.name ASC, p.id ASC"
        ))?;
        let rows = q.query_map([], |x| {
            let name: String = x.get(1)?;
            let code: Option<String> = x.get(2)?;
            Ok((
                x.get::<_, i64>(0)?,
                name,
                code,
                x.get::<_, i64>(3)?,
                x.get::<_, Option<String>>(4)?,
                x.get::<_, String>(5)?,
                x.get::<_, Option<String>>(6)?,
                x.get::<_, bool>(7)?,
                x.get::<_, Option<i64>>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, code, client_id, client_name, status, color, billable, created_by) =
                row?;
            let info = ProjectInfo {
                id,
                name: name.clone(),
                code: rules::project_code(code.as_deref(), &name),
                client_id,
                client_name: client_name.clone(),
                status: status.clone(),
                color: color.clone(),
                billable,
                created_by,
            };
            out.push(ProjectOption {
                id,
                name,
                code: info.code.clone(),
                client_id,
                client_name,
                status,
                color,
                billable,
                created_by,
                can_edit_rates: user.see_prices() && can_edit_project(user, &info),
            });
        }
        out
    };
    let users: Vec<UserOption> = {
        let mut q = r.prepare(
            "SELECT id, username, full_name FROM users WHERE is_active = 1 ORDER BY username ASC, id ASC LIMIT 200",
        )?;
        let rows = q.query_map([], |x| {
            let username: String = x.get(1)?;
            let full_name: Option<String> = x.get(2)?;
            Ok(UserOption {
                id: x.get(0)?,
                display_name: display_name(&username, full_name.as_deref()),
                username,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let kanban_columns: Vec<KanbanColumnOption> = {
        let mut q = r.prepare(
            "SELECT project_id, \"key\", label, position, is_complete_state, wip_limit
             FROM kanban_columns WHERE is_active = 1 ORDER BY (project_id IS NOT NULL), project_id ASC, position ASC, id ASC",
        )?;
        let rows = q.query_map([], |x| {
            Ok(KanbanColumnOption {
                project_id: x.get(0)?,
                key: x.get(1)?,
                label: x.get(2)?,
                position: x.get(3)?,
                is_complete_state: x.get(4)?,
                wip_limit: x.get(5)?,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let milestones: Vec<MilestoneOption> = {
        let mut q = r.prepare(&format!(
            "SELECT m.id, m.project_id, m.name FROM milestones m JOIN projects p ON p.id = m.project_id
             WHERE p.status = 'active'{project_scope}
             ORDER BY m.project_id ASC, (m.due_date IS NULL) ASC, m.due_date ASC, m.name ASC, m.id ASC"
        ))?;
        let rows = q.query_map([], |x| {
            Ok(MilestoneOption {
                id: x.get(0)?,
                project_id: x.get(1)?,
                name: x.get(2)?,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let tags: Vec<String> = {
        let mut w = Where::new();
        add_visibility(&mut w, r, user)?;
        let mut q = r.prepare(&format!(
            "SELECT t.tags FROM tasks t WHERE t.tags IS NOT NULL AND t.tags <> '' AND {} LIMIT 5000",
            w.sql()
        ))?;
        let rows = q.query_map([], |x| x.get::<_, String>(0))?;
        let mut found: Vec<String> = Vec::new();
        for row in rows {
            for tag in rules::tag_list(Some(&row?)) {
                if !found.contains(&tag) {
                    found.push(tag);
                }
            }
        }
        found.sort_by_key(|t| t.to_lowercase());
        found.truncate(200);
        found
    };
    Ok(TaskOptions {
        projects,
        users,
        kanban_columns,
        milestones,
        tags,
        custom_fields: cf_definitions(r)?,
    })
}

// ---------------------------------------------------------------------------
// Bulk actions
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, TS)]
pub struct BulkResult {
    pub success: bool,
    pub updated: i64,
    pub skipped: i64,
    pub errors: Vec<String>,
    pub message: String,
    #[ts(optional)]
    pub entries_left: Option<i64>,
    #[ts(optional)]
    pub entries_moved: Option<i64>,
    #[ts(optional)]
    pub entries_stayed: Option<i64>,
}

pub struct BulkOutcome {
    pub updated: i64,
    pub skipped: i64,
    pub errors: Vec<String>,
    pub entries_left: Option<i64>,
    pub entries_moved: Option<i64>,
    pub entries_stayed: Option<i64>,
}

impl BulkOutcome {
    pub fn into_result(self, updated_message: String, skipped_message: String) -> BulkResult {
        let mut parts = Vec::new();
        if self.updated > 0 {
            parts.push(updated_message);
        }
        if self.skipped > 0 {
            parts.push(skipped_message);
        }
        BulkResult {
            success: true,
            updated: self.updated,
            skipped: self.skipped,
            errors: self.errors,
            message: parts.join(" "),
            entries_left: self.entries_left,
            entries_moved: self.entries_moved,
            entries_stayed: self.entries_stayed,
        }
    }
}

/// The task ids the person may change (old rules: admin or the creator, plus the edit permissions).
fn bulk_targets(r: &Reader, user: &User, ids: &[i64]) -> Result<Vec<(i64, RawTask, TaskAccess)>> {
    let mut out = Vec::new();
    for id in ids {
        if let Some(raw) = find_raw(r, *id)? {
            let access = access_for(r, user, &raw)?;
            if access.view {
                out.push((*id, raw, access));
            }
        }
    }
    Ok(out)
}

pub fn bulk_delete(tx: &Tx, user: &User, ids: &[i64]) -> Result<BulkOutcome> {
    let today = tx.today_for(user)?;
    let mut outcome = BulkOutcome {
        updated: 0,
        skipped: 0,
        errors: Vec::new(),
        entries_left: None,
        entries_moved: None,
        entries_stayed: None,
    };
    for (id, raw, access) in bulk_targets(tx, user, ids)? {
        if !access.delete {
            outcome.skipped += 1;
            outcome
                .errors
                .push(format!("'{}': No permission", raw.name));
            continue;
        }
        let entries: i64 = tx.query_row(
            "SELECT count(*) FROM time_entries WHERE task_id = ?1",
            [id],
            |x| x.get(0),
        )?;
        if entries > 0 {
            outcome.skipped += 1;
            outcome
                .errors
                .push(format!("'{}': Has {entries} time entries", raw.name));
            continue;
        }
        let comments: i64 = tx.query_row(
            "SELECT count(*) FROM comments WHERE task_id = ?1",
            [id],
            |x| x.get(0),
        )?;
        if comments > 0 {
            outcome.skipped += 1;
            outcome
                .errors
                .push(format!("'{}': Has {comments} comments", raw.name));
            continue;
        }
        let old_task = get(tx, id, today)?;
        match tx.execute("DELETE FROM tasks WHERE id = ?1", [id]) {
            Ok(_) => {}
            Err(rusqlite::Error::SqliteFailure(f, _))
                if f.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                outcome.skipped += 1;
                outcome
                    .errors
                    .push(format!("'{}': In use elsewhere", raw.name));
                continue;
            }
            Err(e) => return Err(e.into()),
        }
        tx.log(
            Change::deleted("task", id, &old_task.name)
                .describe(format!("Deleted task \"{}\"", old_task.name))
                .before(&old_task),
        )?;
        tx.event_for(
            "task.deleted",
            json!({"id": id, "task_id": id, "project_id": old_task.project_id, "user_id": user.id}),
            &Audience::new().project(old_task.project_id),
        )?;
        outcome.updated += 1;
    }
    Ok(outcome)
}

pub fn bulk_status(tx: &Tx, user: &User, ids: &[i64], status: &str) -> Result<BulkOutcome> {
    let status = status.trim();
    if status.is_empty() {
        return Err(Error::field("status", "Invalid status value"));
    }
    let today = tx.today_for(user)?;
    let columns = status_columns(tx)?;
    let now = tx.now();
    let mut outcome = BulkOutcome {
        updated: 0,
        skipped: 0,
        errors: Vec::new(),
        entries_left: None,
        entries_moved: None,
        entries_stayed: None,
    };
    for (id, raw, access) in bulk_targets(tx, user, ids)? {
        let valid = rules::valid_statuses(&columns, raw.project_id);
        if !valid.iter().any(|v| v == status) || (!access.manage && !access.edit) {
            outcome.skipped += 1;
            continue;
        }
        let old_task = get(tx, id, today)?;
        let plan = match plan_status_change(tx, &raw, raw.project_id, status, &columns, now) {
            Ok(plan) => plan,
            Err(e) => {
                outcome.skipped += 1;
                outcome
                    .errors
                    .push(format!("'{}': {}", old_task.name, e.message));
                continue;
            }
        };
        if !plan.changed {
            outcome.updated += 1;
            continue;
        }
        tx.execute(
            "UPDATE tasks SET status = ?1, started_at = ?2, completed_at = ?3, updated_at = ?4 WHERE id = ?5",
            params![plan.status, plan.started_at, plan.completed_at, now, id],
        )?;
        let task = get(tx, id, today)?;
        tx.log(
            Change::updated("task", id, &task.name)
                .describe(format!("Task moved from {} to {}", raw.status, status))
                .before(&old_task)
                .after(&task),
        )?;
        emit_status_events(tx, &columns, &task, &raw.status, user.id)?;
        outcome.updated += 1;
    }
    Ok(outcome)
}

pub fn bulk_priority(tx: &Tx, user: &User, ids: &[i64], priority: Priority) -> Result<BulkOutcome> {
    let today = tx.today_for(user)?;
    let now = tx.now();
    let mut outcome = BulkOutcome {
        updated: 0,
        skipped: 0,
        errors: Vec::new(),
        entries_left: None,
        entries_moved: None,
        entries_stayed: None,
    };
    for (id, raw, access) in bulk_targets(tx, user, ids)? {
        if !access.edit {
            outcome.skipped += 1;
            continue;
        }
        let old_task = get(tx, id, today)?;
        tx.execute(
            "UPDATE tasks SET priority = ?1, updated_at = ?2 WHERE id = ?3",
            params![priority.as_str(), now, id],
        )?;
        let task = get(tx, id, today)?;
        tx.log(
            Change::updated("task", id, &task.name)
                .describe(format!(
                    "Task priority updated to {}",
                    task.priority_display
                ))
                .before(&old_task)
                .after(&task),
        )?;
        tx.event_for(
        "task.updated",
        json!({"id": id, "task_id": id, "project_id": task.project_id, "user_id": user.id, "task": event_task(&task)}),
        &Audience::new().project(task.project_id),
        )?;
        let _ = raw;
        outcome.updated += 1;
    }
    Ok(outcome)
}

pub fn bulk_due_date(tx: &Tx, user: &User, ids: &[i64], due_date: Date) -> Result<BulkOutcome> {
    let today = tx.today_for(user)?;
    let now = tx.now();
    let mut outcome = BulkOutcome {
        updated: 0,
        skipped: 0,
        errors: Vec::new(),
        entries_left: None,
        entries_moved: None,
        entries_stayed: None,
    };
    for (id, _raw, access) in bulk_targets(tx, user, ids)? {
        if !access.edit {
            outcome.skipped += 1;
            continue;
        }
        let old_task = get(tx, id, today)?;
        tx.execute(
            "UPDATE tasks SET due_date = ?1, updated_at = ?2 WHERE id = ?3",
            params![due_date, now, id],
        )?;
        let task = get(tx, id, today)?;
        tx.log(
            Change::updated("task", id, &task.name)
                .describe(format!("Task due date set to {due_date}"))
                .before(&old_task)
                .after(&task),
        )?;
        tx.event_for(
        "task.updated",
        json!({"id": id, "task_id": id, "project_id": task.project_id, "user_id": user.id, "task": event_task(&task)}),
        &Audience::new().project(task.project_id),
        )?;
        outcome.updated += 1;
    }
    Ok(outcome)
}

pub fn bulk_assign(tx: &Tx, user: &User, ids: &[i64], assignee_ids: &[i64]) -> Result<BulkOutcome> {
    if assignee_ids.is_empty() {
        return Err(Error::field(
            "assignee_ids",
            "No user selected for assignment",
        ));
    }
    let assignee_ids = normalize_ids(assignee_ids);
    check_users_exist(tx, &assignee_ids)?;
    let today = tx.today_for(user)?;
    let now = tx.now();
    let mut outcome = BulkOutcome {
        updated: 0,
        skipped: 0,
        errors: Vec::new(),
        entries_left: None,
        entries_moved: None,
        entries_stayed: None,
    };
    for (id, _raw, access) in bulk_targets(tx, user, ids)? {
        if !access.assign {
            outcome.skipped += 1;
            continue;
        }
        let old_task = get(tx, id, today)?;
        let diff = apply_assignees(tx, id, &assignee_ids, now)?;
        if !diff.changed {
            outcome.updated += 1;
            continue;
        }
        tx.execute(
            "UPDATE tasks SET updated_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        let task = get(tx, id, today)?;
        tx.log(
            Change::updated("task", id, &task.name)
                .describe("Task assignees changed")
                .before(&old_task)
                .after(&task),
        )?;
        tx.event_for(
            "task.assigned",
            json!({
                "id": id,
                "task_id": id,
                "project_id": task.project_id,
                "user_id": user.id,
                "assignee_ids": task.assignee_ids,
                "task": event_task(&task),
            }),
            &Audience::new().project(task.project_id),
        )?;
        notify_assigned(tx, &task, user, &diff.added)?;
        outcome.updated += 1;
    }
    Ok(outcome)
}

pub fn bulk_move_project(
    tx: &Tx,
    user: &User,
    ids: &[i64],
    project_id: i64,
) -> Result<BulkOutcome> {
    let new_project = project(tx, project_id)?
        .filter(|p| p.status == "active")
        .ok_or_else(|| Error::field("project_id", "Invalid project selected"))?;
    if !may_track(tx, user, project_id)? {
        return Err(Error::field(
            "project_id",
            "You do not have access to the selected project",
        ));
    }
    let today = tx.today_for(user)?;
    let now = tx.now();
    let mut outcome = BulkOutcome {
        updated: 0,
        skipped: 0,
        errors: Vec::new(),
        entries_left: None,
        entries_moved: None,
        entries_stayed: None,
    };
    let mut left = 0i64;
    let mut moved_hours = 0i64;
    for (id, raw, access) in bulk_targets(tx, user, ids)? {
        if !access.edit {
            outcome.skipped += 1;
            continue;
        }
        if raw.project_id == project_id {
            outcome.updated += 1;
            continue;
        }
        if !user.is_admin && has_other_users_time(tx, id, user.id)? {
            outcome.skipped += 1;
            continue;
        }
        let old_task = get(tx, id, today)?;
        let milestone_id = match raw.milestone_id {
            Some(m) if !milestone_in_project(tx, m, project_id)? => None,
            other => other,
        };
        tx.execute(
            "UPDATE tasks SET project_id = ?1, milestone_id = ?2, updated_at = ?3 WHERE id = ?4",
            params![project_id, milestone_id, now, id],
        )?;
        let moved = twb_time::store::move_task_hours(tx, id, project_id)?;
        moved_hours += moved.moved;
        left += moved.stayed;
        let task = get(tx, id, today)?;
        tx.log(
            Change::updated("task", id, &task.name)
                .describe(format!(
                    "Project changed from {} to {}",
                    raw.project_id, project_id
                ))
                .before(&old_task)
                .after(&task),
        )?;
        tx.event_for(
            "task.updated",
            json!({
                "id": id,
                "task_id": id,
                "project_id": project_id,
                "old_project_id": raw.project_id,
                "new_project_id": project_id,
                "user_id": user.id,
                "task": event_task(&task),
            }),
            &Audience::new().project(project_id),
        )?;
        outcome.updated += 1;
    }
    let _ = new_project;
    outcome.entries_left = Some(left);
    outcome.entries_moved = Some(moved_hours);
    outcome.entries_stayed = Some(left);
    Ok(outcome)
}

/// The status keys the Kanban columns use, as a map for the summary tiles.
pub fn status_counts(columns: &[StatusColumn], items: &[Task]) -> BTreeMap<String, i64> {
    let keys = rules::status_choices(columns, None);
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    for (key, _) in keys {
        counts.insert(key, 0);
    }
    for task in items {
        *counts.entry(task.status.clone()).or_insert(0) += 1;
    }
    counts
}

/// A project of the old inline task door: active and reachable by the person.
pub fn project_for_task(r: &Reader, user: &User, project_id: i64) -> Result<ProjectInfo> {
    let p =
        project(r, project_id)?.ok_or_else(|| Error::not_found("Project not found or inactive"))?;
    if p.status != "active" {
        return Err(Error::not_found("Project not found or inactive"));
    }
    if !may_track(r, user, project_id)? {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have access to this project",
        ));
    }
    Ok(p)
}

/// Whether a project exists and is active.
pub fn project_is_active(r: &Reader, project_id: i64) -> Result<bool> {
    Ok(project(r, project_id)?.is_some_and(|p| p.status == "active"))
}

/// Tasks of a project for the old project task picker (all statuses, by name).
pub fn project_tasks(
    r: &Reader,
    user: &User,
    project_id: i64,
    status: Option<&str>,
    active_only: bool,
) -> Result<Vec<SimpleTask>> {
    project_for_task(r, user, project_id)?;
    let mut w = Where::new();
    w.bind("t.project_id = ?", project_id);
    if let Some(status) = status.map(str::trim).filter(|s| !s.is_empty()) {
        w.bind("t.status = ?", status.to_owned());
    } else if active_only {
        w.push("t.status NOT IN ('done', 'cancelled')");
    }
    let order = if active_only {
        format!("ORDER BY {PRIORITY_WEIGHT} DESC, t.name ASC")
    } else {
        "ORDER BY t.name ASC".to_owned()
    };
    let sql = format!(
        "SELECT t.id, t.name, t.description, t.status, t.priority FROM tasks t WHERE {} {order}",
        w.sql()
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(w.values.iter()), |x| {
        Ok(SimpleTask {
            id: x.get(0)?,
            name: x.get(1)?,
            description: x.get(2)?,
            status: x.get(3)?,
            priority: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SimpleTask {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
}

/// Fields a project template gives a task (the old insert in the template area).
pub struct TemplateTask {
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub priority: Priority,
    pub estimated_hours: Option<Dec4>,
    pub created_by: Option<i64>,
}

/// A task made from a project template: the old insert with no activity log and no event.
pub fn create_from_template(tx: &Tx, task: TemplateTask) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO tasks (project_id, name, description, status, priority, estimated_hours, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'todo', ?4, ?5, ?6, ?7, ?7)",
        params![
            task.project_id,
            task.name,
            task.description,
            task.priority,
            task.estimated_hours,
            task.created_by,
            now,
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Fields an import gives a task (the Harvest move).
pub struct ImportTask {
    pub project_id: i64,
    pub name: String,
    pub status: String,
    pub hourly_rate: Option<Dec4>,
    pub created_by: i64,
    pub label: String,
}

/// Import mode: makes a task with the given fields and logs it (`Loaded from Harvest`).
/// No events, no notices, no status change.
pub fn import_task(tx: &Tx, new: ImportTask) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO tasks (project_id, name, status, hourly_rate, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![
            new.project_id,
            new.name,
            new.status,
            new.hourly_rate,
            new.created_by,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("task", id, &new.label)
            .describe("Loaded from Harvest")
            .after(&json!({"project_id": new.project_id})),
    )?;
    Ok(id)
}
