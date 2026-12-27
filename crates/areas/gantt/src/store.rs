//! Builds the rows of the Gantt chart, as `GanttService.get_gantt_data`.
//! Projects, tasks and task_dependencies are read with SQL; this area writes no table.

use std::collections::HashMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::time::zone;
use twb_core::{Date, Instant, Reader, Result, User};

#[derive(Debug, Clone, Serialize, TS)]
pub struct GanttItem {
    pub id: String,
    pub name: String,
    pub start: Date,
    pub end: Date,
    pub progress: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub project_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub dependencies: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub color: String,
}

#[derive(Debug, Serialize, TS)]
pub struct GanttData {
    pub data: Vec<GanttItem>,
    pub start_date: Date,
    pub end_date: Date,
}

const DAY: i64 = 86_400;

fn midnight(d: Date) -> Result<Instant> {
    Instant::parse(&format!("{d}T00:00:00Z"))
}

fn hex_color(raw: &str) -> Option<String> {
    let stripped = raw.trim().trim_start_matches('#');
    if stripped.len() == 6 && stripped.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(stripped.to_owned())
    } else {
        None
    }
}

fn project_progress(tasks: &[TaskRow]) -> i64 {
    if tasks.is_empty() {
        return 0;
    }
    let done = tasks.iter().filter(|t| t.status == "done").count() as i64;
    done * 100 / tasks.len() as i64
}

fn task_progress(status: &str) -> i64 {
    match status {
        "done" => 100,
        "in_progress" => 50,
        "review" => 75,
        _ => 0,
    }
}

struct TaskRow {
    id: i64,
    name: String,
    status: String,
    color: Option<String>,
    due_date: Option<Date>,
    created_at: Option<Instant>,
}

struct ProjectRow {
    id: i64,
    name: String,
    color: Option<String>,
    created_at: Option<Instant>,
}

pub fn gantt_data(
    r: &Reader,
    user: &User,
    project_id: Option<i64>,
    start: Date,
    end: Date,
) -> Result<GanttData> {
    let utc = zone("UTC")?;
    let start_dt = midnight(start)?;
    let end_dt = midnight(end)?;
    let scope = user.scope(r)?;

    let mut clauses: Vec<String> = vec!["p.status = 'active'".to_owned()];
    if let Some(pid) = project_id {
        clauses.push(format!("p.id = {pid}"));
    }
    match &scope.projects {
        None => {}
        Some(_)
            if user.can_any(&["view_projects", "view_all_projects"])
                || (user.client_portal_enabled && user.client_id.is_some())
                || user.roles.iter().any(|r| r == "subcontractor") =>
        {
            clauses.push(scope.projects("p.id"));
        }
        Some(_) => {
            // A person who may only see own projects also sees the projects of their logged time.
            clauses.push(format!(
                "({} OR p.created_by = {} OR p.id IN (SELECT DISTINCT project_id FROM time_entries WHERE user_id = {} AND project_id IS NOT NULL))",
                scope.projects("p.id"),
                user.id,
                user.id
            ));
        }
    }
    let sql = format!(
        "SELECT p.id, p.name, p.color, p.created_at FROM projects p WHERE {} ORDER BY p.id",
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let projects: Vec<ProjectRow> = q
        .query_map([], |row| {
            Ok(ProjectRow {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);

    let mut gantt: Vec<GanttItem> = Vec::new();
    for project in projects {
        let mut q = r.prepare(
            "SELECT id, name, status, color, due_date, created_at FROM tasks WHERE project_id = ?1 ORDER BY id",
        )?;
        let tasks: Vec<TaskRow> = q
            .query_map([project.id], |row| {
                Ok(TaskRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    status: row.get(2)?,
                    color: row.get(3)?,
                    due_date: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        drop(q);

        let mut deps: HashMap<i64, Vec<String>> = HashMap::new();
        if !tasks.is_empty() {
            let ids = tasks
                .iter()
                .map(|t| t.id.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let mut q = r.prepare(&format!(
                "SELECT task_id, depends_on_id FROM task_dependencies WHERE task_id IN ({ids}) ORDER BY id"
            ))?;
            let rows = q.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
            for row in rows {
                let (task_id, depends_on) = row?;
                deps.entry(task_id)
                    .or_default()
                    .push(format!("task-{depends_on}"));
            }
        }

        let (mut project_start, mut project_end) = if tasks.is_empty() {
            let created = project.created_at.unwrap_or_else(Instant::now);
            (created, created.add_seconds(30 * DAY))
        } else {
            let mut dates: Vec<Instant> = Vec::new();
            for task in &tasks {
                if let Some(due) = task.due_date {
                    dates.push(midnight(due)?);
                }
                if let Some(created) = task.created_at {
                    dates.push(created);
                }
            }
            if !dates.is_empty() {
                let min = dates.iter().min().copied().unwrap_or_else(Instant::now);
                let max = dates.iter().max().copied().unwrap_or_else(Instant::now);
                (min, max.add_seconds(7 * DAY))
            } else {
                let created = project.created_at.unwrap_or_else(Instant::now);
                (created, created.add_seconds(30 * DAY))
            }
        };
        if project_start < start_dt {
            project_start = start_dt;
        }
        if project_end > end_dt {
            project_end = end_dt;
        }
        let proj_color = match hex_color(project.color.as_deref().unwrap_or("#4F46E5")) {
            Some(raw) => raw,
            None => "3b82f6".to_owned(),
        };
        gantt.push(GanttItem {
            id: format!("project-{}", project.id),
            name: project.name.clone(),
            start: project_start.date_in(utc),
            end: project_end.date_in(utc),
            progress: project_progress(&tasks),
            kind: "project".to_owned(),
            project_id: project.id,
            task_id: None,
            parent: None,
            dependencies: Vec::new(),
            status: None,
            color: proj_color.clone(),
        });

        for task in &tasks {
            let (mut task_start, mut task_end) = match task.due_date {
                Some(due) => {
                    let task_end = midnight(due)?;
                    (task_end.add_seconds(-7 * DAY), task_end)
                }
                None => {
                    let task_start = task.created_at.unwrap_or(project_start);
                    (task_start, task_start.add_seconds(7 * DAY))
                }
            };
            if task_start < start_dt {
                task_start = start_dt;
            }
            if task_end > end_dt {
                task_end = end_dt;
            }
            let task_color = match task.color.as_deref().and_then(hex_color) {
                Some(raw) => raw.to_ascii_lowercase(),
                None => proj_color.clone(),
            };
            gantt.push(GanttItem {
                id: format!("task-{}", task.id),
                name: task.name.clone(),
                start: task_start.date_in(utc),
                end: task_end.date_in(utc),
                progress: task_progress(&task.status),
                kind: "task".to_owned(),
                project_id: project.id,
                task_id: Some(task.id),
                parent: Some(format!("project-{}", project.id)),
                dependencies: deps.remove(&task.id).unwrap_or_default(),
                status: Some(task.status.clone()),
                color: task_color,
            });
        }
    }

    Ok(GanttData {
        data: gantt,
        start_date: start,
        end_date: end,
    })
}
