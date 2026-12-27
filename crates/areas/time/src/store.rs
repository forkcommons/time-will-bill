//! Time entries: reading, saving, changing, deleting, timers, and the rules of one entry.
//! `save_entry` is the one door into `time_entries` for every caller (API, screens, imports, calendar, chat, kiosk).

use std::collections::BTreeMap;

use chrono::NaiveTime;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

/// The live screens of the owner of an entry (and of people who see all time entries).
fn owner_audience(user_id: i64) -> Audience {
    Audience::new()
        .user(user_id)
        .or_can("view_all_time_entries")
}

use crate::rules::{self, Method, Rounding};

pub const TABLE: &str = "time_entries";

/// The full entry as the old program's `to_dict` sent it, plus fields the new screens need.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Entry {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: Option<i64>,
    pub break_seconds: i64,
    pub paused_at: Option<Instant>,
    /// Worked seconds of this entry (a running timer up to now).
    pub seconds: i64,
    pub current_duration: i64,
    pub duration_hours: Dec4,
    pub duration_formatted: String,
    pub break_formatted: String,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub tag_list: Vec<String>,
    pub source: String,
    pub billable: bool,
    pub billable_rate: Option<Dec4>,
    pub cost_rate: Option<Dec4>,
    pub paid: bool,
    pub invoice_number: Option<String>,
    #[ts(type = "Record<string, unknown>")]
    pub custom_fields: Value,
    pub is_active: bool,
    pub paused: bool,
    pub last_heartbeat_at: Option<Instant>,
    pub idle_notified: bool,
    pub idle_notified_at: Option<Instant>,
    pub needs_review: bool,
    pub idle_flagged_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub user: Option<String>,
    pub user_display: Option<String>,
    pub project: Option<String>,
    pub project_name: Option<String>,
    pub client: Option<String>,
    pub client_name: Option<String>,
    pub task: Option<String>,
}

pub const SELECT: &str = "SELECT t.id, t.user_id, t.project_id, t.client_id, t.task_id, t.work_date,
    t.start_time, t.end_time, t.duration_seconds, coalesce(t.break_seconds, 0), t.paused_at,
    t.notes, t.tags, t.source, t.billable, t.billable_rate, t.cost_rate, t.paid, t.invoice_number,
    t.custom_fields, t.last_heartbeat_at, t.idle_notified_at, t.idle_flagged_at, t.created_at, t.updated_at,
    u.username, u.full_name, p.name, coalesce(c.name, pc.name), k.name
    FROM time_entries t
    LEFT JOIN users u ON u.id = t.user_id
    LEFT JOIN projects p ON p.id = t.project_id
    LEFT JOIN clients c ON c.id = t.client_id
    LEFT JOIN clients pc ON pc.id = p.client_id
    LEFT JOIN tasks k ON k.id = t.task_id";

fn tag_list(tags: &Option<String>) -> Vec<String> {
    tags.as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

fn read_row(x: &Row, now: Instant) -> twb_core::rusqlite::Result<Entry> {
    let start_time: Instant = x.get(6)?;
    let end_time: Option<Instant> = x.get(7)?;
    let duration_seconds: Option<i64> = x.get(8)?;
    let break_seconds: i64 = x.get(9)?;
    let paused_at: Option<Instant> = x.get(10)?;
    let is_active = end_time.is_none();
    let current = if is_active {
        let end_ref = paused_at.unwrap_or(now);
        (end_ref.seconds_since(start_time) - break_seconds).max(0)
    } else {
        duration_seconds.unwrap_or(0).max(0)
    };
    let seconds = current;
    let tags: Option<String> = x.get(12)?;
    let custom_raw: Option<String> = x.get(19)?;
    let custom_fields: Value = custom_raw
        .as_deref()
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_else(|| json!({}));
    let username: Option<String> = x.get(25)?;
    let full_name: Option<String> = x.get(26)?;
    let user_display = full_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| username.clone());
    let project: Option<String> = x.get(27)?;
    let client: Option<String> = x.get(28)?;
    let duration_hours = Dec4::hours_from_seconds(seconds)
        .map_or(Dec4::ZERO, |d| d.round_to(2).unwrap_or(Dec4::ZERO));
    Ok(Entry {
        id: x.get(0)?,
        user_id: x.get(1)?,
        project_id: x.get(2)?,
        client_id: x.get(3)?,
        task_id: x.get(4)?,
        work_date: x.get(5)?,
        start_time,
        end_time,
        duration_seconds,
        break_seconds,
        paused_at,
        seconds,
        current_duration: current,
        duration_hours,
        duration_formatted: rules::format_clock(seconds),
        break_formatted: rules::format_clock(break_seconds),
        tag_list: tag_list(&tags),
        notes: x.get(11)?,
        tags,
        source: x.get(13)?,
        billable: x.get(14)?,
        billable_rate: x.get(15)?,
        cost_rate: x.get(16)?,
        paid: x.get(17)?,
        invoice_number: x.get(18)?,
        custom_fields,
        is_active,
        paused: paused_at.is_some(),
        last_heartbeat_at: x.get(20)?,
        idle_notified_at: x.get(21)?,
        idle_notified: x.get::<_, Option<Instant>>(21)?.is_some(),
        idle_flagged_at: x.get(22)?,
        needs_review: x.get::<_, Option<Instant>>(22)?.is_some(),
        created_at: x.get(23)?,
        updated_at: x.get(24)?,
        task: x.get(29)?,
        project_name: project.clone(),
        project,
        client_name: client.clone(),
        client,
        user: username,
        user_display,
    })
}

pub(crate) fn read_entry_for_sql(x: &Row, now: Instant) -> twb_core::rusqlite::Result<Entry> {
    read_row(x, now)
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Entry>> {
    let now = r.now();
    Ok(
        r.query_row(&format!("{SELECT} WHERE t.id = ?1"), [id], |x| {
            read_row(x, now)
        })
        .optional()?,
    )
}

pub fn get(r: &Reader, id: i64) -> Result<Entry> {
    find(r, id)?.ok_or_else(|| Error::not_found("Time entry not found"))
}

/// The active timer of a person (the latest started when the office allows more than one).
pub fn active_timer(r: &Reader, user_id: i64) -> Result<Option<Entry>> {
    let now = r.now();
    Ok(r.query_row(
        &format!(
            "{SELECT} WHERE t.user_id = ?1 AND t.end_time IS NULL ORDER BY t.start_time DESC, t.id DESC LIMIT 1"
        ),
        [user_id],
        |x| read_row(x, now),
    )
    .optional()?)
}

pub fn active_timer_count(r: &Reader, user_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND end_time IS NULL",
        [user_id],
        |x| x.get(0),
    )?)
}

pub fn all_active_timers(r: &Reader) -> Result<Vec<Entry>> {
    let now = r.now();
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE t.end_time IS NULL ORDER BY t.start_time, t.id"
    ))?;
    let rows = q.query_map([], |x| read_row(x, now))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The entry, when this person may see it; else 404.
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<Entry> {
    let entry = get(r, id)?;
    if !rules::may_view(user, entry.user_id) {
        return Err(Error::not_found("Time entry not found"));
    }
    Ok(entry)
}

// ---- helpers for errors, zones and timestamps ----

pub fn bad(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(StatusCode::BAD_REQUEST, code, message)
}

pub fn forbidden(message: impl Into<String>) -> Error {
    Error::new(StatusCode::FORBIDDEN, "access_denied", message)
}

pub fn conflict(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(StatusCode::CONFLICT, code, message)
}

/// A date and time written by a person ("2026-03-04T09:30" local, or RFC 3339). No offset = local.
pub fn parse_instant(raw: &str, tz: twb_core::Tz) -> Result<Instant> {
    let text = raw.trim();
    let wrong = || Error::invalid("Enter a date and time, like 2026-03-04T09:30:00Z.");
    if text.is_empty() {
        return Err(wrong());
    }
    let has_offset = text.ends_with('Z')
        || text.ends_with('z')
        || text
            .get(10..)
            .is_some_and(|rest| rest.contains('+') || rest.contains('-'));
    if has_offset && let Ok(instant) = Instant::parse(text) {
        return Ok(instant);
    }
    let normalized = text.replace(' ', "T");
    let (date_part, time_part) = normalized.split_once('T').ok_or_else(wrong)?;
    let day = Date::parse(date_part.get(..10).unwrap_or(date_part))?;
    let mut parts = time_part.split(':');
    let hour: u32 = parts
        .next()
        .and_then(|v| v.get(..2).and_then(|h| h.parse().ok()))
        .ok_or_else(wrong)?;
    let minute: u32 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(wrong)?;
    let second: u32 = parts
        .next()
        .and_then(|v| v.get(..2))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let time = NaiveTime::from_hms_opt(hour, minute, second).ok_or_else(wrong)?;
    Instant::from_local(day, time, tz)
}

