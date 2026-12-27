//! The team schedule: the weekly task schedule of the old program (`api_v1_resource_scheduling.py`,
//! `resource_scheduling.py`) and the planning assignments of the team board (line 90).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Date, Dec4, Error, Reader, Result, Tx, User};

use crate::rules;
use crate::utilization::PersonChoice;

fn display_name(full_name: Option<&str>, username: &str) -> String {
    match full_name.map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => username.to_owned(),
    }
}

fn daily_cap(override_hours: Option<Dec4>, standard: Dec4) -> Dec4 {
    if let Some(value) = override_hours
        && value > Dec4::ZERO
    {
        return value;
    }
    if standard > Dec4::ZERO {
        standard
    } else {
        Dec4::from_int(8).unwrap_or(Dec4::ZERO)
    }
}

// ---------------------------------------------------------------------------
// The old weekly schedule of tasks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ScheduleCell {
    pub date: Date,
    pub task_ids: Vec<i64>,
    pub planned_hours: Dec4,
    pub actual_hours: Dec4,
    pub capacity: Dec4,
    pub over_capacity: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ScheduleLane {
    pub user_id: i64,
    pub username: String,
    pub cells: Vec<ScheduleCell>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ScheduleAllocation {
    pub user_id: i64,
    pub task_id: i64,
    pub project_id: i64,
    pub date: Date,
    pub planned_hours: Dec4,
    pub task_name: String,
}

/// The reply of `GET /api/v1/resource-scheduling`.
#[derive(Debug, Serialize, TS)]
pub struct SchedulePayload {
    pub week_start: Date,
    pub days: Vec<Date>,
    pub lanes: Vec<ScheduleLane>,
    pub allocations: Vec<ScheduleAllocation>,
}

struct TaskLite {
    id: i64,
    project_id: i64,
    name: String,
    estimated_hours: Dec4,
}

struct PersonRow {
    id: i64,
    username: String,
    standard: Dec4,
    cap_override: Option<Dec4>,
}

/// `_build_schedule`: tasks due in the week of each person, and the hours they logged.
pub fn build_schedule(
    r: &Reader,
    viewer: &User,
    week_of: Date,
    user_ids: Option<&[i64]>,
) -> Result<SchedulePayload> {
    let start = week_of.week_start(1);
    let days: Vec<Date> = (0..7).map(|i| start.add_days(i)).collect();
    let end = days[6];
    let can_view_all = crate::utilization::can_view_all(viewer);

    let mut values: Vec<Sql> = Vec::new();
    let filter = if !can_view_all {
        values.push(Sql::Integer(viewer.id));
        " AND id = ?".to_owned()
    } else if let Some(ids) = user_ids.filter(|ids| !ids.is_empty()) {
        values.extend(ids.iter().map(|id| Sql::Integer(*id)));
        format!(" AND id IN ({})", vec!["?"; ids.len()].join(","))
    } else {
        String::new()
    };
    let mut q = r.prepare(&format!(
        "SELECT id, username, standard_hours_per_day, daily_hour_limit_override FROM users
         WHERE is_active = 1{filter} ORDER BY username"
    ))?;
    let users = q
        .query_map(params_from_iter(values.iter()), |row| {
            Ok(PersonRow {
                id: row.get(0)?,
                username: row.get(1)?,
                standard: row.get(2)?,
                cap_override: row.get(3)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;

    let mut tasks_by_user_day: BTreeMap<(i64, Date), Vec<TaskLite>> = BTreeMap::new();
    if !users.is_empty() {
        let mut ids: Vec<Sql> = users.iter().map(|u| Sql::Integer(u.id)).collect();
        let mut tq = r.prepare(&format!(
            "SELECT t.id, t.project_id, t.name, t.estimated_hours, t.due_date, ta.user_id
             FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id
             WHERE ta.user_id IN ({}) AND t.due_date >= ? AND t.due_date <= ?
             ORDER BY t.due_date, t.id, ta.user_id",
            vec!["?"; ids.len()].join(",")
        ))?;
        ids.push(Sql::Text(start.to_string()));
        ids.push(Sql::Text(end.to_string()));
        let rows = tq
            .query_map(params_from_iter(ids.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<Dec4>>(3)?,
                    row.get::<_, Option<Date>>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        for (id, project_id, name, estimated_hours, due_date, user_id) in rows {
            if let Some(day) = due_date {
                tasks_by_user_day
                    .entry((user_id, day))
                    .or_default()
                    .push(TaskLite {
                        id,
                        project_id,
                        name,
                        estimated_hours: estimated_hours.unwrap_or(Dec4::ZERO),
                    });
            }
        }
    }

    let mut actuals: BTreeMap<(i64, Date), i64> = BTreeMap::new();
    if !users.is_empty() {
        let mut ids: Vec<Sql> = users.iter().map(|u| Sql::Integer(u.id)).collect();
        let mut aq = r.prepare(&format!(
            "SELECT user_id, work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE user_id IN ({}) AND end_time IS NOT NULL AND work_date >= ? AND work_date <= ?
             GROUP BY user_id, work_date",
            vec!["?"; ids.len()].join(",")
        ))?;
        ids.push(Sql::Text(start.to_string()));
        ids.push(Sql::Text(end.to_string()));
        let rows = aq
            .query_map(params_from_iter(ids.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Date>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        for (user_id, day, seconds) in rows {
            actuals.insert((user_id, day), seconds);
        }
    }

    let mut lanes = Vec::with_capacity(users.len());
    let mut allocations = Vec::new();
    for user in &users {
        let cap = daily_cap(user.cap_override, user.standard);
        let mut cells = Vec::with_capacity(7);
        for day in &days {
            let day_tasks = tasks_by_user_day
                .get(&(user.id, *day))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let planned = Dec4::sum(day_tasks.iter().map(|t| t.estimated_hours))?;
            let actual_seconds = actuals.get(&(user.id, *day)).copied().unwrap_or(0);
            let actual_hours = rules::hours_of(actual_seconds)?;
            for task in day_tasks {
                allocations.push(ScheduleAllocation {
                    user_id: user.id,
                    task_id: task.id,
                    project_id: task.project_id,
                    date: *day,
                    planned_hours: task.estimated_hours,
                    task_name: task.name.clone(),
                });
            }
            cells.push(ScheduleCell {
                date: *day,
                task_ids: day_tasks.iter().map(|t| t.id).collect(),
                planned_hours: planned,
                actual_hours,
                capacity: cap,
                over_capacity: planned > cap,
            });
        }
        lanes.push(ScheduleLane {
            user_id: user.id,
            username: user.username.clone(),
            cells,
        });
    }
    Ok(SchedulePayload {
        week_start: start,
        days,
        lanes,
        allocations,
    })
}

// ---------------------------------------------------------------------------
// The team planning board (line 90)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardAssignment {
    pub id: i64,
    pub user_id: Option<i64>,
    pub project_id: i64,
    pub project_name: String,
    pub project_color: Option<String>,
    pub task_id: Option<i64>,
    /// The title as typed here; empty when the task or project name is shown.
    pub custom_title: Option<String>,
    pub title: String,
    pub start_date: Date,
    pub end_date: Date,
    pub hours_per_day: Dec4,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardTask {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub project_color: Option<String>,
    pub name: String,
    pub status: String,
    pub estimated_hours: Option<Dec4>,
    pub due_date: Date,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardLeave {
    pub leave_type: String,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardCell {
    pub date: Date,
    pub is_weekend: bool,
    pub is_holiday: bool,
    pub holiday_name: Option<String>,
    pub capacity_hours: Dec4,
    pub leave_hours: Dec4,
    pub planned_hours: Dec4,
    pub logged_hours: Dec4,
    pub busy_percent: i64,
    pub over_capacity: bool,
    pub leave: Vec<BoardLeave>,
    pub assignments: Vec<BoardAssignment>,
    pub tasks: Vec<BoardTask>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardLane {
    pub user_id: Option<i64>,
    pub username: String,
    pub display_name: String,
    pub is_open: bool,
    pub capacity_hours: Dec4,
    pub planned_hours: Dec4,
    pub cells: Vec<BoardCell>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardMilestone {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub name: String,
    pub due_date: Date,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BoardHoliday {
    pub id: i64,
    pub name: String,
    pub start_date: Date,
    pub end_date: Date,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectChoice {
    pub id: i64,
    pub name: String,
}

/// The reply of `GET /api/v1/planning/schedule`.
#[derive(Debug, Serialize, TS)]
pub struct PlanningBoard {
    pub start_date: Date,
    pub end_date: Date,
    pub days: Vec<Date>,
    pub view: String,
    pub can_edit: bool,
    pub lanes: Vec<BoardLane>,
    pub milestones: Vec<BoardMilestone>,
    pub holidays: Vec<BoardHoliday>,
    pub people: Vec<PersonChoice>,
    pub projects: Vec<ProjectChoice>,
}

struct RawAssignment {
    id: i64,
    user_id: Option<i64>,
    project_id: i64,
    task_id: Option<i64>,
    title: Option<String>,
    start_date: Date,
    end_date: Date,
    hours_per_day: Dec4,
    notes: Option<String>,
    project_name: String,
    project_color: Option<String>,
    task_name: Option<String>,
}

impl RawAssignment {
    fn view(&self) -> BoardAssignment {
        let title = self
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .or_else(|| self.task_name.clone())
            .unwrap_or_else(|| self.project_name.clone());
        BoardAssignment {
            id: self.id,
            user_id: self.user_id,
            project_id: self.project_id,
            project_name: self.project_name.clone(),
            project_color: self.project_color.clone(),
            task_id: self.task_id,
            custom_title: self.title.clone(),
            title,
            start_date: self.start_date,
            end_date: self.end_date,
            hours_per_day: self.hours_per_day,
            notes: self.notes.clone(),
        }
    }
}

const ASSIGNMENT_SELECT: &str =
    "SELECT a.id, a.user_id, a.project_id, a.task_id, a.title, a.start_date,
    a.end_date, a.hours_per_day, a.notes, p.name, p.color, t.name
    FROM planning_assignments a JOIN projects p ON p.id = a.project_id
    LEFT JOIN tasks t ON t.id = a.task_id";

fn read_assignment_row(row: &Row) -> twb_core::rusqlite::Result<RawAssignment> {
    Ok(RawAssignment {
        id: row.get(0)?,
        user_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        title: row.get(4)?,
        start_date: row.get(5)?,
        end_date: row.get(6)?,
        hours_per_day: row.get(7)?,
        notes: row.get(8)?,
        project_name: row.get(9)?,
        project_color: row.get(10)?,
        task_name: row.get(11)?,
    })
}

fn find_raw_assignment(r: &Reader, id: i64) -> Result<Option<RawAssignment>> {
    Ok(r.query_row(
        &format!("{ASSIGNMENT_SELECT} WHERE a.id = ?1"),
        [id],
        read_assignment_row,
    )
    .optional()?)
}

struct LanePerson {
    id: Option<i64>,
    username: String,
    display_name: String,
    standard: Dec4,
    cap_override: Option<Dec4>,
}

/// The planning board of a week or a day, with the real hours of each person.
pub fn board(
    r: &Reader,
    user: &User,
    day_in_view: Date,
    view: &str,
    only_users: Option<&[i64]>,
) -> Result<PlanningBoard> {
    let can_edit = crate::utilization::can_view_all(user);
    let (days, view_name): (Vec<Date>, &str) = if view == "day" {
        (vec![day_in_view], "day")
    } else {
        let start = day_in_view.week_start(1);
        ((0..7).map(|i| start.add_days(i)).collect(), "week")
    };
    let start = days[0];
    let end = days[days.len() - 1];
    let scope = user.scope(r)?;

    // All active people, plus people that still have an assignment in the range.
    let mut people: Vec<LanePerson> = if can_edit {
        let mut q = r.prepare(
            "SELECT id, username, full_name, standard_hours_per_day, daily_hour_limit_override
             FROM users
             WHERE is_active = 1
                OR id IN (SELECT user_id FROM planning_assignments
                          WHERE user_id IS NOT NULL AND start_date <= ?2 AND end_date >= ?1)
             ORDER BY username ASC",
        )?;
        let rows = q
            .query_map([start, end], |row| {
                let id: i64 = row.get(0)?;
                let username: String = row.get(1)?;
                let full_name: Option<String> = row.get(2)?;
                Ok(LanePerson {
                    id: Some(id),
                    username,
                    display_name: full_name
                        .as_deref()
                        .map(|n| n.trim())
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_default(),
                    standard: row.get(3)?,
                    cap_override: row.get(4)?,
                })
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|mut p| {
                if p.display_name.is_empty() {
                    p.display_name = p.username.clone();
                }
                p
            })
            .collect()
    } else {
        let mut q = r.prepare(
            "SELECT id, username, full_name, standard_hours_per_day, daily_hour_limit_override
             FROM users WHERE id = ?1",
        )?;
        q.query_map([user.id], |row| {
            let id: i64 = row.get(0)?;
            let username: String = row.get(1)?;
            let full_name: Option<String> = row.get(2)?;
            let shown = display_name(full_name.as_deref(), &username);
            Ok(LanePerson {
                id: Some(id),
                username,
                display_name: shown,
                standard: row.get(3)?,
                cap_override: row.get(4)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let people_choices: Vec<PersonChoice> = people
        .iter()
        .filter_map(|p| {
            p.id.map(|id| PersonChoice {
                id,
                name: p.display_name.clone(),
            })
        })
        .collect();
    if can_edit && let Some(wanted) = only_users {
        people.retain(|p| p.id.is_some_and(|id| wanted.contains(&id)));
    }

    let holidays: Vec<BoardHoliday> = {
        let mut q = r.prepare(
            "SELECT id, name, start_date, end_date FROM company_holidays
             WHERE enabled = 1 AND start_date <= ?2 AND end_date >= ?1 ORDER BY start_date, id",
        )?;
        q.query_map([start, end], |row| {
            Ok(BoardHoliday {
                id: row.get(0)?,
                name: row.get(1)?,
                start_date: row.get(2)?,
                end_date: row.get(3)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let holiday_name = |day: Date| -> Option<String> {
        holidays
            .iter()
            .find(|h| h.start_date <= day && day <= h.end_date)
            .map(|h| h.name.clone())
    };
    let working =
        |day: Date| -> bool { day.weekday_from_monday() < 5 && holiday_name(day).is_none() };

    // Assignments of the range; a person without "see all" sees only their own.
    let assignments: Vec<RawAssignment> = {
        let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
        let filter = if !can_edit {
            values.push(Sql::Integer(user.id));
            " AND a.user_id = ?3".to_owned()
        } else {
            format!(" AND {}", scope.projects("a.project_id"))
        };
        let mut q = r.prepare(&format!(
            "{ASSIGNMENT_SELECT} WHERE a.start_date <= ?2 AND a.end_date >= ?1{filter}
             ORDER BY a.start_date, a.id"
        ))?;
        q.query_map(params_from_iter(values.iter()), read_assignment_row)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let show_open = can_edit && only_users.is_none();
    let open_assignments: Vec<BoardAssignment> = assignments
        .iter()
        .filter(|a| a.user_id.is_none())
        .map(RawAssignment::view)
        .collect();

    let lane_ids: Vec<i64> = people.iter().filter_map(|p| p.id).collect();
    let mut tasks_by_user_day: BTreeMap<(i64, Date), Vec<BoardTask>> = BTreeMap::new();
    if !lane_ids.is_empty() {
        let mut values: Vec<Sql> = lane_ids.iter().map(|id| Sql::Integer(*id)).collect();
        values.push(Sql::Text(start.to_string()));
        values.push(Sql::Text(end.to_string()));
        let project_filter = if can_edit {
            format!(" AND {}", scope.projects("t.project_id"))
        } else {
            String::new()
        };
        let mut q = r.prepare(&format!(
            "SELECT t.id, t.project_id, p.name, p.color, t.name, t.status, t.estimated_hours, t.due_date, ta.user_id
             FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id
             JOIN projects p ON p.id = t.project_id
             WHERE ta.user_id IN ({}) AND t.due_date >= ? AND t.due_date <= ?{project_filter}
             ORDER BY t.due_date, t.id, ta.user_id",
            vec!["?"; lane_ids.len()].join(","),
        ))?;
        let rows = q
            .query_map(params_from_iter(values.iter()), |row| {
                Ok((
                    BoardTask {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        project_name: row.get(2)?,
                        project_color: row.get(3)?,
                        name: row.get(4)?,
                        status: row.get(5)?,
                        estimated_hours: row.get(6)?,
                        due_date: row.get(7)?,
                    },
                    row.get::<_, i64>(8)?,
                ))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        for (task, user_id) in rows {
            tasks_by_user_day
                .entry((user_id, task.due_date))
                .or_default()
                .push(task);
        }
    }

    let milestones: Vec<BoardMilestone> = {
        let mut q = r.prepare(&format!(
            "SELECT m.id, m.project_id, p.name, m.name, m.due_date, m.status
             FROM milestones m JOIN projects p ON p.id = m.project_id
             WHERE m.due_date IS NOT NULL AND m.due_date >= ?1 AND m.due_date <= ?2 AND {}
             ORDER BY m.due_date, m.id",
            scope.projects("m.project_id")
        ))?;
        q.query_map([start, end], |row| {
            Ok(BoardMilestone {
                id: row.get(0)?,
                project_id: row.get(1)?,
                project_name: row.get(2)?,
                name: row.get(3)?,
                due_date: row.get(4)?,
                status: row.get(5)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };

    // Approved leave of the lane people, spread over the working days of each request.
    let mut leave_map: BTreeMap<(i64, Date, String), Dec4> = BTreeMap::new();
    if !lane_ids.is_empty() {
        let mut values: Vec<Sql> = lane_ids.iter().map(|id| Sql::Integer(*id)).collect();
        // The query asks: start_date <= end AND end_date >= start.
        values.push(Sql::Text(end.to_string()));
        values.push(Sql::Text(start.to_string()));
        let mut q = r.prepare(&format!(
            "SELECT r.user_id, coalesce(lt.name, ''), r.start_date, r.end_date, r.requested_hours
             FROM time_off_requests r LEFT JOIN leave_types lt ON lt.id = r.leave_type_id
             WHERE r.status = 'approved' AND r.requested_hours IS NOT NULL
               AND r.user_id IN ({}) AND r.start_date <= ? AND r.end_date >= ?
             ORDER BY r.id",
            vec!["?"; lane_ids.len()].join(",")
        ))?;
        let rows = q
            .query_map(params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Date>(2)?,
                    row.get::<_, Date>(3)?,
                    row.get::<_, Dec4>(4)?,
                ))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        for (user_id, leave_type, from, to, hours) in rows {
            let mut working_days = 0i64;
            let mut day = from;
            while day <= to {
                if working(day) {
                    working_days += 1;
                }
                day = day.add_days(1);
            }
            let (share, only_working) = if working_days > 0 {
                (hours.div_to(Dec4::from_int(working_days)?, 4)?, true)
            } else {
                let span = to.days_since(from) + 1;
                (hours.div_to(Dec4::from_int(span.max(1))?, 4)?, false)
            };
            let mut day = if from > start { from } else { start };
            let last = if to < end { to } else { end };
            while day <= last {
                if !only_working || working(day) {
                    let slot = leave_map
                        .entry((user_id, day, leave_type.clone()))
                        .or_insert(Dec4::ZERO);
                    *slot = slot.add(share)?;
                }
                day = day.add_days(1);
            }
        }
    }

    let mut logged: BTreeMap<(i64, Date), i64> = BTreeMap::new();
    if !lane_ids.is_empty() {
        let mut values: Vec<Sql> = lane_ids.iter().map(|id| Sql::Integer(*id)).collect();
        values.push(Sql::Text(start.to_string()));
        values.push(Sql::Text(end.to_string()));
        let mut q = r.prepare(&format!(
            "SELECT user_id, work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
             WHERE user_id IN ({}) AND end_time IS NOT NULL AND work_date >= ? AND work_date <= ?
             GROUP BY user_id, work_date",
            vec!["?"; lane_ids.len()].join(",")
        ))?;
        let rows = q
            .query_map(params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Date>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        for (user_id, day, seconds) in rows {
            logged.insert((user_id, day), seconds);
        }
    }

    let mut lanes: Vec<BoardLane> = Vec::new();
    for person in &people {
        let uid = person.id.unwrap_or(0);
        let cap = daily_cap(person.cap_override, person.standard);
        let mine: Vec<&RawAssignment> = assignments
            .iter()
            .filter(|a| a.user_id == person.id)
            .collect();
        // Hours per day of the assignments, on working days only.
        let mut planned_by_day: BTreeMap<Date, Dec4> = BTreeMap::new();
        for a in &mine {
            let mut day = if a.start_date > start {
                a.start_date
            } else {
                start
            };
            let last = if a.end_date < end { a.end_date } else { end };
            while day <= last {
                if working(day) {
                    let slot = planned_by_day.entry(day).or_insert(Dec4::ZERO);
                    *slot = slot.add(a.hours_per_day)?;
                }
                day = day.add_days(1);
            }
        }
        let mut cells = Vec::with_capacity(days.len());
        let mut lane_capacity = Dec4::ZERO;
        let mut lane_planned = Dec4::ZERO;
        for day in &days {
            let weekend = day.weekday_from_monday() >= 5;
            let off_name = holiday_name(*day);
            let is_off = off_name.is_some();
            let mut leave: Vec<BoardLeave> = Vec::new();
            let mut leave_sum = Dec4::ZERO;
            for ((leave_user, leave_day, leave_type), hours) in &leave_map {
                if *leave_user == uid && leave_day == day {
                    let rounded = hours.round_to(4)?;
                    leave_sum = leave_sum.add(rounded)?;
                    leave.push(BoardLeave {
                        leave_type: leave_type.clone(),
                        hours: rounded.round_to(2)?,
                    });
                }
            }
            let leave_hours = leave_sum.round_to(2)?;
            let capacity_hours = if weekend || is_off {
                Dec4::ZERO
            } else {
                cap.sub(leave_sum)?.max(Dec4::ZERO).round_to(2)?
            };
            let my_tasks: Vec<BoardTask> = tasks_by_user_day
                .get(&(uid, *day))
                .cloned()
                .unwrap_or_default();
            let task_hours = Dec4::sum(
                my_tasks
                    .iter()
                    .map(|t| t.estimated_hours.unwrap_or(Dec4::ZERO)),
            )?;
            let planned_hours = planned_by_day
                .get(day)
                .copied()
                .unwrap_or(Dec4::ZERO)
                .add(task_hours)?
                .round_to(2)?;
            let logged_hours = rules::hours_of(logged.get(&(uid, *day)).copied().unwrap_or(0))?;
            let busy_percent = if capacity_hours > Dec4::ZERO {
                rules::whole(planned_hours.percent_of(capacity_hours, 0)?)
            } else if planned_hours > Dec4::ZERO {
                100
            } else {
                0
            };
            let cell_assignments: Vec<BoardAssignment> = mine
                .iter()
                .filter(|a| a.start_date <= *day && *day <= a.end_date)
                .map(|a| a.view())
                .collect();
            lane_capacity = lane_capacity.add(capacity_hours)?;
            lane_planned = lane_planned.add(planned_hours)?;
            cells.push(BoardCell {
                date: *day,
                is_weekend: weekend,
                is_holiday: is_off,
                holiday_name: off_name,
                capacity_hours,
                leave_hours,
                planned_hours,
                logged_hours,
                busy_percent,
                over_capacity: planned_hours > capacity_hours,
                leave,
                assignments: cell_assignments,
                tasks: my_tasks,
            });
        }
        lanes.push(BoardLane {
            user_id: person.id,
            username: person.username.clone(),
            display_name: person.display_name.clone(),
            is_open: false,
            capacity_hours: lane_capacity.round_to(2)?,
            planned_hours: lane_planned.round_to(2)?,
            cells,
        });
    }
    if show_open {
        let mut cells = Vec::with_capacity(days.len());
        let mut lane_planned = Dec4::ZERO;
        for day in &days {
            let day_open: Vec<BoardAssignment> = open_assignments
                .iter()
                .filter(|a| a.start_date <= *day && *day <= a.end_date)
                .cloned()
                .collect();
            let mut planned = Dec4::ZERO;
            if working(*day) {
                for a in &day_open {
                    planned = planned.add(a.hours_per_day)?;
                }
            }
            let planned = planned.round_to(2)?;
            lane_planned = lane_planned.add(planned)?;
            cells.push(BoardCell {
                date: *day,
                is_weekend: day.weekday_from_monday() >= 5,
                is_holiday: holiday_name(*day).is_some(),
                holiday_name: holiday_name(*day),
                capacity_hours: Dec4::ZERO,
                leave_hours: Dec4::ZERO,
                planned_hours: planned,
                logged_hours: Dec4::ZERO,
                busy_percent: if planned > Dec4::ZERO { 100 } else { 0 },
                over_capacity: planned > Dec4::ZERO,
                leave: Vec::new(),
                assignments: day_open,
                tasks: Vec::new(),
            });
        }
        lanes.push(BoardLane {
            user_id: None,
            username: String::new(),
            display_name: String::new(),
            is_open: true,
            capacity_hours: Dec4::ZERO,
            planned_hours: lane_planned.round_to(2)?,
            cells,
        });
    }

    let projects: Vec<ProjectChoice> = {
        let scope = user.scope(r)?;
        let mut q = r.prepare(&format!(
            "SELECT p.id, p.name FROM projects p WHERE p.status = 'active' AND {} ORDER BY p.name",
            scope.projects("p.id")
        ))?;
        q.query_map([], |row| {
            Ok(ProjectChoice {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };

    Ok(PlanningBoard {
        start_date: start,
        end_date: end,
        days,
        view: view_name.to_owned(),
        can_edit,
        lanes,
        milestones,
        holidays,
        people: people_choices,
        projects,
    })
}

// ---------------------------------------------------------------------------
// Writing planning assignments
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, TS)]
pub struct AssignmentInput {
    #[serde(default)]
    #[ts(optional)]
    pub user_id: Option<i64>,
    pub project_id: i64,
    #[serde(default)]
    #[ts(optional)]
    pub task_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub title: Option<String>,
    pub start_date: Date,
    pub end_date: Date,
    pub hours_per_day: Dec4,
    #[serde(default)]
    #[ts(optional)]
    pub notes: Option<String>,
}

fn sent<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize, TS)]
pub struct AssignmentChange {
    /// Not sent: stays. `null`: becomes an open place.
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub user_id: Option<Option<i64>>,
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<i64>,
    /// Not sent: stays. `null`: removed.
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub task_id: Option<Option<i64>>,
    /// Not sent: stays. `null`: removed.
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub title: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub start_date: Option<Date>,
    #[serde(default)]
    #[ts(optional)]
    pub end_date: Option<Date>,
    #[serde(default)]
    #[ts(optional)]
    pub hours_per_day: Option<Dec4>,
    /// Not sent: stays. `null`: removed.
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub notes: Option<Option<String>>,
}

fn clean_text(
    value: Option<String>,
    field: &'static str,
    label: &str,
    max: usize,
) -> Result<Option<String>> {
    let Some(text) = value else {
        return Ok(None);
    };
    let trimmed = text.trim().to_owned();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max {
        return Err(Error::field(
            field,
            format!("{label} cannot be longer than {max} characters."),
        ));
    }
    Ok(Some(trimmed))
}

fn check_hours(hours: Dec4) -> Result<()> {
    if hours.is_negative() {
        return Err(Error::field(
            "hours_per_day",
            "Hours per day cannot be negative.",
        ));
    }
    if hours > Dec4::from_int(24)? {
        return Err(Error::field(
            "hours_per_day",
            "Hours per day cannot be more than 24.",
        ));
    }
    Ok(())
}

fn check_dates(start: Date, end: Date) -> Result<()> {
    if end < start {
        return Err(Error::field(
            "end_date",
            "End date must be on or after start date.",
        ));
    }
    Ok(())
}

fn validate_target(
    tx: &Tx,
    user: &User,
    project_id: i64,
    task_id: Option<i64>,
    user_id: Option<i64>,
) -> Result<()> {
    let raw = twb_projects::store::raw_by_id(tx, project_id)?;
    let allowed = user.scope(tx)?.allows_project(project_id);
    if raw.is_none() || !allowed {
        return Err(Error::field("project_id", "Choose a project."));
    }
    if let Some(uid) = user_id {
        let active: Option<i64> = tx
            .query_row("SELECT is_active FROM users WHERE id = ?1", [uid], |row| {
                row.get(0)
            })
            .optional()?;
        if active != Some(1) {
            return Err(Error::field("user_id", "Choose an active person."));
        }
    }
    if let Some(tid) = task_id {
        let project: Option<i64> = tx
            .query_row("SELECT project_id FROM tasks WHERE id = ?1", [tid], |row| {
                row.get(0)
            })
            .optional()?;
        if project != Some(project_id) {
            return Err(Error::field("task_id", "Choose a task of this project."));
        }
    }
    Ok(())
}

fn audience(user_id: Option<i64>) -> Audience {
    match user_id {
        Some(id) => Audience::new().user(id).or_can("view_all_time_entries"),
        None => Audience::new().permission("view_all_time_entries"),
    }
}

fn missing() -> Error {
    Error::not_found("Assignment not found")
}

fn get_raw(tx: &Tx, id: i64) -> Result<RawAssignment> {
    find_raw_assignment(tx, id)?.ok_or_else(missing)
}

pub fn create_assignment(tx: &Tx, user: &User, input: AssignmentInput) -> Result<BoardAssignment> {
    let title = clean_text(input.title, "title", "Title", 200)?;
    let notes = clean_text(input.notes, "notes", "Notes", 2000)?;
    check_hours(input.hours_per_day)?;
    check_dates(input.start_date, input.end_date)?;
    validate_target(tx, user, input.project_id, input.task_id, input.user_id)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO planning_assignments (user_id, project_id, task_id, title, start_date, end_date,
             hours_per_day, notes, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
        params![
            input.user_id,
            input.project_id,
            input.task_id,
            title,
            input.start_date,
            input.end_date,
            input.hours_per_day,
            notes,
            user.id,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let view = get_raw(tx, id)?.view();
    tx.log(Change::created("planning_assignment", id, &view.title).after(&view))?;
    tx.event_for(
        "planning.assignment.created",
        json!({"id": id, "user_id": input.user_id, "project_id": input.project_id}),
        &audience(input.user_id),
    )?;
    Ok(view)
}

pub fn update_assignment(
    tx: &Tx,
    user: &User,
    id: i64,
    change: AssignmentChange,
) -> Result<BoardAssignment> {
    let old = get_raw(tx, id)?;
    let old_view = old.view();
    let user_id = match change.user_id {
        Some(value) => value,
        None => old.user_id,
    };
    let project_id = change.project_id.unwrap_or(old.project_id);
    let mut task_id = match change.task_id {
        Some(value) => value,
        None => old.task_id,
    };
    if change.project_id.is_some() && project_id != old.project_id && change.task_id.is_none() {
        task_id = None;
    }
    let title = match change.title {
        Some(value) => clean_text(value, "title", "Title", 200)?,
        None => old.title.clone(),
    };
    let notes = match change.notes {
        Some(value) => clean_text(value, "notes", "Notes", 2000)?,
        None => old.notes.clone(),
    };
    let start_date = change.start_date.unwrap_or(old.start_date);
    let end_date = change.end_date.unwrap_or(old.end_date);
    let hours_per_day = change.hours_per_day.unwrap_or(old.hours_per_day);
    check_hours(hours_per_day)?;
    check_dates(start_date, end_date)?;
    validate_target(tx, user, project_id, task_id, user_id)?;
    tx.execute(
        "UPDATE planning_assignments SET user_id = ?1, project_id = ?2, task_id = ?3, title = ?4,
             start_date = ?5, end_date = ?6, hours_per_day = ?7, notes = ?8, updated_at = ?9 WHERE id = ?10",
        params![
            user_id,
            project_id,
            task_id,
            title,
            start_date,
            end_date,
            hours_per_day,
            notes,
            tx.now(),
            id
        ],
    )?;
    let new = get_raw(tx, id)?.view();
    tx.log(
        Change::updated("planning_assignment", id, &new.title)
            .before(&old_view)
            .after(&new),
    )?;
    let payload = json!({"id": id, "user_id": user_id, "project_id": project_id});
    tx.event_for(
        "planning.assignment.updated",
        payload.clone(),
        &audience(user_id),
    )?;
    if old.user_id != user_id
        && let Some(old_user) = old.user_id
    {
        tx.event_for(
            "planning.assignment.updated",
            payload,
            &audience(Some(old_user)),
        )?;
    }
    Ok(new)
}

pub fn delete_assignment(tx: &Tx, _user: &User, id: i64) -> Result<()> {
    let old = get_raw(tx, id)?;
    let view = old.view();
    tx.execute("DELETE FROM planning_assignments WHERE id = ?1", [id])?;
    tx.log(Change::deleted("planning_assignment", id, &view.title).before(&view))?;
    tx.event_for(
        "planning.assignment.deleted",
        json!({"id": id, "user_id": old.user_id, "project_id": old.project_id}),
        &audience(old.user_id),
    )?;
    Ok(())
}
