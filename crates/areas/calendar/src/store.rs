//! Reading and writing `calendar_events`, the only table this area writes, and the calendar's view
//! of tasks, time entries, holidays and time off (the old app/models/calendar_event.py and
//! app/utils/calendar_overlay.py).

use chrono::NaiveTime;
use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::rules;

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
    pub description: Option<String>,
    #[serde(rename = "start")]
    pub start_time: Instant,
    #[serde(rename = "end")]
    pub end_time: Instant,
    pub all_day: bool,
    pub location: Option<String>,
    pub event_type: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub client_id: Option<i64>,
    pub is_recurring: bool,
    pub recurrence_rule: Option<String>,
    pub recurrence_end_date: Option<Instant>,
    pub parent_event_id: Option<i64>,
    pub reminder_minutes: Option<i64>,
    pub color: Option<String>,
    pub is_private: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COLUMNS: &str = "id, user_id, title, description, start_time, end_time, all_day, location, event_type,
    project_id, task_id, client_id, is_recurring, recurrence_rule, recurrence_end_date, parent_event_id,
    reminder_minutes, color, is_private, created_at, updated_at";

fn read_event(row: &Row) -> twb_core::rusqlite::Result<Event> {
    Ok(Event {
        id: row.get(0)?,
        user_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        start_time: row.get(4)?,
        end_time: row.get(5)?,
        all_day: row.get(6)?,
        location: row.get(7)?,
        event_type: row.get(8)?,
        project_id: row.get(9)?,
        task_id: row.get(10)?,
        client_id: row.get(11)?,
        is_recurring: row.get(12)?,
        recurrence_rule: row.get(13)?,
        recurrence_end_date: row.get(14)?,
        parent_event_id: row.get(15)?,
        reminder_minutes: row.get(16)?,
        color: row.get(17)?,
        is_private: row.get(18)?,
        created_at: row.get(19)?,
        updated_at: row.get(20)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Event>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM calendar_events WHERE id = ?1"),
        [id],
        read_event,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Event> {
    find(r, id)?.ok_or_else(|| Error::not_found("Calendar event not found"))
}

/// Events of one person that start inside the range, oldest first.
pub fn in_range(
    r: &Reader,
    user_id: i64,
    start: Option<Instant>,
    end: Option<Instant>,
) -> Result<Vec<Event>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM calendar_events WHERE user_id = ?1 AND (?2 IS NULL OR start_time >= ?2)
         AND (?3 IS NULL OR start_time <= ?3) ORDER BY start_time, id"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![user_id, start, end], read_event)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub struct NewEvent {
    pub title: String,
    pub description: Option<String>,
    pub start_time: Instant,
    pub end_time: Instant,
    pub all_day: bool,
    pub location: Option<String>,
    pub event_type: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub client_id: Option<i64>,
    pub is_recurring: bool,
    pub recurrence_rule: Option<String>,
    pub recurrence_end_date: Option<Instant>,
    pub reminder_minutes: Option<i64>,
    pub color: Option<String>,
    pub is_private: bool,
}

fn clean_title(title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::field("title", "Enter a title for the event."));
    }
    Ok(title.to_owned())
}

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

pub fn create(tx: &Tx, user_id: i64, new: NewEvent) -> Result<Event> {
    let title = clean_title(&new.title)?;
    let now = tx.now();
    let event_type = if new.event_type.trim().is_empty() {
        "event".to_owned()
    } else {
        new.event_type.trim().to_owned()
    };
    tx.execute(
        "INSERT INTO calendar_events (user_id, title, description, start_time, end_time, all_day, location,
             event_type, project_id, task_id, client_id, is_recurring, recurrence_rule, recurrence_end_date,
             reminder_minutes, color, is_private, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18)",
        params![
            user_id,
            title,
            clean(new.description),
            new.start_time,
            new.end_time,
            new.all_day,
            clean(new.location),
            event_type,
            new.project_id,
            new.task_id,
            new.client_id,
            new.is_recurring,
            clean(new.recurrence_rule),
            new.recurrence_end_date,
            new.reminder_minutes,
            clean(new.color),
            new.is_private,
            now,
        ],
    )?;
    let event = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("calendar_event", event.id, &event.title).after(&event))?;
    tx.event_for(
        "calendar.event.created",
        json!({"id": event.id, "user_id": user_id}),
        &Audience::new().user(user_id),
    )?;
    Ok(event)
}

