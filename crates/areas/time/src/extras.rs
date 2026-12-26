//! Parts of the time area beside entries and timesheet: favourite projects, focus sessions,
//! recent notes, and the choice lists of the screens.

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::store::{self, Entry};

// ---- favourite projects ----

#[derive(Debug, Clone, Serialize, TS)]
pub struct Favorite {
    pub id: i64,
    pub user_id: i64,
    pub project_id: i64,
    pub created_at: Instant,
    pub project_name: Option<String>,
}

pub fn list_favorites(r: &Reader, user_id: i64) -> Result<Vec<Favorite>> {
    let mut q = r.prepare(
        "SELECT f.id, f.user_id, f.project_id, f.created_at, p.name
         FROM user_favorite_projects f LEFT JOIN projects p ON p.id = f.project_id
         WHERE f.user_id = ?1 ORDER BY f.id",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(Favorite {
            id: x.get(0)?,
            user_id: x.get(1)?,
            project_id: x.get(2)?,
            created_at: x.get(3)?,
            project_name: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn add_favorite(tx: &Tx, user_id: i64, project_id: i64) -> Result<(Favorite, bool)> {
    let exists: Option<i64> = tx
        .query_row("SELECT id FROM projects WHERE id = ?1", [project_id], |x| {
            x.get(0)
        })
        .optional()?;
    if exists.is_none() {
        return Err(Error::not_found("Project not found"));
    }
    let find_one = |tx: &Tx| -> Result<Option<Favorite>> {
        Ok(tx
            .query_row(
                "SELECT f.id, f.user_id, f.project_id, f.created_at, p.name
                 FROM user_favorite_projects f LEFT JOIN projects p ON p.id = f.project_id
                 WHERE f.user_id = ?1 AND f.project_id = ?2",
                params![user_id, project_id],
                |x| {
                    Ok(Favorite {
                        id: x.get(0)?,
                        user_id: x.get(1)?,
                        project_id: x.get(2)?,
                        created_at: x.get(3)?,
                        project_name: x.get(4)?,
                    })
                },
            )
            .optional()?)
    };
    if let Some(f) = find_one(tx)? {
        return Ok((f, false));
    }
    tx.execute(
        "INSERT INTO user_favorite_projects (user_id, project_id, created_at) VALUES (?1, ?2, ?3)",
        params![user_id, project_id, tx.now()],
    )?;
    let fav = find_one(tx)?.ok_or_else(|| Error::internal("favorite was not stored"))?;
    Ok((fav, true))
}

pub fn remove_favorite(tx: &Tx, user_id: i64, project_id: i64) -> Result<()> {
    let done = tx.execute(
        "DELETE FROM user_favorite_projects WHERE user_id = ?1 AND project_id = ?2",
        params![user_id, project_id],
    )?;
    if done == 0 {
        return Err(Error::not_found("Favorite not found"));
    }
    Ok(())
}

// ---- focus sessions (Pomodoro) ----

#[derive(Debug, Clone, Serialize, TS)]
pub struct FocusSession {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub time_entry_id: Option<i64>,
    pub started_at: Instant,
    pub ended_at: Option<Instant>,
    pub pomodoro_length: i64,
    pub short_break_length: i64,
    pub long_break_length: i64,
    pub long_break_interval: i64,
    pub cycles_completed: i64,
    pub interruptions: i64,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
}

const FOCUS_SELECT: &str = "SELECT f.id, f.user_id, f.project_id, f.task_id, f.time_entry_id,
    f.started_at, f.ended_at, f.pomodoro_length, f.short_break_length, f.long_break_length,
    f.long_break_interval, f.cycles_completed, f.interruptions, f.notes, f.created_at, f.updated_at,
    p.name, k.name
    FROM focus_sessions f LEFT JOIN projects p ON p.id = f.project_id
    LEFT JOIN tasks k ON k.id = f.task_id";

fn read_focus(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<FocusSession> {
    Ok(FocusSession {
        id: x.get(0)?,
        user_id: x.get(1)?,
        project_id: x.get(2)?,
        task_id: x.get(3)?,
        time_entry_id: x.get(4)?,
        started_at: x.get(5)?,
        ended_at: x.get(6)?,
        pomodoro_length: x.get(7)?,
        short_break_length: x.get(8)?,
        long_break_length: x.get(9)?,
        long_break_interval: x.get(10)?,
        cycles_completed: x.get(11)?,
        interruptions: x.get(12)?,
        notes: x.get(13)?,
        created_at: x.get(14)?,
        updated_at: x.get(15)?,
        project_name: x.get(16)?,
        task_name: x.get(17)?,
    })
}

pub fn focus_session(r: &Reader, id: i64) -> Result<FocusSession> {
    r.query_row(&format!("{FOCUS_SELECT} WHERE f.id = ?1"), [id], read_focus)
        .optional()?
        .ok_or_else(|| Error::not_found("Focus session not found"))
}

pub fn active_focus_session(r: &Reader, user_id: i64) -> Result<Option<FocusSession>> {
    Ok(r.query_row(
        &format!(
            "{FOCUS_SELECT} WHERE f.user_id = ?1 AND f.ended_at IS NULL ORDER BY f.id DESC LIMIT 1"
        ),
        [user_id],
        read_focus,
    )
    .optional()?)
}

pub struct FocusDefaults {
    pub pomodoro_length: i64,
    pub short_break_length: i64,
    pub long_break_length: i64,
    pub long_break_interval: i64,
}

pub fn focus_defaults(r: &Reader, user_id: i64) -> Result<FocusDefaults> {
    let row = r
        .query_row(
            "SELECT coalesce(pomodoro_length, 25), coalesce(pomodoro_short_break, 5),
                    coalesce(pomodoro_long_break, 15), coalesce(pomodoro_long_break_interval, 4)
             FROM users WHERE id = ?1",
            [user_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )
        .optional()?;
    let (pomodoro_length, short_break_length, long_break_length, long_break_interval) =
        row.unwrap_or((25, 5, 15, 4));
    Ok(FocusDefaults {
        pomodoro_length,
        short_break_length,
        long_break_length,
        long_break_interval,
    })
}

pub struct FocusStart {
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub pomodoro_length: Option<i64>,
    pub short_break_length: Option<i64>,
    pub long_break_length: Option<i64>,
    pub long_break_interval: Option<i64>,
}

pub fn start_focus(
    tx: &Tx,
    actor: &User,
    input: FocusStart,
) -> Result<(FocusSession, Option<Entry>)> {
    if let Some(active) = active_focus_session(tx, actor.id)? {
        let mut err = store::conflict("active_session", "Active session already exists");
        err = err.with(
            "session",
            serde_json::to_value(&active).unwrap_or(Value::Null),
        );
        return Err(err);
    }
    let defaults = focus_defaults(tx, actor.id)?;
    let pick = |value: Option<i64>, fallback: i64| value.filter(|v| *v > 0).unwrap_or(fallback);
    let pomodoro_length = pick(input.pomodoro_length, defaults.pomodoro_length);
    let short_break_length = pick(input.short_break_length, defaults.short_break_length);
    let long_break_length = pick(input.long_break_length, defaults.long_break_length);
    let long_break_interval = pick(input.long_break_interval, defaults.long_break_interval);
    let now = tx.now();
    tx.execute(
        "INSERT INTO focus_sessions (user_id, project_id, task_id, started_at, pomodoro_length,
            short_break_length, long_break_length, long_break_interval, cycles_completed, interruptions,
            created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, ?4, ?4)",
        params![
            actor.id,
            input.project_id,
            input.task_id,
            now,
            pomodoro_length,
            short_break_length,
            long_break_length,
            long_break_interval
        ],
    )?;
    let session_id = tx.last_insert_rowid();
    let mut time_entry = None;
    if let Some(project_id) = input.project_id {
        let mut entry = store::NewEntry::new(now);
        entry.project_id = Some(project_id);
        entry.task_id = input.task_id;
        entry.source = "auto".to_owned();
        entry.billable = Some(true);
        let saved = store::save_entry(tx, actor, entry)?;
        tx.execute(
            "UPDATE focus_sessions SET time_entry_id = ?1 WHERE id = ?2",
            params![saved.id, session_id],
        )?;
        time_entry = Some(saved);
    }
    let session = focus_session(tx, session_id)?;
    Ok((session, time_entry))
}

fn visible_focus(r: &Reader, actor: &User, id: i64) -> Result<FocusSession> {
    let session = focus_session(r, id)?;
    if session.user_id != actor.id && !actor.is_admin {
        return Err(Error::not_found("Focus session not found"));
    }
    Ok(session)
}

pub fn focus_cycle(tx: &Tx, actor: &User, id: i64) -> Result<Value> {
    let session = visible_focus(tx, actor, id)?;
    if session.ended_at.is_some() {
        return Err(store::bad("session_ended", "Session already ended"));
    }
    let cycles = session.cycles_completed + 1;
    let now = tx.now();
    tx.execute(
        "UPDATE focus_sessions SET cycles_completed = ?1, updated_at = ?2 WHERE id = ?3",
        params![cycles, now, id],
    )?;
    let interval = if session.long_break_interval > 0 {
        session.long_break_interval
    } else {
        4
    };
    let needs_long_break = cycles % interval == 0;
    let saved = focus_session(tx, id)?;
    Ok(json!({
        "success": true,
        "session": saved,
        "needs_long_break": needs_long_break,
        "next_break_length": if needs_long_break { session.long_break_length } else { session.short_break_length }
    }))
}

pub fn focus_interrupt(tx: &Tx, actor: &User, id: i64, reason: Option<String>) -> Result<Value> {
    let session = visible_focus(tx, actor, id)?;
    if session.ended_at.is_some() {
        return Err(store::bad("session_ended", "Session already ended"));
    }
    let interruptions = session.interruptions + 1;
    let mut notes = session.notes.clone().unwrap_or_default();
    if let Some(reason) = reason
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty())
    {
        let now = tx.now();
        let local = now.local(twb_core::Tz::UTC);
        let stamp = local.format("%H:%M:%S");
        let line = format!("[Interruption {interruptions} at {stamp}: {reason}]");
        notes = if notes.is_empty() {
            line
        } else {
            format!("{notes}\n{line}")
        };
    }
    let now = tx.now();
    tx.execute(
        "UPDATE focus_sessions SET interruptions = ?1, notes = ?2, updated_at = ?3 WHERE id = ?4",
        params![
            interruptions,
            if notes.is_empty() { None } else { Some(notes) },
            now,
            id
        ],
    )?;
    let saved = focus_session(tx, id)?;
    Ok(json!({"success": true, "session": saved}))
}

pub fn focus_finish(tx: &Tx, actor: &User, id: i64, notes: Option<String>) -> Result<Value> {
    let session = visible_focus(tx, actor, id)?;
    let now = tx.now();
    let notes = notes.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    tx.execute(
        "UPDATE focus_sessions SET ended_at = ?1, notes = COALESCE(?2, notes), updated_at = ?1 WHERE id = ?3",
        params![now, notes, id],
    )?;
    if let Some(entry_id) = session.time_entry_id
        && let Some(entry) = store::find(tx, entry_id)?
        && entry.is_active
    {
        let stopped = crate::store::stop_timer(tx, actor, Some(entry.id), None)?;
        if let Some(note) = &notes {
            let base = entry.notes.unwrap_or_default();
            let text = format!("{base}\n[Pomodoro: {} cycles]", session.cycles_completed)
                .trim()
                .to_owned();
            tx.execute(
                "UPDATE time_entries SET notes = ?1 WHERE id = ?2",
                params![text, stopped.id],
            )?;
            let _ = note;
        }
    }
    let saved = focus_session(tx, id)?;
    let duration_minutes = saved
        .ended_at
        .map(|e| e.seconds_since(saved.started_at) / 60)
        .unwrap_or(0);
    Ok(json!({
        "success": true,
        "session": saved,
        "summary": {
            "duration_minutes": duration_minutes,
            "cycles_completed": saved.cycles_completed,
            "interruptions": saved.interruptions
        }
    }))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct FocusSummary {
    pub total_sessions: i64,
    pub cycles_completed: i64,
    pub interruptions: i64,
    pub total_minutes: i64,
    pub average_cycles_per_session: Dec4,
    pub average_minutes_per_session: Dec4,
}

pub fn focus_summary(r: &Reader, user_id: i64, days: i64) -> Result<FocusSummary> {
    let days = days.clamp(1, 3650);
    let cutoff = r.now().add_seconds(-days * 86_400);
    let mut q = r.prepare(
        "SELECT started_at, ended_at, cycles_completed, interruptions FROM focus_sessions
         WHERE user_id = ?1 AND ended_at IS NOT NULL AND ended_at >= ?2",
    )?;
    let rows = q.query_map(params![user_id, cutoff], |x| {
        Ok((
            x.get::<_, Instant>(0)?,
            x.get::<_, Instant>(1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, i64>(3)?,
        ))
    })?;
    let mut total_sessions = 0i64;
    let mut cycles_completed = 0i64;
    let mut interruptions = 0i64;
    let mut total_minutes = 0i64;
    for row in rows {
        let (start, end, cycles, interrupts) = row?;
        total_sessions += 1;
        cycles_completed += cycles;
        interruptions += interrupts;
        total_minutes += end.seconds_since(start).max(0) / 60;
    }
    let average = |total: i64| -> Result<Dec4> {
        if total_sessions == 0 {
            return Ok(Dec4::ZERO);
        }
        Dec4::from_int(total)?.div_to(Dec4::from_int(total_sessions)?, 2)
    };
    Ok(FocusSummary {
        total_sessions,
        cycles_completed,
        interruptions,
        total_minutes,
        average_cycles_per_session: average(cycles_completed)?,
        average_minutes_per_session: average(total_minutes)?,
    })
}

// ---- choice lists for the screens ----

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserChoice {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

pub fn active_users(r: &Reader) -> Result<Vec<UserChoice>> {
    let mut q = r.prepare(
        "SELECT id, username, full_name FROM users WHERE is_active = 1 ORDER BY username COLLATE NOCASE",
    )?;
    let rows = q.query_map([], |x| {
        let username: String = x.get(1)?;
        let full: Option<String> = x.get(2)?;
        let display = full
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| username.clone());
        Ok(UserChoice {
            id: x.get(0)?,
            username,
            display_name: display,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskOption {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub closed: bool,
    pub billable: bool,
}

pub fn project_tasks(r: &Reader, user: &User, project_id: i64) -> Result<Vec<TaskOption>> {
    let owner = User::load(r, user.id)?.unwrap_or_else(|| user.clone());
    if !store::may_track(r, &owner, project_id)? {
        return Err(store::forbidden("You do not have access to this project"));
    }
    let mut q = r.prepare("SELECT id, name, status, billable FROM tasks WHERE project_id = ?1")?;
    let mut list: Vec<TaskOption> = q
        .query_map([project_id], |x| {
            let status: String = x.get(2)?;
            let closed = status == "done" || status == "cancelled";
            Ok(TaskOption {
                id: x.get(0)?,
                name: x.get(1)?,
                status,
                closed,
                billable: x.get(3)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    list.sort_by(|a, b| {
        a.closed
            .cmp(&b.closed)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(list)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectChoice {
    pub id: i64,
    pub name: String,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub billable: bool,
}

/// Active projects for the timer's quick switch and the edit form.
pub fn active_projects(r: &Reader, user: &User) -> Result<Vec<ProjectChoice>> {
    let allowed = user.time_project_ids(r)?;
    let mut q = r.prepare(
        "SELECT p.id, p.name, p.client_id, c.name, p.billable FROM projects p
         LEFT JOIN clients c ON c.id = p.client_id
         WHERE p.status = 'active' ORDER BY p.name COLLATE NOCASE",
    )?;
    let rows: Vec<ProjectChoice> = q
        .query_map([], |x| {
            Ok(ProjectChoice {
                id: x.get(0)?,
                name: x.get(1)?,
                client_id: x.get(2)?,
                client_name: x.get(3)?,
                billable: x.get(4)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .filter(|p| allowed.as_ref().is_none_or(|ids| ids.contains(&p.id)))
        .collect())
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientChoice {
    pub id: i64,
    pub name: String,
    pub billable: bool,
}

pub fn active_clients(r: &Reader, user: &User) -> Result<Vec<ClientChoice>> {
    let scope = user.scope(r)?;
    let mut q = r.prepare(
        "SELECT id, name, billable FROM clients WHERE status = 'active' ORDER BY name COLLATE NOCASE",
    )?;
    let rows: Vec<ClientChoice> = q
        .query_map([], |x| {
            Ok(ClientChoice {
                id: x.get(0)?,
                name: x.get(1)?,
                billable: x.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .filter(|c| scope.allows_client(c.id))
        .collect())
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecentProject {
    pub id: i64,
    pub name: String,
    pub client_name: Option<String>,
}

/// The projects this person used in the last 30 days, most recent first.
pub fn recent_projects(r: &Reader, user_id: i64, limit: usize) -> Result<Vec<RecentProject>> {
    let cutoff = r.now().add_seconds(-30 * 86_400);
    let mut q = r.prepare(
        "SELECT p.id, p.name, c.name FROM (
            SELECT t.project_id AS pid, max(t.start_time) AS last_at FROM time_entries t
            WHERE t.user_id = ?1 AND t.project_id IS NOT NULL AND t.end_time IS NOT NULL AND t.start_time >= ?2
            GROUP BY t.project_id ORDER BY last_at DESC LIMIT ?3
         ) recent JOIN projects p ON p.id = recent.pid LEFT JOIN clients c ON c.id = p.client_id
         WHERE p.status = 'active' ORDER BY recent.last_at DESC",
    )?;
    let rows = q.query_map(params![user_id, cutoff, limit as i64], |x| {
        Ok(RecentProject {
            id: x.get(0)?,
            name: x.get(1)?,
            client_name: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TemplateChoice {
    pub id: i64,
    pub name: String,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub default_notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
    pub default_duration_minutes: Option<i64>,
}

pub fn templates_for_user(r: &Reader, user_id: i64, limit: i64) -> Result<Vec<TemplateChoice>> {
    let mut q = r.prepare(
        "SELECT t.id, t.name, t.project_id, p.name, t.task_id, k.name, t.default_notes, t.tags, t.billable,
                t.default_duration_minutes
         FROM time_entry_templates t LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.user_id = ?1 ORDER BY t.last_used_at DESC NULLS LAST, t.id DESC LIMIT ?2",
    )?;
    let rows = q.query_map(params![user_id, limit], |x| {
        Ok(TemplateChoice {
            id: x.get(0)?,
            name: x.get(1)?,
            project_id: x.get(2)?,
            project_name: x.get(3)?,
            task_id: x.get(4)?,
            task_name: x.get(5)?,
            default_notes: x.get(6)?,
            tags: x.get(7)?,
            billable: x.get(8)?,
            default_duration_minutes: x.get(9)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Recent notes of this person for the description box, optionally of one project.
pub fn notes_suggestions(r: &Reader, user_id: i64, project_id: Option<i64>) -> Result<Vec<String>> {
    let mut q = if project_id.is_some() {
        r.prepare(
            "SELECT notes FROM time_entries WHERE user_id = ?1 AND notes IS NOT NULL AND notes <> ''
             AND project_id = ?2 ORDER BY updated_at DESC LIMIT 150",
        )?
    } else {
        r.prepare(
            "SELECT notes FROM time_entries WHERE user_id = ?1 AND notes IS NOT NULL AND notes <> ''
             ORDER BY updated_at DESC LIMIT 150",
        )?
    };
    let rows = if let Some(pid) = project_id {
        q.query_map(params![user_id, pid], |x| x.get::<_, String>(0))?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        q.query_map([user_id], |x| x.get::<_, String>(0))?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for text in rows {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_lowercase()) {
            out.push(trimmed.chars().take(200).collect());
            if out.len() >= 20 {
                break;
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BillingState {
    pub entry_id: i64,
    pub state: String,
    pub invoice_id: Option<i64>,
    pub invoice_number: Option<String>,
}

/// Billing state of each entry: unbilled / on_draft / billed / non_billable / billed_outside.
pub fn billing_states(r: &Reader, ids: &[i64]) -> Result<Vec<BillingState>> {
    let mut out = Vec::new();
    for id in ids {
        let entry = match store::find(r, *id)? {
            Some(e) => e,
            None => continue,
        };
        let invoice: Option<(i64, String, String)> = r
            .query_row(
                "SELECT i.id, i.status, i.invoice_number FROM invoice_time_links l
                 JOIN invoices i ON i.id = l.invoice_id
                 WHERE l.time_entry_id = ?1 AND l.released_at IS NULL ORDER BY l.id LIMIT 1",
                [*id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        let (state, invoice_id, invoice_number) = match invoice {
            Some((iid, status, number)) => (
                if status == "draft" {
                    "on_draft"
                } else {
                    "billed"
                }
                .to_owned(),
                Some(iid),
                Some(number),
            ),
            None if entry.paid => ("billed_outside".to_owned(), None, None),
            None if !entry.billable => ("non_billable".to_owned(), None, None),
            None => ("unbilled".to_owned(), None, None),
        };
        out.push(BillingState {
            entry_id: *id,
            state,
            invoice_id,
            invoice_number,
        });
    }
    Ok(out)
}

/// A small summary of entries for the overview header.
#[derive(Debug, Clone, Serialize, TS)]
pub struct EntryTotals {
    pub total_hours: Dec4,
    pub total_billable_hours: Dec4,
    pub total_paid_hours: Dec4,
    pub total_entries: i64,
}

pub fn totals(entries: &[Entry]) -> Result<EntryTotals> {
    let sum = |filter: &dyn Fn(&Entry) -> bool| -> Result<Dec4> {
        let seconds: i64 = entries
            .iter()
            .filter(|e| filter(e))
            .map(|e| e.seconds)
            .sum();
        Dec4::hours_from_seconds(seconds)?.round_to(2)
    };
    Ok(EntryTotals {
        total_hours: sum(&|_| true)?,
        total_billable_hours: sum(&|e| e.billable)?,
        total_paid_hours: sum(&|e| e.paid)?,
        total_entries: entries.len() as i64,
    })
}

pub use crate::rules::get_calendar_snap_minutes;
