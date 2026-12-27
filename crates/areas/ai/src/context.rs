//! The context the AI helper sends with a question: who asks, recent time entries, the running
//! timer, assigned tasks, the projects involved and the deterministic suggestions.
//! The old program: `LLMService.build_context` and `context_preview_from_context`.

use std::collections::BTreeSet;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params, params_from_iter};
use twb_core::{Date, Dec4, Instant, Reader, Result, User};

use crate::suggest;

#[derive(Debug, Clone, Serialize, TS)]
pub struct ContextUser {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ContextSummary {
    pub recent_entry_count: i64,
    pub recent_total_hours: Dec4,
    pub open_task_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ContextEntry {
    pub id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_hours: Dec4,
    pub notes: String,
    pub tags: Vec<String>,
    pub billable: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ContextTask {
    pub id: i64,
    pub name: String,
    pub project_id: i64,
    pub project_name: Option<String>,
    pub status: String,
    pub priority: String,
    pub due_date: Option<Date>,
    pub estimated_hours: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ContextProject {
    pub id: i64,
    pub name: String,
    pub client: String,
    pub status: String,
    pub estimated_hours: Option<Dec4>,
    pub actual_hours: Dec4,
    pub budget_amount: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Context {
    pub user: ContextUser,
    pub generated_at: Instant,
    pub summary: ContextSummary,
    pub active_timer: Option<ContextEntry>,
    pub recent_entries: Vec<ContextEntry>,
    pub assigned_tasks: Vec<ContextTask>,
    pub projects: Vec<ContextProject>,
    pub deterministic_suggestions: Vec<suggest::Suggestion>,
}

/// What the AI screen shows as "Context included": eight of each list.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ContextPreview {
    pub summary: ContextSummary,
    pub active_timer: Option<ContextEntry>,
    pub recent_entries: Vec<ContextEntry>,
    pub assigned_tasks: Vec<ContextTask>,
    pub projects: Vec<ContextProject>,
}

fn tag_list(tags: Option<&str>) -> Vec<String> {
    tags.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

fn hours(seconds: i64) -> Dec4 {
    Dec4::hours_from_seconds(seconds)
        .map(|h| h.round_to(2).unwrap_or(Dec4::ZERO))
        .unwrap_or(Dec4::ZERO)
}

const ENTRY_COLUMNS: &str = "SELECT t.id, t.project_id, p.name, t.task_id, k.name, t.start_time, t.end_time,
        t.duration_seconds, t.notes, t.tags, t.billable
 FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id LEFT JOIN tasks k ON k.id = t.task_id";

fn read_entry(row: &twb_core::rusqlite::Row<'_>) -> twb_core::rusqlite::Result<ContextEntry> {
    let start: Instant = row.get(5)?;
    let end: Option<Instant> = row.get(6)?;
    let seconds: Option<i64> = row.get(7)?;
    let tags: Option<String> = row.get(9)?;
    Ok(ContextEntry {
        id: row.get(0)?,
        project_id: row.get(1)?,
        project_name: row.get(2)?,
        task_id: row.get(3)?,
        task_name: row.get(4)?,
        start_time: start,
        end_time: end,
        duration_hours: hours(seconds.unwrap_or(0)),
        notes: row.get::<_, Option<String>>(8)?.unwrap_or_default(),
        tags: tag_list(tags.as_deref()),
        billable: row.get(10)?,
        active: end.is_none(),
    })
}

/// One time entry as the context and the confirmed actions show it.
pub fn entry_view(entry: &twb_time::store::Entry) -> ContextEntry {
    ContextEntry {
        id: entry.id,
        project_id: entry.project_id,
        project_name: entry.project_name.clone(),
        task_id: entry.task_id,
        task_name: entry.task.clone(),
        start_time: entry.start_time,
        end_time: entry.end_time,
        duration_hours: entry.duration_hours,
        notes: entry.notes.clone().unwrap_or_default(),
        tags: entry.tag_list.clone(),
        billable: entry.billable,
        active: entry.end_time.is_none(),
    }
}

/// `build_context`. `limit` empty: the office context limit.
pub fn build(r: &Reader, user: &User, limit: Option<i64>, context_limit: i64) -> Result<Context> {
    let configured = if context_limit <= 0 {
        40
    } else {
        context_limit
    };
    let limit = limit.unwrap_or(configured).clamp(5, 100);

    let mut q = r.prepare(&format!(
        "{ENTRY_COLUMNS} WHERE t.user_id = ?1 ORDER BY t.start_time DESC LIMIT ?2"
    ))?;
    let recent_entries: Vec<ContextEntry> = q
        .query_map(params![user.id, limit], read_entry)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let active_timer = match recent_entries.iter().find(|e| e.end_time.is_none()) {
        Some(entry) => Some(entry.clone()),
        None => {
            let mut active = r.prepare(&format!(
                "{ENTRY_COLUMNS} WHERE t.user_id = ?1 AND t.end_time IS NULL ORDER BY t.id ASC LIMIT 1"
            ))?;
            active.query_row([user.id], read_entry).optional()?
        }
    };

    let mut tq = r.prepare(
        "SELECT t.id, t.name, t.project_id, p.name, t.status, t.priority, t.due_date, t.estimated_hours
         FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id AND ta.user_id = ?1
         LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.status IN ('todo', 'in_progress', 'review')
         ORDER BY (t.due_date IS NULL) ASC, t.due_date ASC, t.updated_at DESC LIMIT 20",
    )?;
    let assigned_tasks: Vec<ContextTask> = tq
        .query_map([user.id], |row| {
            Ok(ContextTask {
                id: row.get(0)?,
                name: row.get(1)?,
                project_id: row.get(2)?,
                project_name: row.get(3)?,
                status: row.get(4)?,
                priority: row.get(5)?,
                due_date: row.get(6)?,
                estimated_hours: row.get(7)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;

    let mut project_ids = BTreeSet::new();
    for entry in &recent_entries {
        if let Some(id) = entry.project_id {
            project_ids.insert(id);
        }
    }
    for task in &assigned_tasks {
        project_ids.insert(task.project_id);
    }
    let mut projects = Vec::new();
    if !project_ids.is_empty() {
        let ids: Vec<i64> = project_ids.into_iter().collect();
        let marks = vec!["?"; ids.len()].join(",");
        let sql = format!(
            "SELECT p.id, p.name, c.name, p.status, p.estimated_hours,
                    (SELECT coalesce(sum(e.duration_seconds), 0) FROM time_entries e
                      WHERE e.project_id = p.id AND e.end_time IS NOT NULL),
                    p.budget_amount
             FROM projects p LEFT JOIN clients c ON c.id = p.client_id
             WHERE p.id IN ({marks}) ORDER BY p.id LIMIT 30"
        );
        let mut pq = r.prepare(&sql)?;
        projects = pq
            .query_map(params_from_iter(ids.iter()), |row| {
                let seconds: i64 = row.get(5)?;
                Ok(ContextProject {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    client: row
                        .get::<_, Option<String>>(2)?
                        .unwrap_or_else(|| "Unknown Client".to_owned()),
                    status: row.get(3)?,
                    estimated_hours: row.get(4)?,
                    actual_hours: hours(seconds),
                    budget_amount: if user.see_prices() { row.get(6)? } else { None },
                })
            })?
            .collect::<twb_core::rusqlite::Result<_>>()?;
    }

    // The summary counts the finished entries of the same recent list.
    let total_seconds: i64 = r.query_row(
        "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t
         WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.id IN (
           SELECT id FROM time_entries WHERE user_id = ?1 ORDER BY start_time DESC LIMIT ?2)",
        params![user.id, limit],
        |row| row.get(0),
    )?;

    let deterministic_suggestions = suggest::get_time_entry_suggestions(r, user.id, 5)?;
    Ok(Context {
        user: ContextUser {
            id: user.id,
            username: user.username.clone(),
            is_admin: user.is_admin,
        },
        generated_at: r.now(),
        summary: ContextSummary {
            recent_entry_count: recent_entries.len() as i64,
            recent_total_hours: hours(total_seconds),
            open_task_count: assigned_tasks.len() as i64,
        },
        active_timer,
        recent_entries,
        assigned_tasks,
        projects,
        deterministic_suggestions,
    })
}

pub fn preview(context: &Context) -> ContextPreview {
    ContextPreview {
        summary: context.summary.clone(),
        active_timer: context.active_timer.clone(),
        recent_entries: context.recent_entries.iter().take(8).cloned().collect(),
        assigned_tasks: context.assigned_tasks.iter().take(8).cloned().collect(),
        projects: context.projects.iter().take(8).cloned().collect(),
    }
}