/// A field that is `None` stays as it is. `Some(None)` clears a value that may be empty.
#[derive(Default)]
pub struct Edit {
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub start_time: Option<Instant>,
    pub end_time: Option<Instant>,
    pub all_day: Option<bool>,
    pub location: Option<Option<String>>,
    pub event_type: Option<String>,
    pub project_id: Option<Option<i64>>,
    pub task_id: Option<Option<i64>>,
    pub client_id: Option<Option<i64>>,
    pub is_recurring: Option<bool>,
    pub recurrence_rule: Option<Option<String>>,
    pub recurrence_end_date: Option<Option<Instant>>,
    pub reminder_minutes: Option<Option<i64>>,
    pub color: Option<Option<String>>,
    pub is_private: Option<bool>,
}

fn kept(value: Option<Option<String>>, old: &Option<String>) -> Option<String> {
    match value {
        Some(new) => clean(new),
        None => old.clone(),
    }
}

fn kept_id(value: Option<Option<i64>>, old: Option<i64>) -> Option<i64> {
    match value {
        Some(new) => new,
        None => old,
    }
}

/// Only the owners and admins may change an event.
pub fn own_event(r: &Reader, user: &User, id: i64) -> Result<Event> {
    let event = get(r, id)?;
    if event.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Calendar event not found"));
    }
    Ok(event)
}