pub fn zone_of(r: &Reader, owner_id: i64) -> Result<twb_core::Tz> {
    match User::load(r, owner_id)? {
        Some(user) => r.zone_of(&user),
        None => r.office_zone(),
    }
}

fn local_date(r: &Reader, owner_id: i64, instant: Instant) -> Result<Date> {
    Ok(instant.date_in(zone_of(r, owner_id)?))
}

/// Is this day closed for this person? The rule is in `twb_approvals`.
pub fn lock_of(
    c: &twb_core::rusqlite::Connection,
    user_id: i64,
    day: Date,
) -> Result<Option<twb_approvals::Lock>> {
    twb_approvals::is_locked(c, user_id, day)
}

/// May this person log time on this project? The rule is in `twb_projects`.
pub fn may_track(
    c: &twb_core::rusqlite::Connection,
    owner: &User,
    project_id: i64,
) -> Result<bool> {
    twb_projects::may_track(c, owner.id, project_id)
}

/// The price lock message of an entry on an invoice.
fn invoice_lock(r: &Reader, entry_id: i64) -> Result<Option<Error>> {
    let found: Option<String> = r
        .query_row(
            "SELECT i.invoice_number FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
             WHERE l.time_entry_id = ?1 AND l.released_at IS NULL ORDER BY l.id LIMIT 1",
            [entry_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.map(|number| {
        conflict(
            "time_entry_invoiced",
            format!(
                "This entry is on invoice {number} and cannot be edited or deleted. Remove it from the draft invoice or cancel the invoice first."
            ),
        )
        .with("invoice_number", number)
    }))
}

/// Is this entry on an active invoice (not released)?
pub fn on_invoice(r: &Reader, entry_id: i64) -> Result<bool> {
    let count: i64 = r.query_row(
        "SELECT count(*) FROM invoice_time_links WHERE time_entry_id = ?1 AND released_at IS NULL",
        [entry_id],
        |x| x.get(0),
    )?;
    Ok(count > 0)
}

struct Target {
    project_id: Option<i64>,
    client_id: Option<i64>,
    task_id: Option<i64>,
    project_billable: Option<bool>,
    client_billable: Option<bool>,
    task_billable: Option<bool>,
}

/// Check the project / client / task of an entry and return what decides its billable flag.
fn check_target(
    r: &Reader,
    owner: &User,
    project_id: Option<i64>,
    client_id: Option<i64>,
    task_id: Option<i64>,
    running: bool,
) -> Result<Target> {
    let mut project_billable = None;
    let mut client_billable = None;
    let mut task_billable = None;
    let client_id = if project_id.is_some() {
        None
    } else {
        client_id
    };

    if let Some(pid) = project_id {
        let row = r
            .query_row(
                "SELECT status, billable FROM projects WHERE id = ?1",
                [pid],
                |x| Ok((x.get::<_, String>(0)?, x.get::<_, bool>(1)?)),
            )
            .optional()?;
        let (status, billable) = row.ok_or_else(|| {
            if running {
                bad("invalid_project", "Invalid project selected")
            } else {
                bad("invalid_project", "Invalid project")
            }
        })?;
        if !may_track(r, owner, pid)? {
            return Err(forbidden("You do not have access to this project"));
        }
        if status == "archived" {
            let text = if running {
                "Cannot start timer for an archived project. Please unarchive the project first."
            } else {
                "Cannot create time entries for an archived project. Please unarchive the project first."
            };
            return Err(bad("project_archived", text));
        }
        if running && status != "active" {
            return Err(bad(
                "project_inactive",
                "Cannot start timer for an inactive project",
            ));
        }
        project_billable = Some(billable);
        let project_client: Option<i64> =
            r.query_row("SELECT client_id FROM projects WHERE id = ?1", [pid], |x| {
                x.get(0)
            })?;
        if let Some(cid) = project_client {
            let cb: Option<Option<bool>> = r
                .query_row("SELECT billable FROM clients WHERE id = ?1", [cid], |x| {
                    x.get(0)
                })
                .optional()?;
            client_billable = cb.flatten();
        }
        if let Some(tid) = task_id {
            let task = r
                .query_row(
                    "SELECT project_id, billable FROM tasks WHERE id = ?1",
                    [tid],
                    |x| Ok((x.get::<_, i64>(0)?, x.get::<_, bool>(1)?)),
                )
                .optional()?;
            match task {
                Some((task_project, billable)) if task_project == pid => {
                    task_billable = Some(billable);
                }
                _ => {
                    let text = if running {
                        "Selected task is invalid for the chosen project"
                    } else {
                        "Invalid task for selected project"
                    };
                    return Err(bad("invalid_task", text));
                }
            }
        }
    } else if let Some(cid) = client_id {
        if task_id.is_some() {
            let text = if running {
                "Tasks can only be selected for project-based timers"
            } else {
                "Tasks can only be assigned to project-based time entries"
            };
            return Err(bad("task_not_allowed", text));
        }
        let row = r
            .query_row(
                "SELECT status, billable FROM clients WHERE id = ?1",
                [cid],
                |x| Ok((x.get::<_, String>(0)?, x.get::<_, bool>(1)?)),
            )
            .optional()?;
        let (status, billable) = match row {
            Some(v) => v,
            None => {
                if running {
                    return Err(bad("invalid_client", "Invalid client selected"));
                }
                return Err(bad("invalid_client", "Invalid client"));
            }
        };
        if running && status != "active" {
            return Err(bad("invalid_client", "Invalid client selected"));
        }
        let allowed = owner.scope(r)?.allows_client(cid);
        if !allowed {
            return Err(forbidden("You do not have access to this client"));
        }
        client_billable = Some(billable);
    } else {
        return Err(bad(
            "missing_project_or_client",
            "Either project or client must be selected",
        ));
    }
    Ok(Target {
        project_id,
        client_id,
        task_id,
        project_billable,
        client_billable,
        task_billable,
    })
}

/// Apply the person's rounding to a finished span: returns start, end and duration in seconds.
fn round_span(
    r: &Reader,
    owner_id: i64,
    start: Instant,
    end: Instant,
    break_seconds: i64,
    rounding: &Rounding,
) -> Result<(Instant, Instant, i64)> {
    if rounding.enabled && rounding.method == Method::Boundary && rounding.minutes > 1 {
        let tz = zone_of(r, owner_id)?;
        let (rs, re) =
            rules::round_entry_boundaries(start.local(tz), end.local(tz), rounding.minutes);
        let new_start = Instant::from_local(Date::from_chrono(rs.date()), rs.time(), tz)?;
        let new_end = Instant::from_local(Date::from_chrono(re.date()), re.time(), tz)?;
        let raw = (new_end.seconds_since(new_start) - break_seconds).max(0);
        let duration = rules::apply_user_rounding(raw, rounding);
        Ok((new_start, new_end, duration))
    } else {
        let raw = (end.seconds_since(start) - break_seconds).max(0);
        Ok((start, end, rules::apply_user_rounding(raw, rounding)))
    }
}

fn trimmed(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn log_summary(entry: &Entry) -> Value {
    json!({
        "id": entry.id,
        "user_id": entry.user_id,
        "project_id": entry.project_id,
        "client_id": entry.client_id,
        "task_id": entry.task_id,
        "work_date": entry.work_date.to_string(),
        "start_time": entry.start_time.to_string(),
        "end_time": entry.end_time.map(|t| t.to_string()),
        "duration_seconds": entry.duration_seconds,
        "break_seconds": entry.break_seconds,
        "notes": entry.notes,
        "tags": entry.tags,
        "source": entry.source,
        "billable": entry.billable,
        "paid": entry.paid,
        "invoice_number": entry.invoice_number,
    })
}

fn entry_name(entry: &Entry) -> String {
    let target = entry
        .project
        .clone()
        .or_else(|| entry.client.clone())
        .unwrap_or_else(|| "Unknown".to_owned());
    match &entry.task {
        Some(task) => format!("{target} - {task}"),
        None => target,
    }
}

// ---- creating an entry (the one public door) ----

/// A new time entry. `end_time` None = a running timer.
#[derive(Debug, Clone)]
pub struct NewEntry {
    /// The owner; None = the person doing it. Another person only for an admin.
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    /// Net worked seconds, when the caller knows them (before the person's rounding).
    pub duration_seconds: Option<i64>,
    pub break_seconds: i64,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub source: String,
    /// None = follow the task, then the project, then the client.
    pub billable: Option<bool>,
    pub paid: bool,
    pub invoice_number: Option<String>,
    pub custom_fields: Option<Value>,
    /// Skip the admin "needs a task" and "needs a description" rules (imports).
    pub skip_requirements: bool,
    pub skip_overlap: bool,
    /// A template that was used (its use is counted).
    pub template_id: Option<i64>,
}

impl NewEntry {
    pub fn new(start_time: Instant) -> NewEntry {
        NewEntry {
            user_id: None,
            project_id: None,
            client_id: None,
            task_id: None,
            start_time,
            end_time: None,
            duration_seconds: None,
            break_seconds: 0,
            notes: None,
            tags: None,
            source: "manual".to_owned(),
            billable: None,
            paid: false,
            invoice_number: None,
            custom_fields: None,
            skip_requirements: false,
            skip_overlap: false,
            template_id: None,
        }
    }
}

/// The owner of a new entry, as the acting person may choose.
fn owner_of(r: &Reader, actor: &User, requested: Option<i64>) -> Result<User> {
    let Some(id) = requested.filter(|id| *id != actor.id) else {
        return Ok(actor.clone());
    };
    if !actor.is_admin {
        return Err(forbidden(
            "Only admins can create time entries for other users",
        ));
    }
    let active: Option<bool> = r
        .query_row("SELECT is_active FROM users WHERE id = ?1", [id], |x| {
            x.get(0)
        })
        .optional()?;
    match active {
        Some(true) => User::load(r, id)?
            .ok_or_else(|| bad("invalid_user", "Selected user is invalid or inactive")),
        _ => Err(bad("invalid_user", "Selected user is invalid or inactive")),
    }
}

/// The one function that creates an entry. Imports, calendars, chat, API and kiosk use it.
pub fn save_entry(tx: &Tx, actor: &User, entry: NewEntry) -> Result<Entry> {
    let owner = owner_of(tx, actor, entry.user_id)?;
    let running = entry.end_time.is_none();
    let source = rules::source_or_manual(Some(&entry.source));
    if running && source != "auto" {
        // Only the timer path makes a running entry.
        return Err(bad(
            "invalid_time_range",
            "End time must be after start time",
        ));
    }
    let target = check_target(
        tx,
        &owner,
        entry.project_id,
        entry.client_id,
        entry.task_id,
        running,
    )?;
    let notes = trimmed(entry.notes);
    if !entry.skip_requirements {
        let req = rules::requirements(tx)?;
        rules::validate_requirements(&req, target.project_id, target.task_id, notes.as_deref())?;
    }

    if running {
        let single: bool = tx.setting("single_active_timer")?;
        if single && active_timer_count(tx, owner.id)? > 0 {
            let active = active_timer(tx, owner.id)?;
            let mut err = conflict(
                "timer_already_running",
                "You already have an active timer. Stop it before starting a new one.",
            )
            .with("error_code", "timer_already_running");
            if let Some(active) = &active {
                err = err.with("timer", serde_json::to_value(active).unwrap_or(Value::Null));
            }
            return Err(err);
        }
        let day = local_date(tx, owner.id, entry.start_time)?;
        if let Some(lock) = lock_of(tx, owner.id, day)? {
            let text = if lock.reason.trim().is_empty() {
                "Timesheet period is closed for this date".to_owned()
            } else {
                lock.reason
            };
            return Err(bad("timesheet_period_locked", text));
        }
        let billable = rules::resolve_default_billable(
            target.client_billable,
            target.project_billable,
            target.task_billable,
            entry.billable,
        );
        let now = tx.now();
        let custom = entry.custom_fields.as_ref().map(Value::to_string);
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, task_id, work_date, start_time, end_time,
                duration_seconds, break_seconds, paused_at, notes, tags, source, billable, paid, invoice_number,
                custom_fields, last_heartbeat_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, 0, NULL, ?7, ?8, ?9, ?10, 0, ?11, ?12, ?6, ?13, ?13)",
            params![
                owner.id,
                target.project_id,
                target.client_id,
                target.task_id,
                day,
                entry.start_time,
                notes,
                trimmed(entry.tags),
                source,
                billable,
                trimmed(entry.invoice_number),
                custom,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        twb_prices::snapshot::pin_new(tx, id)?;
        touch_project(tx, target.project_id)?;
        if let Some(template_id) = entry.template_id {
            use_template(tx, template_id, owner.id)?;
        }
        let saved = get(tx, id)?;
        tx.log(
            Change::created("time_entry", id, entry_name(&saved))
                .describe(format!("Started timer for {}", entry_name(&saved)))
                .after(&log_summary(&saved)),
        )?;
        tx.event_for(
            "time_entry.created",
            json!({
                "id": id, "entry_id": id, "user_id": owner.id,
                "project_id": saved.project_id, "client_id": saved.client_id, "task_id": saved.task_id
            }),
            &owner_audience(owner.id),
        )?;
        tx.event_for(
            "time_entry.started",
            json!({
                "id": id, "entry_id": id, "user_id": owner.id,
                "project_id": saved.project_id, "client_id": saved.client_id, "task_id": saved.task_id,
                "project_name": saved.project, "client_name": saved.client
            }),
            &owner_audience(owner.id),
        )?;
        return Ok(saved);
    }
    let end = entry.end_time.unwrap_or(entry.start_time);
    if end <= entry.start_time {
        return Err(bad(
            "invalid_time_range",
            "End time must be after start time",
        ));
    }
    let break_seconds = entry.break_seconds.max(0);
    let rounding = rules::rounding_for(tx, owner.id)?;
    let (start, end, duration) = if let Some(override_duration) = entry.duration_seconds {
        if override_duration <= 0 {
            return Err(bad("invalid_duration", "Duration must be positive"));
        }
        if rounding.enabled && rounding.method == Method::Boundary && rounding.minutes > 1 {
            let (s, e, _) = round_span(
                tx,
                owner.id,
                entry.start_time,
                end,
                break_seconds,
                &rounding,
            )?;
            let raw = (e.seconds_since(s) - break_seconds).max(0);
            let d = rules::apply_user_rounding(raw, &rounding);
            (s, e, d)
        } else {
            let d = rules::apply_user_rounding(override_duration, &rounding);
            (entry.start_time, end, d)
        }
    } else {
        round_span(
            tx,
            owner.id,
            entry.start_time,
            end,
            break_seconds,
            &rounding,
        )?
    };
    let start_day = local_date(tx, owner.id, start)?;
    let end_day = local_date(tx, owner.id, end)?;
    for day in [start_day, end_day] {
        if let Some(lock) = lock_of(tx, owner.id, day)? {
            let text = if lock.reason.trim().is_empty() {
                "Timesheet period is closed for the selected date range".to_owned()
            } else {
                lock.reason
            };
            return Err(bad("timesheet_period_locked", text));
        }
    }
    if !entry.skip_overlap {
        let overlapping: i64 = tx.query_row(
            "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL
             AND start_time < ?3 AND end_time > ?2",
            params![owner.id, start, end],
            |x| x.get(0),
        )?;
        if overlapping > 0 {
            return Err(bad(
                "overlapping_entry",
                "This time overlaps with an existing entry. Please choose a different time range or edit the existing entry.",
            ));
        }
    }
    let billable = rules::resolve_default_billable(
        target.client_billable,
        target.project_billable,
        target.task_billable,
        entry.billable,
    );
    let paid = entry.paid;
    let invoice_number = if paid {
        trimmed(entry.invoice_number)
    } else {
        None
    };
    let now = tx.now();
    let custom = entry.custom_fields.as_ref().map(Value::to_string);
    tx.execute(
        "INSERT INTO time_entries (user_id, project_id, client_id, task_id, work_date, start_time, end_time,
            duration_seconds, break_seconds, paused_at, notes, tags, source, billable, paid, invoice_number,
            custom_fields, last_heartbeat_at, idle_notified_at, idle_flagged_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?11, ?12, ?13, ?14, ?15, ?16, NULL, NULL, NULL, ?17, ?17)",
        params![
            owner.id,
            target.project_id,
            target.client_id,
            target.task_id,
            start_day,
            start,
            end,
            duration,
            break_seconds,
            notes,
            trimmed(entry.tags),
            source,
            billable,
            paid,
            invoice_number,
            custom,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    twb_prices::snapshot::pin_new(tx, id)?;
    touch_project(tx, target.project_id)?;
    if let Some(template_id) = entry.template_id {
        use_template(tx, template_id, owner.id)?;
    }
    let saved = get(tx, id)?;
    let name = entry_name(&saved);
    tx.log(
        Change::created("time_entry", id, name.clone())
            .describe(format!(
                "Created time entry for {name} - {}",
                saved.duration_formatted
            ))
            .after(&log_summary(&saved)),
    )?;
    tx.event_for(
        "time_entry.created",
        json!({
            "id": id, "entry_id": id, "user_id": owner.id,
            "project_id": saved.project_id, "client_id": saved.client_id, "task_id": saved.task_id
        }),
        &owner_audience(owner.id),
    )?;
    Ok(saved)
}

fn touch_project(tx: &Tx, project_id: Option<i64>) -> Result<()> {
    if let Some(pid) = project_id {
        twb_projects::store::touch_last_used(tx, pid)?;
    }
    Ok(())
}

fn use_template(tx: &Tx, template_id: i64, user_id: i64) -> Result<()> {
    tx.in_tx(
        "time_entry.template_used",
        json!({"id": template_id, "user_id": user_id}),
    )?;
    Ok(())
}

// ---- changing an entry ----

/// What a change may set. None = leave; an empty text clears a text field.
#[derive(Debug, Clone, Default)]
pub struct EntryPatch {
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    /// 0 clears the task.
    pub task_id: Option<i64>,
    pub start_time: Option<Instant>,
    pub end_time: Option<Instant>,
    pub break_seconds: Option<i64>,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub billable: Option<bool>,
    pub paid: Option<bool>,
    pub invoice_number: Option<String>,
    pub source: Option<String>,
    pub custom_fields: Option<Value>,
    pub reason: Option<String>,
    pub expected_updated_at: Option<Instant>,
    pub skip_requirements: bool,
    pub skip_overlap: bool,
}

/// Change an entry. The caller has already checked who may do it; this checks the same rules as creating.
pub fn change_entry(tx: &Tx, actor: &User, id: i64, patch: EntryPatch) -> Result<Entry> {
    let old = get(tx, id)?;
    if !rules::may_edit(actor, old.user_id) {
        return Err(Error::not_found("Time entry not found"));
    }
    // The times, project, client, task and break need `edit_own_time_entries` (old issue #572).
    let patch = if rules::may_edit_schedule(actor, old.user_id) {
        patch
    } else {
        EntryPatch {
            project_id: None,
            client_id: None,
            task_id: None,
            start_time: None,
            end_time: None,
            break_seconds: None,
            ..patch
        }
    };
    if let Some(lock) = invoice_lock(tx, id)? {
        return Err(lock);
    }
    if let Some(expected) = patch.expected_updated_at
        && expected.seconds_since(old.updated_at).abs() > 2
    {
        return Err(Error::conflict(
            "Time entry was modified on the server. Refresh and try again.",
        ));
    }
    if old.is_active && patch.end_time.is_some() {
        return Err(bad(
            "timer_active",
            "Cannot set end_time on active timer. Stop the timer first.",
        ));
    }
    // Non-admins cannot edit an entry in a closed period.
    if !actor.is_admin {
        for day in [
            old.work_date,
            local_date(tx, old.user_id, old.end_time.unwrap_or(old.start_time))?,
        ] {
            if let Some(lock) = lock_of(tx, old.user_id, day)? {
                let text = if lock.reason.trim().is_empty() {
                    "Timesheet period is closed for this entry".to_owned()
                } else {
                    lock.reason
                };
                return Err(bad("timesheet_period_locked", text));
            }
        }
    }
    let owner = User::load(tx, old.user_id)?
        .ok_or_else(|| bad("invalid_user", "The owner of this entry no longer exists"))?;
    let old_key = twb_prices::snapshot::entry_key(tx, id)?;

    // project / client / task
    let mut project_id = old.project_id;
    let mut client_id = old.client_id;
    let mut task_id = old.task_id;
    let mut target_changed = false;
    if let Some(pid) = patch.project_id {
        project_id = Some(pid);
        client_id = None;
        if old.project_id != Some(pid) {
            task_id = None;
        }
        target_changed = true;
    }
    if let Some(cid) = patch.client_id {
        client_id = Some(cid);
        project_id = None;
        task_id = None;
        target_changed = true;
    }
    if let Some(tid) = patch.task_id {
        if tid == 0 {
            task_id = None;
        } else {
            if project_id.is_none() {
                return Err(bad(
                    "task_requires_project",
                    "Task can only be assigned to project-based time entries",
                ));
            }
            task_id = Some(tid);
        }
        target_changed = true;
    }
    let target = if target_changed {
        check_target(tx, &owner, project_id, client_id, task_id, false)?
    } else {
        // Still read billable defaults when billable is asked or times change.
        match check_target(tx, &owner, project_id, client_id, task_id, false) {
            Ok(t) => t,
            Err(e) if e.status.is_server_error() => return Err(e),
            Err(_) => Target {
                project_id,
                client_id,
                task_id,
                project_billable: None,
                client_billable: None,
                task_billable: None,
            },
        }
    };

    let mut notes = old.notes.clone();
    if let Some(n) = &patch.notes {
        notes = trimmed(Some(n.clone()));
    }
    if !patch.skip_requirements {
        let req = rules::requirements(tx)?;
        rules::validate_requirements(&req, project_id, task_id, notes.as_deref())?;
    }

    let start_time = patch.start_time.unwrap_or(old.start_time);
    let end_time = if old.is_active {
        None
    } else {
        Some(
            patch
                .end_time
                .unwrap_or(old.end_time.unwrap_or(old.start_time)),
        )
    };
    let break_seconds = patch.break_seconds.unwrap_or(old.break_seconds).max(0);
    let time_changed =
        patch.start_time.is_some() || patch.end_time.is_some() || patch.break_seconds.is_some();
    let rounding = rules::rounding_for(tx, old.user_id)?;
    let (start_time, end_time, duration) = match end_time {
        Some(end) => {
            if end <= start_time {
                return Err(bad(
                    "invalid_time_range",
                    "End time must be after start time",
                ));
            }
            if time_changed {
                let (s, e, d) =
                    round_span(tx, old.user_id, start_time, end, break_seconds, &rounding)?;
                (s, Some(e), Some(d))
            } else {
                (start_time, Some(end), old.duration_seconds)
            }
        }
        None => (start_time, None, None),
    };
    let work_date = local_date(tx, old.user_id, start_time)?;
    if !actor.is_admin && (patch.start_time.is_some() || patch.end_time.is_some()) {
        for day in [
            work_date,
            local_date(tx, old.user_id, end_time.unwrap_or(start_time))?,
        ] {
            if let Some(lock) = lock_of(tx, old.user_id, day)? {
                let text = if lock.reason.trim().is_empty() {
                    "Timesheet period is closed for this entry".to_owned()
                } else {
                    lock.reason
                };
                return Err(bad("timesheet_period_locked", text));
            }
        }
    }
    if !old.is_active && time_changed && !patch.skip_overlap {
        let overlapping: i64 = tx.query_row(
            "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND id <> ?2 AND end_time IS NOT NULL
             AND start_time < ?4 AND end_time > ?3",
            params![old.user_id, id, start_time, end_time.unwrap_or(start_time)],
            |x| x.get(0),
        )?;
        if overlapping > 0 {
            return Err(bad(
                "overlapping_entry",
                "This time overlaps with an existing entry. Please choose a different time range.",
            ));
        }
    }

    let mut billable = old.billable;
    if let Some(b) = patch.billable {
        billable = rules::resolve_default_billable(
            target.client_billable,
            target.project_billable,
            target.task_billable,
            Some(b),
        );
    } else if target_changed {
        billable = rules::resolve_default_billable(
            target.client_billable,
            target.project_billable,
            target.task_billable,
            None,
        );
    }
    let mut paid = patch.paid.unwrap_or(old.paid);
    if !paid {
        // marking unpaid clears the invoice reference
    }
    let mut invoice_number = if paid {
        match &patch.invoice_number {
            Some(s) => trimmed(Some(s.clone())),
            None => old.invoice_number.clone(),
        }
    } else {
        None
    };
    if patch.paid == Some(false) {
        invoice_number = None;
        paid = false;
    }
    let tags = match &patch.tags {
        Some(t) => trimmed(Some(t.clone())),
        None => old.tags.clone(),
    };
    let source = match &patch.source {
        Some(s) if rules::SOURCES.contains(&s.as_str()) => s.clone(),
        _ => old.source.clone(),
    };
    let custom = patch.custom_fields.as_ref().map(|v| v.to_string());
    let now = tx.now();
    tx.execute(
        "UPDATE time_entries SET project_id = ?1, client_id = ?2, task_id = ?3, work_date = ?4,
            start_time = ?5, end_time = ?6, duration_seconds = ?7, break_seconds = ?8, notes = ?9, tags = ?10,
            source = ?11, billable = ?12, paid = ?13, invoice_number = ?14,
            custom_fields = coalesce(?15, custom_fields),
            idle_notified_at = CASE WHEN ?16 THEN NULL ELSE idle_notified_at END,
            idle_flagged_at = CASE WHEN ?16 THEN NULL ELSE idle_flagged_at END,
            updated_at = ?17
         WHERE id = ?18",
        params![
            project_id,
            client_id,
            task_id,
            work_date,
            start_time,
            end_time,
            duration,
            break_seconds,
            notes,
            tags,
            source,
            billable,
            paid,
            invoice_number,
            custom,
            end_time.is_some(),
            now,
            id
        ],
    )?;
    twb_prices::snapshot::pin_changed(tx, id, &old_key)?;
    if target_changed {
        touch_project(tx, project_id)?;
    }
    let saved = get(tx, id)?;
    let name = entry_name(&saved);
    let mut change = Change::updated("time_entry", id, name)
        .describe(format!("Updated time entry for {}", entry_name(&saved)))
        .before(&log_summary(&old))
        .after(&log_summary(&saved));
    if let Some(reason) = patch.reason.filter(|r| !r.trim().is_empty()) {
        change = change.describe(format!(
            "Updated time entry for {} - {}",
            entry_name(&saved),
            reason.trim()
        ));
    }
    tx.log(change)?;
    tx.event_for(
        "time_entry.updated",
        json!({
            "id": id, "entry_id": id, "user_id": saved.user_id,
            "project_id": saved.project_id, "client_id": saved.client_id, "task_id": saved.task_id
        }),
        &owner_audience(saved.user_id),
    )?;
    Ok(saved)
}

/// Delete an entry (not a running timer, not one on an invoice).
pub fn delete_entry(tx: &Tx, actor: &User, id: i64, reason: Option<&str>) -> Result<Entry> {
    let entry = get(tx, id)?;
    if !rules::may_delete(actor, entry.user_id) {
        return Err(Error::not_found("Time entry not found"));
    }
    if let Some(lock) = invoice_lock(tx, id)? {
        return Err(lock);
    }
    if !actor.is_admin
        && let Some(lock) = lock_of(tx, entry.user_id, entry.work_date)?
    {
        let text = if lock.reason.trim().is_empty() {
            "Timesheet period is closed for this entry".to_owned()
        } else {
            lock.reason
        };
        return Err(bad("timesheet_period_locked", text));
    }
    if entry.is_active {
        return Err(bad(
            "timer_active",
            "Cannot delete active time entry. Stop the timer first.",
        ));
    }
    twb_approvals::store::delete_for_entry(tx, id)?;
    tx.execute("DELETE FROM time_entries WHERE id = ?1", [id])?;
    let name = entry_name(&entry);
    let mut text = format!(
        "Deleted time entry for {name} - {}",
        entry.duration_formatted
    );
    if let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) {
        text = format!("{text} ({reason})");
    }
    tx.log(
        Change::deleted("time_entry", id, name)
            .describe(text)
            .before(&log_summary(&entry)),
    )?;
    tx.event_for(
        "time_entry.deleted",
        json!({
            "id": id, "entry_id": id, "user_id": entry.user_id,
            "project_id": entry.project_id, "client_id": entry.client_id
        }),
        &owner_audience(entry.user_id),
    )?;
    Ok(entry)
}

// ---- moving a task's hours ----

/// What moving a task's hours did: how many moved to the new project and how many stayed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MovedHours {
    pub moved: i64,
    pub stayed: i64,
}

/// Move a task's open hours to `new_project_id` and save their new price.
///
/// Hours on a sent bill (or marked paid) and hours in a closed timesheet week stay where they are.
/// The caller (the tasks area) runs this in the same transaction as the task change.
pub fn move_task_hours(tx: &Tx, task_id: i64, new_project_id: i64) -> Result<MovedHours> {
    let rows: Vec<(i64, i64, Date, bool, bool)> = {
        let mut q = tx.prepare(
            "SELECT t.id, t.user_id, t.work_date, coalesce(t.paid, 0) = 1,
                EXISTS (SELECT 1 FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
                        WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.status <> 'draft')
             FROM time_entries t WHERE t.task_id = ?1 ORDER BY t.id",
        )?;
        let mapped = q.query_map([task_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?;
        mapped.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let mut moved_ids = Vec::new();
    let mut stayed = 0i64;
    for (id, user_id, work_date, paid, on_sent_bill) in rows {
        if paid || on_sent_bill || twb_approvals::is_locked(tx, user_id, work_date)?.is_some() {
            stayed += 1;
        } else {
            moved_ids.push(id);
        }
    }
    if !moved_ids.is_empty() {
        let now = tx.now();
        for id in &moved_ids {
            tx.execute(
                "UPDATE time_entries SET project_id = ?1, client_id = NULL, updated_at = ?2 WHERE id = ?3",
                params![new_project_id, now, id],
            )?;
        }
        twb_prices::snapshot::pin_moved(tx, &moved_ids)?;
    }
    Ok(MovedHours {
        moved: moved_ids.len() as i64,
        stayed,
    })
}

// ---- timers ----

/// Start a timer for the acting person.
#[allow(clippy::too_many_arguments)]
pub fn start_timer(
    tx: &Tx,
    actor: &User,
    project_id: Option<i64>,
    client_id: Option<i64>,
    task_id: Option<i64>,
    notes: Option<String>,
    template_id: Option<i64>,
    start_override: Option<&str>,
) -> Result<Entry> {
    let now = tx.now();
    let tz = zone_of(tx, actor.id)?;
    let mut project_id = project_id;
    let mut task_id = task_id;
    let mut notes = notes;
    let mut tags = None;
    let mut billable = None;
    let mut template_id_used = template_id;
    if let Some(tid) = template_id {
        let row = tx
            .query_row(
                "SELECT project_id, task_id, default_notes, tags, billable FROM time_entry_templates WHERE id = ?1 AND user_id = ?2",
                params![tid, actor.id],
                |x| {
                    Ok((
                        x.get::<_, Option<i64>>(0)?,
                        x.get::<_, Option<i64>>(1)?,
                        x.get::<_, Option<String>>(2)?,
                        x.get::<_, Option<String>>(3)?,
                        x.get::<_, bool>(4)?,
                    ))
                },
            )
            .optional()?;
        if let Some((tp, tt, tn, ttags, tbillable)) = row {
            if project_id.is_none() {
                project_id = tp;
            }
            if task_id.is_none() {
                task_id = tt;
            }
            if notes.as_deref().map(str::trim).unwrap_or("").is_empty() {
                notes = tn;
            }
            tags = ttags;
            billable = Some(tbillable);
            template_id_used = Some(tid);
        } else {
            template_id_used = None;
        }
    }
    let mut start = now;
    if let Some(raw) = start_override.map(str::trim).filter(|s| !s.is_empty()) {
        let parsed =
            parse_instant(raw, tz).map_err(|_| bad("invalid_start_time", "Invalid start time"))?;
        if parsed > now {
            return Err(bad(
                "invalid_start_time",
                "Start time cannot be in the future",
            ));
        }
        if parsed < now.add_seconds(-24 * 3600) {
            return Err(bad(
                "invalid_start_time",
                "Start time cannot be more than 24 hours in the past",
            ));
        }
        start = parsed;
    }
    let mut entry = NewEntry::new(start);
    entry.project_id = project_id;
    entry.client_id = client_id;
    entry.task_id = task_id;
    entry.notes = notes;
    entry.tags = tags;
    entry.source = "auto".to_owned();
    entry.billable = billable;
    entry.template_id = template_id_used;
    save_entry(tx, actor, entry)
}

/// Stop the acting person's active timer (at `stop_time` when given).
pub fn stop_timer(
    tx: &Tx,
    actor: &User,
    entry_id: Option<i64>,
    stop_time: Option<Instant>,
) -> Result<Entry> {
    let entry = match entry_id {
        Some(id) => get(tx, id)?,
        None => active_timer(tx, actor.id)?
            .ok_or_else(|| bad("no_active_timer", "No active timer to stop"))?,
    };
    if entry.user_id != actor.id && !actor.is_admin {
        return Err(forbidden("You can only stop your own timer"));
    }
    if !entry.is_active {
        return Err(bad("timer_already_stopped", "Timer is already stopped"));
    }
    let now = tx.now();
    let mut stop_at = stop_time.unwrap_or(now);
    if stop_time.is_some() {
        if stop_at <= entry.start_time {
            return Err(bad(
                "invalid_stop_time",
                "stop_time must be after start time",
            ));
        }
        if stop_at > now {
            stop_at = now;
        }
    }
    let rounding = rules::rounding_for(tx, entry.user_id)?;
    let (start, end, duration) = round_span(
        tx,
        entry.user_id,
        entry.start_time,
        stop_at,
        entry.break_seconds,
        &rounding,
    )?;
    let work_date = local_date(tx, entry.user_id, start)?;
    tx.execute(
        "UPDATE time_entries SET start_time = ?1, end_time = ?2, duration_seconds = ?3, work_date = ?4,
            idle_notified_at = NULL, idle_flagged_at = NULL, updated_at = ?5 WHERE id = ?6",
        params![start, end, duration, work_date, now, entry.id],
    )?;
    let old_key = twb_prices::snapshot::EntryKey {
        user_id: entry.user_id,
        project_id: entry.project_id,
        client_id: entry.client_id,
        task_id: entry.task_id,
        work_date: entry.work_date,
    };
    twb_prices::snapshot::pin_changed(tx, entry.id, &old_key)?;
    let saved = get(tx, entry.id)?;
    let name = entry_name(&saved);
    tx.log(
        Change::updated("time_entry", saved.id, name.clone())
            .describe(format!(
                "Stopped timer for {name} - {}",
                saved.duration_formatted
            ))
            .before(&log_summary(&entry))
            .after(&log_summary(&saved)),
    )?;
    tx.event_for(
        "time_entry.stopped",
        json!({
            "id": saved.id, "entry_id": saved.id, "user_id": saved.user_id,
            "project_id": saved.project_id, "client_id": saved.client_id,
            "duration": saved.duration_formatted
        }),
        &owner_audience(saved.user_id),
    )?;
    tx.event_for(
        "time_entry.updated",
        json!({"id": saved.id, "entry_id": saved.id, "user_id": saved.user_id}),
        &owner_audience(saved.user_id),
    )?;
    Ok(saved)
}

pub fn pause_timer(tx: &Tx, actor: &User) -> Result<Entry> {
    let entry = active_timer(tx, actor.id)?
        .ok_or_else(|| bad("no_active_timer", "No active timer found"))?;
    if entry.paused {
        return Err(bad("invalid_state", "Timer is already paused"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE time_entries SET paused_at = ?1, idle_notified_at = NULL, idle_flagged_at = NULL, updated_at = ?1 WHERE id = ?2",
        params![now, entry.id],
    )?;
    let saved = get(tx, entry.id)?;
    tx.log(Change::updated("time_entry", saved.id, entry_name(&saved)).describe("Paused timer"))?;
    tx.event_for(
        "time_entry.updated",
        json!({"id": saved.id, "entry_id": saved.id, "user_id": saved.user_id}),
        &owner_audience(saved.user_id),
    )?;
    Ok(saved)
}

pub fn resume_timer(tx: &Tx, actor: &User) -> Result<Entry> {
    let entry = active_timer(tx, actor.id)?
        .ok_or_else(|| bad("no_active_timer", "No active timer found"))?;
    let Some(paused_at) = entry.paused_at else {
        return Err(bad("invalid_state", "Timer is not paused"));
    };
    let now = tx.now();
    let added = now.seconds_since(paused_at).max(0);
    tx.execute(
        "UPDATE time_entries SET paused_at = NULL, break_seconds = coalesce(break_seconds, 0) + ?1, updated_at = ?2 WHERE id = ?3",
        params![added, now, entry.id],
    )?;
    let saved = get(tx, entry.id)?;
    tx.log(Change::updated("time_entry", saved.id, entry_name(&saved)).describe("Resumed timer"))?;
    tx.event_for(
        "time_entry.updated",
        json!({"id": saved.id, "entry_id": saved.id, "user_id": saved.user_id}),
        &owner_audience(saved.user_id),
    )?;
    Ok(saved)
}

pub fn heartbeat(tx: &Tx, actor: &User) -> Result<()> {
    let entry =
        active_timer(tx, actor.id)?.ok_or_else(|| bad("no_active_timer", "No active timer"))?;
    if !entry.is_active {
        return Err(bad("heartbeat_failed", "Cannot heartbeat a stopped timer"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE time_entries SET last_heartbeat_at = ?1, idle_notified_at = NULL, idle_flagged_at = NULL, updated_at = ?1 WHERE id = ?2",
        params![now, entry.id],
    )?;
    Ok(())
}

/// Resolve the idle needs-review flag: continue, keep (stop now or at end_time) or trim.
pub fn review_timer(
    tx: &Tx,
    actor: &User,
    action: &str,
    end_time: Option<&str>,
) -> Result<(bool, Option<Entry>)> {
    let action = action.trim().to_ascii_lowercase();
    if !["trim", "keep", "continue"].contains(&action.as_str()) {
        return Err(bad(
            "invalid_action",
            "action must be trim, keep or continue",
        ));
    }
    let entry =
        active_timer(tx, actor.id)?.ok_or_else(|| bad("no_active_timer", "No active timer"))?;
    let now = tx.now();
    if action == "continue" {
        tx.execute(
            "UPDATE time_entries SET idle_notified_at = NULL, idle_flagged_at = NULL, last_heartbeat_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, entry.id],
        )?;
        tx.event_for(
            "time_entry.idle_prompt_resolved",
            json!({"id": entry.id, "entry_id": entry.id, "user_id": entry.user_id, "answer": "continue", "stopped": false}),
            &owner_audience(entry.user_id),
        )?;
        return Ok((false, None));
    }
    let stop_at = if action == "keep" {
        match end_time.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => {
                let tz = zone_of(tx, entry.user_id)?;
                let parsed = parse_instant(raw, tz)
                    .map_err(|_| bad("invalid_end_time", "invalid end_time"))?;
                if parsed <= entry.start_time {
                    return Err(bad("invalid_end_time", "end_time must be after start_time"));
                }
                parsed
            }
            None => now,
        }
    } else {
        let idle_minutes: i64 = tx.setting("idle_timeout_minutes")?;
        rules::idle_credited_stop_time(entry.last_heartbeat_at, entry.start_time, now, idle_minutes)
    };
    let stopped = stop_entry_at(tx, &entry, stop_at)?;
    tx.event_for(
        "time_entry.idle_prompt_resolved",
        json!({"id": entry.id, "entry_id": entry.id, "user_id": entry.user_id, "answer": action, "stopped": true}),
        &owner_audience(entry.user_id),
    )?;
    Ok((true, Some(stopped)))
}

/// Stop an active entry at a given moment (used by review, idle answer and the idle job).
pub(crate) fn stop_entry_at(tx: &Tx, entry: &Entry, stop_at: Instant) -> Result<Entry> {
    let rounding = rules::rounding_for(tx, entry.user_id)?;
    let (start, end, duration) = round_span(
        tx,
        entry.user_id,
        entry.start_time,
        stop_at,
        entry.break_seconds,
        &rounding,
    )?;
    let now = tx.now();
    let work_date = local_date(tx, entry.user_id, start)?;
    tx.execute(
        "UPDATE time_entries SET start_time = ?1, end_time = ?2, duration_seconds = ?3, work_date = ?4,
            paused_at = NULL, idle_notified_at = NULL, idle_flagged_at = NULL, updated_at = ?5 WHERE id = ?6",
        params![start, end, duration, work_date, now, entry.id],
    )?;
    let old_key = twb_prices::snapshot::EntryKey {
        user_id: entry.user_id,
        project_id: entry.project_id,
        client_id: entry.client_id,
        task_id: entry.task_id,
        work_date: entry.work_date,
    };
    twb_prices::snapshot::pin_changed(tx, entry.id, &old_key)?;
    let saved = get(tx, entry.id)?;
    let name = entry_name(&saved);
    tx.log(
        Change::updated("time_entry", saved.id, name.clone())
            .describe(format!(
                "Stopped timer for {name} - {}",
                saved.duration_formatted
            ))
            .before(&log_summary(entry))
            .after(&log_summary(&saved)),
    )?;
    tx.event_for(
        "time_entry.stopped",
        json!({
            "id": saved.id, "entry_id": saved.id, "user_id": saved.user_id,
            "project_id": saved.project_id, "client_id": saved.client_id,
            "duration": saved.duration_formatted
        }),
        &owner_audience(saved.user_id),
    )?;
    tx.event_for(
        "time_entry.updated",
        json!({"id": saved.id, "entry_id": saved.id, "user_id": saved.user_id}),
        &owner_audience(saved.user_id),
    )?;
    Ok(saved)
}

/// The answer to the "Still working?" prompt. The first device to answer wins.
pub fn idle_response(
    tx: &Tx,
    actor: &User,
    answer: &str,
    notified_at: Option<&str>,
) -> Result<(bool, bool, Option<Entry>)> {
    let answer = answer.trim().to_ascii_lowercase();
    if !["yes", "stop", "trim"].contains(&answer.as_str()) {
        return Err(bad("invalid_action", "answer must be yes, stop or trim"));
    }
    let entry =
        active_timer(tx, actor.id)?.ok_or_else(|| bad("no_active_timer", "No active timer"))?;
    if let Some(token_raw) = notified_at.map(str::trim).filter(|s| !s.is_empty()) {
        let tz = zone_of(tx, actor.id)?;
        if let Ok(token) = parse_instant(token_raw, tz) {
            match entry.idle_notified_at {
                None => return Ok((true, false, None)),
                Some(current) if (current.unix() - token.unix()).abs() > 5 => {
                    return Ok((true, false, None));
                }
                _ => {}
            }
        }
    }
    let now = tx.now();
    if answer == "yes" {
        tx.execute(
            "UPDATE time_entries SET last_heartbeat_at = ?1, idle_notified_at = NULL, idle_flagged_at = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, entry.id],
        )?;
        tx.event_for(
            "time_entry.idle_prompt_resolved",
            json!({"id": entry.id, "entry_id": entry.id, "user_id": entry.user_id, "notified_at": notified_at, "answer": "yes", "stopped": false}),
            &owner_audience(entry.user_id),
        )?;
        return Ok((false, false, None));
    }
    let stop_at = if answer == "trim" {
        let idle_minutes: i64 = tx.setting("idle_timeout_minutes")?;
        rules::idle_credited_stop_time(entry.last_heartbeat_at, entry.start_time, now, idle_minutes)
    } else {
        now
    };
    let stopped = stop_entry_at(tx, &entry, stop_at)?;
    tx.event_for(
        "time_entry.idle_prompt_resolved",
        json!({"id": entry.id, "entry_id": entry.id, "user_id": entry.user_id, "notified_at": notified_at, "answer": answer, "stopped": true}),
        &owner_audience(entry.user_id),
    )?;
    if answer == "trim" {
        // The review flag stays cleared.
    }
    Ok((false, true, Some(stopped)))
}

/// Move the active timer's start back or forward by minutes (positive = add time to the start).
pub fn adjust_timer(tx: &Tx, actor: &User, delta_minutes: i64) -> Result<Entry> {
    let entry = active_timer(tx, actor.id)?
        .ok_or_else(|| bad("no_active_timer", "No active timer to adjust"))?;
    if delta_minutes == 0 {
        return Ok(entry);
    }
    let delta = delta_minutes.clamp(-240, 240);
    let now = tx.now();
    let mut new_start = entry.start_time.add_seconds(-delta * 60);
    if new_start > now {
        new_start = now;
    }
    let new_day = local_date(tx, entry.user_id, new_start)?;
    if !actor.is_admin
        && let Some(lock) = lock_of(tx, entry.user_id, new_day)?
    {
        let text = if lock.reason.trim().is_empty() {
            "Timesheet period is closed for this date".to_owned()
        } else {
            lock.reason
        };
        return Err(bad("timesheet_period_locked", text));
    }
    tx.execute(
        "UPDATE time_entries SET start_time = ?1, work_date = ?2, updated_at = ?3 WHERE id = ?4",
        params![new_start, new_day, now, entry.id],
    )?;
    let saved = get(tx, entry.id)?;
    let old_key = twb_prices::snapshot::EntryKey {
        user_id: entry.user_id,
        project_id: entry.project_id,
        client_id: entry.client_id,
        task_id: entry.task_id,
        work_date: entry.work_date,
    };
    twb_prices::snapshot::pin_changed(tx, entry.id, &old_key)?;
    tx.log(
        Change::updated("time_entry", saved.id, entry_name(&saved))
            .describe("Adjusted timer start"),
    )?;
    Ok(saved)
}

/// Set the active timer's start to an exact date and time (no future, at most 24 hours back).
pub fn set_timer_start(tx: &Tx, actor: &User, start_raw: &str) -> Result<Entry> {
    let entry = active_timer(tx, actor.id)?
        .ok_or_else(|| bad("no_active_timer", "No active timer to adjust"))?;
    let now = tx.now();
    let tz = zone_of(tx, entry.user_id)?;
    let parsed = parse_instant(start_raw, tz)
        .map_err(|_| bad("invalid_start_time", "Invalid start time"))?;
    if parsed > now {
        return Err(bad(
            "invalid_start_time",
            "Start time cannot be in the future",
        ));
    }
    if parsed < now.add_seconds(-24 * 3600) {
        return Err(bad(
            "invalid_start_time",
            "Start time cannot be more than 24 hours in the past",
        ));
    }
    let new_day = local_date(tx, entry.user_id, parsed)?;
    if !actor.is_admin
        && let Some(lock) = lock_of(tx, entry.user_id, new_day)?
    {
        let text = if lock.reason.trim().is_empty() {
            "Timesheet period is closed for this date".to_owned()
        } else {
            lock.reason
        };
        return Err(bad("timesheet_period_locked", text));
    }
    tx.execute(
        "UPDATE time_entries SET start_time = ?1, work_date = ?2, updated_at = ?3 WHERE id = ?4",
        params![parsed, new_day, now, entry.id],
    )?;
    let saved = get(tx, entry.id)?;
    let old_key = twb_prices::snapshot::EntryKey {
        user_id: entry.user_id,
        project_id: entry.project_id,
        client_id: entry.client_id,
        task_id: entry.task_id,
        work_date: entry.work_date,
    };
    twb_prices::snapshot::pin_changed(tx, entry.id, &old_key)?;
    tx.log(
        Change::updated("time_entry", saved.id, entry_name(&saved))
            .describe("Set timer start time"),
    )?;
    Ok(saved)
}

/// Switch the running timer to another project.
pub fn switch_project(tx: &Tx, actor: &User, project_id: i64) -> Result<(Entry, String)> {
    let entry = active_timer(tx, actor.id)?
        .ok_or_else(|| bad("no_active_timer", "No active timer to switch"))?;
    if entry.project_id == Some(project_id) {
        let name = entry.project.clone().unwrap_or_default();
        return Ok((entry, name));
    }
    let owner = User::load(tx, entry.user_id)?
        .ok_or_else(|| bad("invalid_user", "The owner of this entry no longer exists"))?;
    if !may_track(tx, &owner, project_id)? {
        return Err(forbidden("You do not have access to this project"));
    }
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT status, name FROM projects WHERE id = ?1",
            [project_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let Some((status, name)) = row else {
        return Err(bad("invalid_project", "Invalid project selected"));
    };
    if status != "active" {
        return Err(bad(
            "project_inactive",
            "Cannot start timer for an inactive project",
        ));
    }
    let old_key = twb_prices::snapshot::entry_key(tx, entry.id)?;
    let now = tx.now();
    tx.execute(
        "UPDATE time_entries SET project_id = ?1, client_id = NULL, task_id = NULL, updated_at = ?2 WHERE id = ?3",
        params![project_id, now, entry.id],
    )?;
    twb_prices::snapshot::pin_changed(tx, entry.id, &old_key)?;
    let saved = get(tx, entry.id)?;
    tx.log(
        Change::updated("time_entry", saved.id, entry_name(&saved))
            .describe("Switched timer project"),
    )?;
    tx.event_for(
        "time_entry.updated",
        json!({"id": saved.id, "entry_id": saved.id, "user_id": saved.user_id}),
        &owner_audience(saved.user_id),
    )?;
    Ok((saved, name))
}

// ---- bulk actions ----

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct BulkResult {
    pub affected: i64,
    pub affected_ids: Vec<i64>,
    pub skipped: i64,
    pub skipped_reasons: BTreeMap<String, i64>,
}

pub const SKIP_TIMER_RUNNING: &str = "timer_running";
pub const SKIP_ALREADY_INVOICED: &str = "already_invoiced";
pub const SKIP_INVALID_VALUE: &str = "invalid_value";
pub const BULK_ACTIONS: &[&str] = &[
    "delete",
    "set_billable",
    "set_paid",
    "add_tag",
    "remove_tag",
    "set_project",
    "set_task",
];

/// Apply a bulk action to entries (same rules as the old `apply_bulk_time_entry_actions`).
pub fn bulk_action(
    tx: &Tx,
    actor: &User,
    ids: &[i64],
    action: &str,
    value: Option<&Value>,
) -> Result<BulkResult> {
    if ids.is_empty() {
        return Err(bad("invalid_ids", "entry_ids must be a non-empty list"));
    }
    if !BULK_ACTIONS.contains(&action) {
        return Err(bad("unsupported_action", "Unsupported action"));
    }
    let mut entries = Vec::new();
    for id in ids {
        if let Some(e) = find(tx, *id)? {
            entries.push(e);
        }
    }
    if entries.is_empty() {
        return Err(Error::not_found("No entries found"));
    }
    if !actor.is_admin {
        let needed = if action == "delete" {
            "delete_all_time_entries"
        } else {
            "edit_all_time_entries"
        };
        for e in &entries {
            if e.user_id != actor.id && !actor.can(needed) {
                return Err(forbidden("Access denied for one or more entries"));
            }
        }
    }
    let mut result = BulkResult::default();
    let skip = |r: &str, result: &mut BulkResult| {
        *result.skipped_reasons.entry(r.to_owned()).or_insert(0) += 1;
    };
    if action == "add_tag" || action == "remove_tag" {
        let tag = value.and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
        if tag.is_empty() {
            return Err(bad("invalid_value", "Tag value is required"));
        }
    }
    let project_row: Option<(i64, Option<i64>, String)> = if action == "set_project" {
        let pid = value
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .ok_or_else(|| bad("invalid_value", "project_id value is required"))?;
        let row = tx
            .query_row(
                "SELECT id, client_id, name FROM projects WHERE id = ?1",
                [pid],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        Some(row.ok_or_else(|| Error::not_found("Project not found"))?)
    } else {
        None
    };
    let task_row: Option<(i64, i64)> = if action == "set_task" {
        if value.is_none_or(|v| v.is_null() || v.as_str() == Some("") || v.as_bool() == Some(false))
        {
            None
        } else {
            let tid = value
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .ok_or_else(|| bad("invalid_value", "task_id value is required"))?;
            let row = tx
                .query_row(
                    "SELECT id, project_id FROM tasks WHERE id = ?1",
                    [tid],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?;
            Some(row.ok_or_else(|| Error::not_found("Task not found"))?)
        }
    } else {
        None
    };
    let clear_task = action == "set_task" && task_row.is_none();
    let now = tx.now();
    for e in &entries {
        if e.is_active {
            skip(SKIP_TIMER_RUNNING, &mut result);
            continue;
        }
        if on_invoice(tx, e.id)? {
            skip(SKIP_ALREADY_INVOICED, &mut result);
            continue;
        }
        match action {
            "delete" => {
                twb_approvals::store::delete_for_entry(tx, e.id)?;
                tx.execute("DELETE FROM time_entries WHERE id = ?1", [e.id])?;
                let name = entry_name(e);
                tx.log(
                    Change::deleted("time_entry", e.id, name)
                        .describe(format!(
                            "Deleted time entry for {} - {}",
                            entry_name(e),
                            e.duration_formatted
                        ))
                        .before(&log_summary(e)),
                )?;
                tx.event_for(
                    "time_entry.deleted",
                    json!({"id": e.id, "entry_id": e.id, "user_id": e.user_id}),
                    &owner_audience(e.user_id),
                )?;
            }
            "set_billable" => {
                if e.paid {
                    skip(SKIP_ALREADY_INVOICED, &mut result);
                    continue;
                }
                let wanted = value
                    .as_ref()
                    .and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s == "true")))
                    .unwrap_or(false);
                tx.execute(
                    "UPDATE time_entries SET billable = ?1, updated_at = ?2 WHERE id = ?3",
                    params![wanted, now, e.id],
                )?;
                log_bulk_update(
                    tx,
                    e,
                    &format!(
                        "Marked time entry as {}",
                        if wanted { "billable" } else { "non-billable" }
                    ),
                )?;
            }
            "set_paid" => {
                let wanted = value
                    .as_ref()
                    .and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s == "true")))
                    .unwrap_or(false);
                if wanted {
                    tx.execute(
                        "UPDATE time_entries SET paid = 1, updated_at = ?1 WHERE id = ?2",
                        params![now, e.id],
                    )?;
                } else {
                    tx.execute(
                        "UPDATE time_entries SET paid = 0, invoice_number = NULL, updated_at = ?1 WHERE id = ?2",
                        params![now, e.id],
                    )?;
                }
                log_bulk_update(
                    tx,
                    e,
                    &format!(
                        "Marked time entry as {}",
                        if wanted { "paid" } else { "unpaid" }
                    ),
                )?;
            }
            "set_project" => {
                if e.paid {
                    skip(SKIP_ALREADY_INVOICED, &mut result);
                    continue;
                }
                let (pid, cid, _) = project_row.as_ref().unwrap();
                let old_key = twb_prices::snapshot::entry_key(tx, e.id)?;
                let new_task = if let Some(tid) = e.task_id {
                    let tp: Option<i64> = tx
                        .query_row("SELECT project_id FROM tasks WHERE id = ?1", [tid], |x| {
                            x.get(0)
                        })
                        .optional()?;
                    if tp == Some(*pid) { Some(tid) } else { None }
                } else {
                    None
                };
                tx.execute(
                    "UPDATE time_entries SET project_id = ?1, client_id = ?2, task_id = ?3, updated_at = ?4 WHERE id = ?5",
                    params![pid, cid, new_task, now, e.id],
                )?;
                twb_prices::snapshot::pin_changed(tx, e.id, &old_key)?;
                log_bulk_update(tx, e, "Changed the project of time entry")?;
            }
            "set_task" => {
                if e.paid {
                    skip(SKIP_ALREADY_INVOICED, &mut result);
                    continue;
                }
                let old_key = twb_prices::snapshot::entry_key(tx, e.id)?;
                if clear_task {
                    tx.execute(
                        "UPDATE time_entries SET task_id = NULL, updated_at = ?1 WHERE id = ?2",
                        params![now, e.id],
                    )?;
                } else {
                    let (tid, tproject) = task_row.as_ref().unwrap();
                    if e.project_id != Some(*tproject) {
                        skip(SKIP_INVALID_VALUE, &mut result);
                        continue;
                    }
                    tx.execute(
                        "UPDATE time_entries SET task_id = ?1, updated_at = ?2 WHERE id = ?3",
                        params![tid, now, e.id],
                    )?;
                }
                twb_prices::snapshot::pin_changed(tx, e.id, &old_key)?;
                log_bulk_update(tx, e, "Changed the task of time entry")?;
            }
            "add_tag" | "remove_tag" => {
                let tag = value.and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
                let mut tags: Vec<String> = e.tag_list.clone();
                if action == "add_tag" {
                    if !tags.iter().any(|t| t == tag) {
                        tags.push(tag.to_owned());
                    }
                    tags.sort();
                } else {
                    tags.retain(|t| t != tag);
                }
                let text = if tags.is_empty() {
                    None
                } else {
                    Some(tags.join(", "))
                };
                tx.execute(
                    "UPDATE time_entries SET tags = ?1, updated_at = ?2 WHERE id = ?3",
                    params![text, now, e.id],
                )?;
                log_bulk_update(tx, e, "Changed the tags of time entry")?;
            }
            _ => {}
        }
        result.affected_ids.push(e.id);
        tx.event_for(
            "time_entry.updated",
            json!({"id": e.id, "entry_id": e.id, "user_id": e.user_id}),
            &owner_audience(e.user_id),
        )?;
    }
    result.affected = result.affected_ids.len() as i64;
    result.skipped = result.skipped_reasons.values().sum();
    if result.affected == 0 {
        let reasons: Vec<&String> = result.skipped_reasons.keys().collect();
        let message = if reasons.len() == 1 && reasons[0] == SKIP_TIMER_RUNNING {
            "No entries were updated; active (running) time entries cannot be changed with this bulk action"
        } else if result.skipped_reasons.contains_key(SKIP_INVALID_VALUE) {
            "No entries were updated; task must belong to each entry's project, and already invoiced or active entries cannot be changed"
        } else {
            "No entries were updated; already invoiced entries and active (running) time entries cannot be changed with this bulk action"
        };
        return Err(bad("bulk_failed", message));
    }
    Ok(result)
}

fn log_bulk_update(tx: &Tx, e: &Entry, text: &str) -> Result<()> {
    tx.log(
        Change::updated("time_entry", e.id, format!("Time entry #{}", e.id))
            .describe(format!("{text} #{}", e.id))
            .before(&log_summary(e)),
    )
}

// ---- the timesheet day and week views live in timesheet.rs, other features in extras.rs ----

/// Fields an import gives a time entry (the Harvest move).
pub struct ImportEntry {
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Instant,
    pub duration_seconds: i64,
    pub notes: Option<String>,
    pub billable: bool,
    pub billable_rate: Option<Dec4>,
    pub cost_rate: Option<Dec4>,
    pub paid: bool,
    pub invoice_number: Option<String>,
    pub label: String,
}

/// Import mode: makes a finished time entry with the given fields and logs it
/// (`Loaded from Harvest`). No rules that change the price, no lock check, no events.
#[allow(clippy::too_many_arguments)]
pub fn import_entry(tx: &Tx, new: ImportEntry) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO time_entries (user_id, project_id, client_id, task_id, work_date, start_time, end_time,
             duration_seconds, break_seconds, notes, source, billable, billable_rate, cost_rate, paid,
             invoice_number, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, 'harvest', ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
        params![
            new.user_id,
            new.project_id,
            if new.project_id.is_none() {
                new.client_id
            } else {
                None
            },
            new.task_id,
            new.work_date,
            new.start_time,
            new.end_time,
            new.duration_seconds,
            new.notes,
            new.billable,
            new.billable_rate,
            new.cost_rate,
            new.paid,
            new.invoice_number,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("time_entry", id, &new.label)
            .describe("Loaded from Harvest")
            .after(&json!({"user_id": new.user_id, "duration_seconds": new.duration_seconds})),
    )?;
    Ok(id)
}