pub fn update(tx: &Tx, user: &User, id: i64, edit: Edit) -> Result<Event> {
    let old = own_event(tx, user, id)?;
    let title = match &edit.title {
        Some(t) => clean_title(t)?,
        None => old.title.clone(),
    };
    let event_type = match &edit.event_type {
        Some(t) if !t.trim().is_empty() => t.trim().to_owned(),
        Some(_) => "event".to_owned(),
        None => old.event_type.clone(),
    };
    tx.execute(
        "UPDATE calendar_events SET title = ?1, description = ?2, start_time = ?3, end_time = ?4,
             all_day = ?5, location = ?6, event_type = ?7, project_id = ?8, task_id = ?9, client_id = ?10,
             is_recurring = ?11, recurrence_rule = ?12, recurrence_end_date = ?13, reminder_minutes = ?14,
             color = ?15, is_private = ?16, updated_at = ?17 WHERE id = ?18",
        params![
            title,
            kept(edit.description, &old.description),
            edit.start_time.unwrap_or(old.start_time),
            edit.end_time.unwrap_or(old.end_time),
            edit.all_day.unwrap_or(old.all_day),
            kept(edit.location, &old.location),
            event_type,
            kept_id(edit.project_id, old.project_id),
            kept_id(edit.task_id, old.task_id),
            kept_id(edit.client_id, old.client_id),
            edit.is_recurring.unwrap_or(old.is_recurring),
            match edit.recurrence_rule {
                Some(new) => clean(new),
                None => old.recurrence_rule.clone(),
            },
            match edit.recurrence_end_date {
                Some(new) => new,
                None => old.recurrence_end_date,
            },
            match edit.reminder_minutes {
                Some(new) => new,
                None => old.reminder_minutes,
            },
            kept(edit.color, &old.color),
            edit.is_private.unwrap_or(old.is_private),
            tx.now(),
            id,
        ],
    )?;
    let event = get(tx, id)?;
    tx.log(
        Change::updated("calendar_event", id, &event.title)
            .before(&old)
            .after(&event),
    )?;
    tx.event_for(
        "calendar.event.updated",
        json!({"id": event.id, "user_id": event.user_id}),
        &Audience::new().user(event.user_id),
    )?;
    Ok(event)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<Event> {
    let old = own_event(tx, user, id)?;
    // The old relationship removed the child events with their parent.
    tx.execute(
        "DELETE FROM calendar_events WHERE parent_event_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM calendar_events WHERE id = ?1", [id])?;
    tx.log(Change::deleted("calendar_event", id, &old.title).before(&old))?;
    tx.event_for(
        "calendar.event.deleted",
        json!({"id": id, "user_id": old.user_id}),
        &Audience::new().user(old.user_id),
    )?;
    Ok(old)
}

// ---------------------------------------------------------------- what the calendar shows

/// A task with a due date in the range, assigned to a person.
#[derive(Debug, Clone)]
pub struct TaskItem {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
    pub due_date: Date,
    pub status: String,
    pub priority: String,
    pub project_id: i64,
}

pub fn tasks_in_range(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<Vec<TaskItem>> {
    let mut q = r.prepare(
        "SELECT t.id, t.name, t.description, t.due_date, t.status, t.priority, t.project_id
         FROM tasks t JOIN task_assignees a ON a.task_id = t.id
         WHERE a.user_id = ?1 AND t.due_date IS NOT NULL AND t.due_date >= ?2 AND t.due_date <= ?3
           AND t.status IN ('todo', 'in_progress', 'review')
         ORDER BY t.due_date, t.name, t.id",
    )?;
    let rows = q.query_map(params![user_id, start, end], |x| {
        Ok(TaskItem {
            id: x.get(0)?,
            title: x.get(1)?,
            description: x.get(2)?,
            due_date: x.get(3)?,
            status: x.get(4)?,
            priority: x.get(5)?,
            project_id: x.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// A time entry of the calendar with the names of its project, task and client.
#[derive(Debug, Clone)]
pub struct EntryItem {
    pub id: i64,
    pub title: String,
    pub start: Instant,
    pub end: Instant,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub source: String,
    pub billable: bool,
    pub duration_seconds: i64,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
    pub client_name: Option<String>,
    pub is_running: bool,
}

const ENTRY_SELECT: &str =
    "SELECT e.id, e.start_time, e.end_time, e.project_id, e.task_id, e.notes, e.tags,
    e.source, e.billable, coalesce(e.duration_seconds, 0), p.name, k.name, c.name
    FROM time_entries e LEFT JOIN projects p ON p.id = e.project_id
        LEFT JOIN tasks k ON k.id = e.task_id
        LEFT JOIN clients c ON c.id = coalesce(e.client_id, p.client_id)";

fn read_entry(row: &Row, now: Instant) -> twb_core::rusqlite::Result<EntryItem> {
    let id: i64 = row.get(0)?;
    let start: Instant = row.get(1)?;
    let end: Option<Instant> = row.get(2)?;
    let project_id: Option<i64> = row.get(3)?;
    let project_name: Option<String> = row.get(10)?;
    let title = format!("Time: {}", project_name.as_deref().unwrap_or("Unknown"));
    let is_running = end.is_none();
    let end_time = end.unwrap_or(now);
    let duration_seconds: i64 = row.get(9)?;
    Ok(EntryItem {
        id,
        title,
        start,
        end: end_time,
        project_id,
        task_id: row.get(4)?,
        notes: row.get(5)?,
        tags: row.get(6)?,
        source: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
        billable: row.get(8)?,
        duration_seconds: if is_running {
            end_time.seconds_since(start)
        } else {
            duration_seconds
        },
        project_name,
        task_name: row.get(11)?,
        client_name: row.get(12)?,
        is_running,
    })
}

/// Finished entries of a person that start in the range, and the running timer when it starts there.
pub fn entries_in_range(
    r: &Reader,
    user_id: i64,
    start: Instant,
    end: Instant,
) -> Result<Vec<EntryItem>> {
    let now = r.now();
    let mut q = r.prepare(&format!(
        "{ENTRY_SELECT} WHERE e.user_id = ?1 AND e.start_time >= ?2 AND e.start_time <= ?3
         AND e.end_time IS NOT NULL ORDER BY e.start_time, e.id"
    ))?;
    let mut items = q
        .query_map(params![user_id, start, end], |row| read_entry(row, now))?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let active: Option<i64> = r
        .query_row(
            "SELECT id FROM time_entries WHERE user_id = ?1 AND end_time IS NULL ORDER BY id LIMIT 1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?;
    if let Some(id) = active {
        let mut q = r.prepare(&format!("{ENTRY_SELECT} WHERE e.id = ?1"))?;
        if let Some(entry) = q
            .query_map([id], |row| read_entry(row, now))?
            .next()
            .transpose()?
            && entry.start >= start
            && entry.start <= end
        {
            items.push(entry);
        }
    }
    Ok(items)
}

/// One day of an overlay (a holiday or time off), as the old `_date_range_items` made it.
#[derive(Debug, Clone)]
pub struct OverlayItem {
    pub id: String,
    pub title: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub color: String,
    pub item_type: String,
    pub extra: Value,
}

fn overlay_from_calendar(item: &twb_timeoff::store::CalendarItem) -> OverlayItem {
    let mut extra = serde_json::Map::new();
    if let Some(id) = item.holiday_id {
        extra.insert("holiday_id".to_owned(), json!(id));
    }
    if let Some(region) = &item.region {
        extra.insert("region".to_owned(), json!(region));
    }
    if let Some(id) = item.request_id {
        extra.insert("request_id".to_owned(), json!(id));
    }
    if let Some(status) = &item.status {
        extra.insert("status".to_owned(), json!(status));
    }
    if let Some(leave) = &item.leave_type {
        extra.insert("leave_type".to_owned(), json!(leave));
    }
    OverlayItem {
        id: item.id.clone(),
        title: item.title.clone(),
        start: item.start.to_string(),
        end: item.end.to_string(),
        all_day: item.all_day,
        color: item.color.clone(),
        item_type: item.item_type.clone(),
        extra: Value::Object(extra),
    }
}

/// Enabled company holidays between two days, one item for each day (from the timeoff area).
pub fn holidays_in_range(r: &Reader, start: Date, end: Date) -> Result<Vec<OverlayItem>> {
    Ok(
        twb_timeoff::store::get_holidays_for_calendar(r, start, end)?
            .iter()
            .map(overlay_from_calendar)
            .collect(),
    )
}

/// Time off of one person in the range: approved, submitted and draft requests (from the timeoff area).
pub fn time_off_in_range(
    r: &Reader,
    user_id: i64,
    start: Date,
    end: Date,
) -> Result<Vec<OverlayItem>> {
    Ok(
        twb_timeoff::store::get_time_off_for_calendar(r, user_id, start, end)?
            .iter()
            .map(overlay_from_calendar)
            .collect(),
    )
}

// ---------------------------------------------------------------- choices of the screens

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectChoice {
    pub id: i64,
    pub name: String,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub billable: bool,
    pub client_billable: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientChoice {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskChoice {
    pub id: i64,
    pub name: String,
    pub project_id: i64,
    pub status: String,
}

pub fn project_choices(r: &Reader, user: &User) -> Result<Vec<ProjectChoice>> {
    let scope = user.scope(r)?;
    let mut q = r.prepare(&format!(
        "SELECT p.id, p.name, p.client_id, c.name, p.billable, coalesce(c.billable, 1)
         FROM projects p LEFT JOIN clients c ON c.id = p.client_id
         WHERE p.status = 'active' AND {} ORDER BY p.name, p.id",
        scope.projects("p.id")
    ))?;
    let rows = q.query_map([], |x| {
        Ok(ProjectChoice {
            id: x.get(0)?,
            name: x.get(1)?,
            client_id: x.get(2)?,
            client_name: x.get(3)?,
            billable: x.get(4)?,
            client_billable: x.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn client_choices(r: &Reader, user: &User) -> Result<Vec<ClientChoice>> {
    let scope = user.scope(r)?;
    let mut q = r.prepare(&format!(
        "SELECT c.id, c.name FROM clients c WHERE c.status = 'active' AND {} ORDER BY c.name, c.id",
        scope.clients("c.id")
    ))?;
    let rows = q.query_map([], |x| {
        Ok(ClientChoice {
            id: x.get(0)?,
            name: x.get(1)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Tasks assigned to a person (the old `task_assigned_to_user_clause`).
pub fn task_choices(r: &Reader, user_id: i64) -> Result<Vec<TaskChoice>> {
    let mut q = r.prepare(
        "SELECT t.id, t.name, t.project_id, t.status FROM tasks t
         JOIN task_assignees a ON a.task_id = t.id
         WHERE a.user_id = ?1 ORDER BY t.name, t.id",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(TaskChoice {
            id: x.get(0)?,
            name: x.get(1)?,
            project_id: x.get(2)?,
            status: x.get(3)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- export and today

#[derive(Debug, Clone)]
pub struct ExportEntry {
    pub id: i64,
    pub start: Instant,
    /// `None` while the timer runs.
    pub end: Option<Instant>,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
    pub duration_hours: Dec4,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
}

/// Entries of a person that touch the range, for the CSV and iCal export.
pub fn export_entries(
    r: &Reader,
    user_id: i64,
    start: Instant,
    end: Instant,
    project_id: Option<i64>,
) -> Result<Vec<ExportEntry>> {
    let mut q = r.prepare(
        "SELECT e.id, e.start_time, e.end_time, p.name, k.name, coalesce(e.duration_seconds, 0),
                e.notes, e.tags, e.billable
         FROM time_entries e LEFT JOIN projects p ON p.id = e.project_id
             LEFT JOIN tasks k ON k.id = e.task_id
         WHERE e.user_id = ?1 AND e.start_time < ?2 AND (e.end_time IS NULL OR e.end_time > ?3)
           AND (?4 IS NULL OR e.project_id = ?4)
         ORDER BY e.start_time, e.id",
    )?;
    let rows = q.query_map(params![user_id, end, start, project_id], |x| {
        let seconds: i64 = x.get(5)?;
        Ok(ExportEntry {
            id: x.get(0)?,
            start: x.get(1)?,
            end: x.get(2)?,
            project_name: x.get(3)?,
            task_name: x.get(4)?,
            duration_hours: Dec4::hours_from_seconds(seconds)
                .and_then(|h| h.round_to(2))
                .unwrap_or(Dec4::ZERO),
            notes: x.get(6)?,
            tags: x.get(7)?,
            billable: x.get(8)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TodaySummary {
    pub hours: Dec4,
    pub projects: i64,
}

/// Hours and different projects of the finished entries of the person's local today.
pub fn today_summary(r: &Reader, user: &User) -> Result<TodaySummary> {
    let tz = r.zone_of(user)?;
    let today = r.today_for(user)?;
    let midnight = NaiveTime::from_hms_opt(0, 0, 0).unwrap_or(NaiveTime::MIN);
    let start = Instant::from_local(today, midnight, tz)?;
    let end = Instant::from_local(today.add_days(1), midnight, tz)?;
    let seconds: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND start_time >= ?2 AND start_time < ?3 AND end_time IS NOT NULL",
        params![user.id, start, end],
        |x| x.get(0),
    )?;
    let projects: i64 = r.query_row(
        "SELECT count(DISTINCT project_id) FROM time_entries
         WHERE user_id = ?1 AND start_time >= ?2 AND start_time < ?3 AND end_time IS NOT NULL
           AND project_id IS NOT NULL",
        params![user.id, start, end],
        |x| x.get(0),
    )?;
    Ok(TodaySummary {
        hours: Dec4::hours_from_seconds(seconds)?.round_to(2)?,
        projects,
    })
}

// ---------------------------------------------------------------- recurring blocks (read only)

/// A recurring time block of the person. The old program only showed them in the calendar modal;
/// their table and their doors belong to the timerules area (not built yet). See the report.
#[derive(Debug, Clone, Serialize, TS)]
pub struct RecurringBlock {
    pub id: i64,
    pub user_id: i64,
    pub project_id: i64,
    pub task_id: Option<i64>,
    pub name: String,
    pub recurrence: String,
    pub weekdays: Option<String>,
    pub start_time_local: String,
    pub end_time_local: String,
    pub starts_on: Option<Date>,
    pub ends_on: Option<Date>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
    pub last_generated_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
}

pub fn recurring_blocks(r: &Reader, user_id: i64) -> Result<Vec<RecurringBlock>> {
    let mut q = r.prepare(
        "SELECT b.id, b.user_id, b.project_id, b.task_id, b.name, b.recurrence, b.weekdays,
                b.start_time_local, b.end_time_local, b.starts_on, b.ends_on, b.is_active,
                b.notes, b.tags, b.billable, b.last_generated_at, b.created_at, b.updated_at,
                p.name, k.name
         FROM recurring_blocks b LEFT JOIN projects p ON p.id = b.project_id
             LEFT JOIN tasks k ON k.id = b.task_id
         WHERE b.user_id = ?1 ORDER BY b.created_at DESC, b.id DESC",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(RecurringBlock {
            id: x.get(0)?,
            user_id: x.get(1)?,
            project_id: x.get(2)?,
            task_id: x.get(3)?,
            name: x.get(4)?,
            recurrence: x.get(5)?,
            weekdays: x.get(6)?,
            start_time_local: x.get(7)?,
            end_time_local: x.get(8)?,
            starts_on: x.get(9)?,
            ends_on: x.get(10)?,
            is_active: x.get(11)?,
            notes: x.get(12)?,
            tags: x.get(13)?,
            billable: x.get(14)?,
            last_generated_at: x.get(15)?,
            created_at: x.get(16)?,
            updated_at: x.get(17)?,
            project_name: x.get(18)?,
            task_name: x.get(19)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
