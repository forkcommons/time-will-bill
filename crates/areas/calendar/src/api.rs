//! The doors of the calendar area: the v1 API (`/api/v1/calendar/events`), the old session doors
//! (`/api/calendar/...`) that the screens use, export and today's summary.

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::axum::http::{StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::{Ctx, Date, Dec4, Error, Instant, Json, Path, Query, Reader, Result, Tz, User};

use crate::rules;
use crate::store::{self, Edit, EntryItem, Event, NewEvent, OverlayItem, TaskItem};

// ---------------------------------------------------------------- input helpers

fn obj(body: &Value) -> Result<&Map<String, Value>> {
    body.as_object()
        .ok_or_else(|| Error::invalid("No data provided"))
}

fn has(map: &Map<String, Value>, key: &str) -> bool {
    map.contains_key(key)
}

fn value_i64(map: &Map<String, Value>, key: &str) -> Result<Option<i64>> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field(key, "Enter a whole number.")),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(key, "Enter a whole number.")),
        Some(_) => Err(Error::field(key, "Enter a whole number.")),
    }
}

fn value_string(map: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(Error::field(key, "Enter text.")),
    }
}

fn value_bool(map: &Map<String, Value>, key: &str) -> Result<Option<bool>> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(Value::Number(n)) => Ok(Some(n.as_i64().unwrap_or(0) != 0)),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("true") || s == "1" => Ok(Some(true)),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("false") || s == "0" => Ok(Some(false)),
        Some(_) => Err(Error::field(key, "Choose yes or no.")),
    }
}

fn value_time(map: &Map<String, Value>, key: &str, office: Tz) -> Result<Option<Instant>> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => rules::parse_time(s, office).map(Some),
        Some(_) => Err(Error::invalid("Invalid date format")),
    }
}

/// `None`: the key is not in the body. `Some(None)`: it is null. For a field that may be cleared.
fn patch<T>(
    map: &Map<String, Value>,
    key: &str,
    read: impl FnOnce() -> Result<Option<T>>,
) -> Result<Option<Option<T>>> {
    if !has(map, key) {
        return Ok(None);
    }
    read().map(Some)
}

/// A value that cannot be cleared: absent or null keeps the old value.
fn patch_value<T>(
    map: &Map<String, Value>,
    key: &str,
    read: impl FnOnce() -> Result<Option<T>>,
) -> Result<Option<T>> {
    if !has(map, key) {
        return Ok(None);
    }
    read()
}

fn query_flag(value: Option<&str>, default: bool) -> bool {
    match value {
        Some(v) => v.eq_ignore_ascii_case("true"),
        None => default,
    }
}

fn query_id(value: Option<&str>) -> Option<i64> {
    value.and_then(|v| v.trim().parse::<i64>().ok())
}

// ---------------------------------------------------------------- reply shapes

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CalendarTask {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
    pub due_date: Date,
    pub status: String,
    pub priority: String,
    pub project_id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEntry {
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
    #[serde(rename = "type")]
    pub kind: String,
    pub color: String,
    pub duration_hours: Dec4,
    pub duration_seconds: i64,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
    pub client_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_running: Option<bool>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CalendarOverlay {
    pub id: String,
    pub title: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub color: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub item_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub holiday_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub request_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub leave_type: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DataReply {
    pub events: Vec<Event>,
    pub tasks: Vec<CalendarTask>,
    #[serde(rename = "time_entries")]
    pub time_entries: Vec<CalendarEntry>,
    pub holidays: Vec<CalendarOverlay>,
    #[serde(rename = "time_off")]
    pub time_off: Vec<CalendarOverlay>,
    pub type_colors: rules::TypeColors,
    pub snap_minutes: i64,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OptionsReply {
    pub projects: Vec<store::ProjectChoice>,
    pub clients: Vec<store::ClientChoice>,
    pub tasks: Vec<store::TaskChoice>,
    pub snap_minutes: i64,
    pub type_colors: rules::TypeColors,
    pub default_view: String,
    pub event_types: Vec<String>,
    pub reminder_choices: Vec<i64>,
}

fn calendar_task(task: &TaskItem, color: &str) -> CalendarTask {
    CalendarTask {
        id: task.id,
        title: task.title.clone(),
        description: task.description.clone(),
        due_date: task.due_date,
        status: task.status.clone(),
        priority: task.priority.clone(),
        project_id: task.project_id,
        kind: "task".to_owned(),
        color: color.to_owned(),
    }
}

fn calendar_entry(entry: &EntryItem, colors: &rules::TypeColors) -> Result<CalendarEntry> {
    let color = if entry.is_running {
        colors.time_entry_running.clone()
    } else {
        colors.time_entry.clone()
    };
    Ok(CalendarEntry {
        id: entry.id,
        title: entry.title.clone(),
        start: entry.start,
        end: entry.end,
        project_id: entry.project_id,
        task_id: entry.task_id,
        notes: entry.notes.clone(),
        tags: entry.tags.clone(),
        source: entry.source.clone(),
        billable: entry.billable,
        kind: "time_entry".to_owned(),
        color,
        duration_hours: Dec4::hours_from_seconds(entry.duration_seconds)?.round_to(2)?,
        duration_seconds: entry.duration_seconds,
        project_name: entry.project_name.clone(),
        task_name: entry.task_name.clone(),
        client_name: entry.client_name.clone(),
        is_running: entry.is_running.then_some(true),
    })
}

fn calendar_overlay(item: &OverlayItem) -> CalendarOverlay {
    let mut overlay = CalendarOverlay {
        id: item.id.clone(),
        title: item.title.clone(),
        start: item.start.clone(),
        end: item.end.clone(),
        all_day: item.all_day,
        color: item.color.clone(),
        kind: item.item_type.clone(),
        item_type: item.item_type.clone(),
        holiday_id: None,
        region: None,
        request_id: None,
        status: None,
        leave_type: None,
    };
    if let Some(extra) = item.extra.as_object() {
        if let Some(id) = extra.get("holiday_id").and_then(Value::as_i64) {
            overlay.holiday_id = Some(id);
        }
        if let Some(region) = extra.get("region").and_then(Value::as_str) {
            overlay.region = Some(region.to_owned());
        }
        if let Some(id) = extra.get("request_id").and_then(Value::as_i64) {
            overlay.request_id = Some(id);
        }
        if let Some(status) = extra.get("status").and_then(Value::as_str) {
            overlay.status = Some(status.to_owned());
        }
        if let Some(leave) = extra.get("leave_type").and_then(Value::as_str) {
            overlay.leave_type = Some(leave.to_owned());
        }
    }
    overlay
}

// ---------------------------------------------------------------- GET /api/calendar/data

#[derive(Debug, Default, Deserialize)]
pub struct DataQuery {
    start: Option<String>,
    end: Option<String>,
    include_tasks: Option<String>,
    include_time_entries: Option<String>,
    include_holidays: Option<String>,
    include_time_off: Option<String>,
}

pub async fn data(c: Ctx, Query(q): Query<DataQuery>) -> Result<Json<DataReply>> {
    let user = c.user()?;
    let start_text = q
        .start
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("Start and end dates are required"))?
        .to_owned();
    let end_text = q
        .end
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("Start and end dates are required"))?
        .to_owned();
    let include_tasks = query_flag(q.include_tasks.as_deref(), true);
    let include_entries = query_flag(q.include_time_entries.as_deref(), true);
    let include_holidays = query_flag(q.include_holidays.as_deref(), true);
    let include_time_off = query_flag(q.include_time_off.as_deref(), true);
    let reply = c
        .read(move |r| {
            let office = r.office_zone()?;
            let start = rules::parse_time(&start_text, office)
                .map_err(|_| Error::invalid("Invalid date format"))?;
            let end = rules::parse_time(&end_text, office)
                .map_err(|_| Error::invalid("Invalid date format"))?;
            data_reply(
                r,
                &user,
                start,
                end,
                include_tasks,
                include_entries,
                include_holidays,
                include_time_off,
            )
        })
        .await?;
    Ok(Json(reply))
}

#[allow(clippy::too_many_arguments)]
fn data_reply(
    r: &Reader,
    user: &User,
    start: Instant,
    end: Instant,
    include_tasks: bool,
    include_entries: bool,
    include_holidays: bool,
    include_time_off: bool,
) -> Result<DataReply> {
    let colors = rules::type_colors(r, user.id)?;
    let office = r.office_zone()?;
    let start_day = start.date_in(office);
    let end_day = end.date_in(office);
    let events = store::in_range(r, user.id, Some(start), Some(end))?;
    let tasks = if include_tasks {
        store::tasks_in_range(r, user.id, start_day, end_day)?
            .iter()
            .map(|t| calendar_task(t, &colors.task))
            .collect()
    } else {
        Vec::new()
    };
    let entries = if include_entries {
        store::entries_in_range(r, user.id, start, end)?
            .iter()
            .map(|e| calendar_entry(e, &colors))
            .collect::<Result<Vec<_>>>()?
    } else {
        Vec::new()
    };
    let holidays = if include_holidays {
        store::holidays_in_range(r, start_day, end_day)?
            .iter()
            .map(calendar_overlay)
            .collect()
    } else {
        Vec::new()
    };
    let time_off = if include_time_off {
        store::time_off_in_range(r, user.id, start_day, end_day)?
            .iter()
            .map(calendar_overlay)
            .collect()
    } else {
        Vec::new()
    };
    Ok(DataReply {
        events,
        tasks,
        time_entries: entries,
        holidays,
        time_off,
        type_colors: colors,
        snap_minutes: rules::snap_minutes(r, user.id)?,
    })
}

// ---------------------------------------------------------------- GET /api/calendar/events

#[derive(Debug, Default, Deserialize)]
pub struct EventsQuery {
    start: Option<String>,
    end: Option<String>,
    include_tasks: Option<String>,
    include_time_entries: Option<String>,
    include_holidays: Option<String>,
    include_time_off: Option<String>,
    project_id: Option<String>,
    task_id: Option<String>,
    tags: Option<String>,
    user_id: Option<String>,
}

pub async fn events(c: Ctx, Query(q): Query<EventsQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let start_text = q
        .start
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("start and end are required"))?
        .to_owned();
    let end_text = q
        .end
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("start and end are required"))?
        .to_owned();
    let include_tasks = query_flag(q.include_tasks.as_deref(), true);
    let include_entries = query_flag(q.include_time_entries.as_deref(), true);
    let include_holidays = query_flag(q.include_holidays.as_deref(), true);
    let include_time_off = query_flag(q.include_time_off.as_deref(), true);
    let project_id = query_id(q.project_id.as_deref());
    let task_id = query_id(q.task_id.as_deref());
    let tags = q
        .tags
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());
    let wanted_user = if user.is_admin {
        query_id(q.user_id.as_deref())
    } else {
        None
    };
    let reply = c
        .read(move |r| {
            let office = r.office_zone()?;
            let start = rules::parse_time(&start_text, office)
                .map_err(|_| Error::invalid("Invalid date range"))?;
            let end = rules::parse_time(&end_text, office)
                .map_err(|_| Error::invalid("Invalid date range"))?;
            let owner = wanted_user.unwrap_or(user.id);
            events_reply(
                r,
                owner,
                start,
                end,
                ItemFilter {
                    include_tasks,
                    include_entries,
                    include_holidays,
                    include_time_off,
                    project_id,
                    task_id,
                    tags,
                },
            )
        })
        .await?;
    Ok(Json(reply))
}

struct ItemFilter {
    include_tasks: bool,
    include_entries: bool,
    include_holidays: bool,
    include_time_off: bool,
    project_id: Option<i64>,
    task_id: Option<i64>,
    tags: Option<String>,
}

fn events_reply(
    r: &Reader,
    user_id: i64,
    start: Instant,
    end: Instant,
    filter: ItemFilter,
) -> Result<Value> {
    let office = r.office_zone()?;
    let start_day = start.date_in(office);
    let end_day = end.date_in(office);
    let events = store::in_range(r, user_id, Some(start), Some(end))?;
    let tasks: Vec<TaskItem> = if filter.include_tasks {
        store::tasks_in_range(r, user_id, start_day, end_day)?
    } else {
        Vec::new()
    };
    let entries: Vec<EntryItem> = if filter.include_entries {
        store::entries_in_range(r, user_id, start, end)?
    } else {
        Vec::new()
    };
    let holidays = if filter.include_holidays {
        store::holidays_in_range(r, start_day, end_day)?
    } else {
        Vec::new()
    };
    let time_off = if filter.include_time_off {
        store::time_off_in_range(r, user_id, start_day, end_day)?
    } else {
        Vec::new()
    };
    let colors = rules::type_colors(r, user_id)?;

    let mut all: Vec<Value> = Vec::new();
    let event_count = events.len();
    for event in &events {
        let mut extended = serde_json::to_value(event)?;
        extended["item_type"] = json!("event");
        let color = event
            .color
            .clone()
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| colors.event.clone());
        all.push(json!({
            "id": event.id,
            "title": event.title,
            "start": event.start_time,
            "end": event.end_time,
            "allDay": event.all_day,
            "editable": false,
            "backgroundColor": color,
            "borderColor": color,
            "extendedProps": extended,
        }));
    }
    let task_count = tasks.len();
    for task in &tasks {
        let mut extended = serde_json::to_value(calendar_task(task, "#f59e0b"))?;
        extended["item_type"] = json!("task");
        all.push(json!({
            "id": task.id,
            "title": task.title,
            "start": task.due_date,
            "end": task.due_date,
            "allDay": true,
            "editable": false,
            "backgroundColor": "#f59e0b",
            "borderColor": "#f59e0b",
            "extendedProps": extended,
        }));
    }
    let mut entry_count = 0usize;
    for entry in &entries {
        if let Some(project_id) = filter.project_id
            && entry.project_id != Some(project_id)
        {
            continue;
        }
        if let Some(task_id) = filter.task_id
            && entry.task_id != Some(task_id)
        {
            continue;
        }
        if let Some(tags) = &filter.tags
            && !entry
                .notes
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .contains(tags)
        {
            continue;
        }
        entry_count += 1;
        let color = rules::project_color(entry.project_id);
        let view = calendar_entry(entry, &colors)?;
        let mut extended = json!({
            "id": view.id,
            "title": view.title,
            "start": view.start,
            "end": view.end,
            "projectId": view.project_id,
            "taskId": view.task_id,
            "project_id": view.project_id,
            "task_id": view.task_id,
            "project_name": view.project_name,
            "task_name": view.task_name,
            "client_name": view.client_name,
            "notes": view.notes,
            "tags": view.tags,
            "source": view.source,
            "billable": view.billable,
            "type": "time_entry",
            "duration_hours": view.duration_hours,
            "duration_seconds": view.duration_seconds,
            "item_type": "time_entry",
        });
        if let Some(running) = view.is_running {
            extended["is_running"] = json!(running);
        }
        all.push(json!({
            "id": entry.id,
            "title": entry.title,
            "start": entry.start,
            "end": entry.end,
            "editable": true,
            "allDay": false,
            "backgroundColor": color,
            "borderColor": color,
            "extendedProps": extended,
        }));
    }
    for item in holidays.iter().chain(time_off.iter()) {
        let start_day = item.start.chars().take(10).collect::<String>();
        let end_day = item.end.chars().take(10).collect::<String>();
        let extended = serde_json::to_value(calendar_overlay(item))?;
        all.push(json!({
            "id": item.id,
            "title": item.title,
            "start": start_day,
            "end": end_day,
            "allDay": true,
            "display": "background",
            "backgroundColor": format!("{}33", item.color),
            "borderColor": item.color,
            "editable": false,
            "extendedProps": extended,
        }));
    }
    Ok(json!({
        "events": all,
        "summary": {
            "calendar_events": event_count,
            "tasks": task_count,
            "time_entries": entry_count,
        },
    }))
}

// ---------------------------------------------------------------- old session doors

fn create_from_body(map: &Map<String, Value>, office: Tz) -> Result<NewEvent> {
    for field in ["title", "start", "end"] {
        if !has(map, field) || matches!(map.get(field), Some(Value::Null)) {
            return Err(Error::invalid(format!("Missing required field: {field}")));
        }
    }
    let title = value_string(map, "title")?.unwrap_or_default();
    let start_text = value_string(map, "start")?.unwrap_or_default();
    let end_text = value_string(map, "end")?.unwrap_or_default();
    let start_time = rules::parse_time(&start_text, office)
        .map_err(|_| Error::invalid("Invalid date format"))?;
    let end_time =
        rules::parse_time(&end_text, office).map_err(|_| Error::invalid("Invalid date format"))?;
    Ok(NewEvent {
        title,
        description: value_string(map, "description")?,
        start_time,
        end_time,
        all_day: value_bool(map, "allDay")?.unwrap_or(false),
        location: value_string(map, "location")?,
        event_type: value_string(map, "eventType")?.unwrap_or_else(|| "event".to_owned()),
        project_id: value_i64(map, "projectId")?,
        task_id: value_i64(map, "taskId")?,
        client_id: value_i64(map, "clientId")?,
        is_recurring: value_bool(map, "isRecurring")?.unwrap_or(false),
        recurrence_rule: value_string(map, "recurrenceRule")?,
        recurrence_end_date: value_time(map, "recurrenceEndDate", office)?,
        reminder_minutes: value_i64(map, "reminderMinutes")?,
        color: value_string(map, "color")?,
        is_private: value_bool(map, "isPrivate")?.unwrap_or(false),
    })
}

/// GET /api/calendar/events/{id}
pub async fn event_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let event = c.read(move |r| store::own_event(r, &user, id)).await?;
    Ok(Json(serde_json::to_value(event)?))
}

/// POST /api/calendar/events
pub async fn create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let map = obj(&body)?.clone();
    let event = c
        .write(move |tx| {
            let office = tx.office_zone()?;
            let new = create_from_body(&map, office)?;
            store::create(tx, user.id, new)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "event": serde_json::to_value(event)?,
            "message": "Event created successfully",
        })),
    ))
}

fn edit_from_body(map: &Map<String, Value>, office: Tz) -> Result<Edit> {
    Ok(Edit {
        title: patch_value(map, "title", || value_string(map, "title"))?,
        description: patch(map, "description", || value_string(map, "description"))?,
        start_time: value_time(map, "start", office)?,
        end_time: value_time(map, "end", office)?,
        all_day: value_bool(map, "allDay")?,
        location: patch(map, "location", || value_string(map, "location"))?,
        event_type: patch_value(map, "eventType", || value_string(map, "eventType"))?,
        project_id: patch(map, "projectId", || value_i64(map, "projectId"))?,
        task_id: patch(map, "taskId", || value_i64(map, "taskId"))?,
        client_id: patch(map, "clientId", || value_i64(map, "clientId"))?,
        is_recurring: value_bool(map, "isRecurring")?,
        recurrence_rule: patch(map, "recurrenceRule", || {
            value_string(map, "recurrenceRule")
        })?,
        recurrence_end_date: patch(map, "recurrenceEndDate", || {
            value_time(map, "recurrenceEndDate", office)
        })?,
        reminder_minutes: patch(map, "reminderMinutes", || value_i64(map, "reminderMinutes"))?,
        color: patch(map, "color", || value_string(map, "color"))?,
        is_private: value_bool(map, "isPrivate")?,
    })
}

/// PUT /api/calendar/events/{id}
pub async fn update(c: Ctx, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = obj(&body)?.clone();
    let event = c
        .write(move |tx| {
            let office = tx.office_zone()?;
            let edit = edit_from_body(&map, office)?;
            store::update(tx, &user, id, edit)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "event": serde_json::to_value(event)?,
        "message": "Event updated successfully",
    })))
}

/// DELETE and POST /api/calendar/events/{id}
pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Event deleted successfully",
    })))
}

/// POST /api/calendar/events/{id}/move
pub async fn move_event(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = obj(&body)?.clone();
    if !has(&map, "start") || !has(&map, "end") {
        return Err(Error::invalid("Start and end times are required"));
    }
    let event = c
        .write(move |tx| {
            let office = tx.office_zone()?;
            let start = value_time(&map, "start", office)?
                .ok_or_else(|| Error::invalid("Invalid date format"))?;
            let end = value_time(&map, "end", office)?
                .ok_or_else(|| Error::invalid("Invalid date format"))?;
            store::update(
                tx,
                &user,
                id,
                Edit {
                    start_time: Some(start),
                    end_time: Some(end),
                    ..Edit::default()
                },
            )
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "event": serde_json::to_value(event)?,
        "message": "Event moved successfully",
    })))
}

/// POST /api/calendar/events/{id}/resize
pub async fn resize_event(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = obj(&body)?.clone();
    let event = c
        .write(move |tx| {
            let office = tx.office_zone()?;
            let mut edit = Edit::default();
            if has(&map, "end") {
                edit.end_time = value_time(&map, "end", office)?;
                if edit.end_time.is_none() {
                    return Err(Error::invalid("Invalid date format"));
                }
            } else if has(&map, "start") {
                edit.start_time = value_time(&map, "start", office)?;
                if edit.start_time.is_none() {
                    return Err(Error::invalid("Invalid date format"));
                }
            }
            store::update(tx, &user, id, edit)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "event": serde_json::to_value(event)?,
        "message": "Event resized successfully",
    })))
}

// ---------------------------------------------------------------- v1 API

#[derive(Debug, Default, Deserialize)]
pub struct ListQuery {
    start: Option<String>,
    end: Option<String>,
}

/// GET /api/v1/calendar/events
pub async fn v1_list(c: Ctx, Query(q): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let events = c
        .read(move |r| {
            let office = r.office_zone()?;
            let start = q
                .start
                .as_deref()
                .and_then(|s| rules::parse_time(s, office).ok());
            let end = q
                .end
                .as_deref()
                .and_then(|s| rules::parse_time(s, office).ok());
            store::in_range(r, user.id, start, end)
        })
        .await?;
    Ok(Json(json!({"events": events})))
}

/// GET /api/v1/calendar/events/{id}
pub async fn v1_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let event = c.read(move |r| store::own_event(r, &user, id)).await?;
    Ok(Json(json!({"event": event})))
}

/// POST /api/v1/calendar/events
pub async fn v1_create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let map = obj(&body)?.clone();
    let missing: Vec<&str> = ["title", "start_time", "end_time"]
        .into_iter()
        .filter(|field| {
            !has(&map, field)
                || matches!(map.get(*field), Some(Value::Null))
                || matches!(map.get(*field), Some(Value::String(s)) if s.trim().is_empty())
        })
        .collect();
    if !missing.is_empty() {
        return Err(Error::invalid(format!(
            "Missing required fields: {}",
            missing.join(", ")
        )));
    }
    let event = c
        .write(move |tx| {
            let office = tx.office_zone()?;
            let start_text = value_string(&map, "start_time")?.unwrap_or_default();
            let end_text = value_string(&map, "end_time")?.unwrap_or_default();
            let start_time = rules::parse_time(&start_text, office)
                .map_err(|_| Error::invalid("Invalid start/end time"))?;
            let end_time = rules::parse_time(&end_text, office)
                .map_err(|_| Error::invalid("Invalid start/end time"))?;
            if end_time <= start_time {
                return Err(Error::invalid("Invalid start/end time"));
            }
            let new = NewEvent {
                title: value_string(&map, "title")?.unwrap_or_default(),
                description: value_string(&map, "description")?,
                start_time,
                end_time,
                all_day: value_bool(&map, "all_day")?.unwrap_or(false),
                location: value_string(&map, "location")?,
                event_type: value_string(&map, "event_type")?.unwrap_or_else(|| "event".to_owned()),
                project_id: value_i64(&map, "project_id")?,
                task_id: value_i64(&map, "task_id")?,
                client_id: value_i64(&map, "client_id")?,
                is_recurring: false,
                recurrence_rule: None,
                recurrence_end_date: None,
                reminder_minutes: value_i64(&map, "reminder_minutes")?,
                color: value_string(&map, "color")?,
                is_private: value_bool(&map, "is_private")?.unwrap_or(false),
            };
            store::create(tx, user.id, new)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Event created successfully",
            "event": event,
        })),
    ))
}

/// PUT and PATCH /api/v1/calendar/events/{id}
pub async fn v1_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = obj(&body)?.clone();
    let event = c
        .write(move |tx| {
            let office = tx.office_zone()?;
            let edit = Edit {
                title: patch_value(&map, "title", || value_string(&map, "title"))?,
                description: patch(&map, "description", || value_string(&map, "description"))?,
                start_time: value_time(&map, "start_time", office)?,
                end_time: value_time(&map, "end_time", office)?,
                location: patch(&map, "location", || value_string(&map, "location"))?,
                event_type: patch_value(&map, "event_type", || value_string(&map, "event_type"))?,
                color: patch(&map, "color", || value_string(&map, "color"))?,
                is_private: value_bool(&map, "is_private")?,
                reminder_minutes: patch(&map, "reminder_minutes", || {
                    value_i64(&map, "reminder_minutes")
                })?,
                ..Edit::default()
            };
            store::update(tx, &user, id, edit)
        })
        .await?;
    Ok(Json(json!({
        "message": "Event updated successfully",
        "event": event,
    })))
}

/// DELETE /api/v1/calendar/events/{id}
pub async fn v1_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Event deleted successfully"})))
}

// ---------------------------------------------------------------- options and today

/// GET /api/v1/calendar/options: what the event form and the calendar page need.
pub async fn options(c: Ctx) -> Result<Json<OptionsReply>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            Ok(OptionsReply {
                projects: store::project_choices(r, &user)?,
                clients: store::client_choices(r, &user)?,
                tasks: store::task_choices(r, user.id)?,
                snap_minutes: rules::snap_minutes(r, user.id)?,
                type_colors: rules::type_colors(r, user.id)?,
                default_view: rules::default_view(r, user.id)?,
                event_types: rules::EVENT_TYPES.iter().map(|t| (*t).to_owned()).collect(),
                reminder_choices: rules::REMINDER_CHOICES.to_vec(),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// GET /api/v1/calendar/recurring-blocks: the recurring time blocks of the person, read only.
pub async fn recurring_blocks(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let blocks = c.read(move |r| store::recurring_blocks(r, user.id)).await?;
    Ok(Json(json!({"blocks": blocks})))
}

/// GET /api/summary/today
pub async fn summary_today(c: Ctx) -> Result<Json<store::TodaySummary>> {
    let user = c.user()?;
    let summary = c.read(move |r| store::today_summary(r, &user)).await?;
    Ok(Json(summary))
}

// ---------------------------------------------------------------- export

#[derive(Debug, Default, Deserialize)]
pub struct ExportQuery {
    start: Option<String>,
    end: Option<String>,
    format: Option<String>,
    project_id: Option<String>,
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// GET /api/calendar/export?start=&end=&format=ical|csv&project_id=
pub async fn export(c: Ctx, Query(q): Query<ExportQuery>) -> Result<Response> {
    let user = c.user()?;
    let start_text = q
        .start
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("start and end are required"))?
        .to_owned();
    let end_text = q
        .end
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("start and end are required"))?
        .to_owned();
    let format = q
        .format
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ical")
        .to_lowercase();
    if format != "ical" && format != "csv" {
        return Err(Error::invalid("Invalid format. Use \"ical\" or \"csv\""));
    }
    let project_id = query_id(q.project_id.as_deref());
    let (entries, tz, from, to, now_stamp) = c
        .read(move |r| {
            let office = r.office_zone()?;
            let start = rules::parse_time(&start_text, office)
                .map_err(|_| Error::invalid("Invalid date range"))?;
            let end = rules::parse_time(&end_text, office)
                .map_err(|_| Error::invalid("Invalid date range"))?;
            let tz = r.zone_of(&user)?;
            let entries = store::export_entries(r, user.id, start, end, project_id)?;
            let from = start.local(office).format("%Y%m%d").to_string();
            let to = end.local(office).format("%Y%m%d").to_string();
            let now_stamp = r.now().chrono().format("%Y%m%dT%H%M%SZ").to_string();
            Ok((entries, tz, from, to, now_stamp))
        })
        .await?;
    if format == "csv" {
        let mut lines = vec![
            "Date,Start Time,End Time,Project,Task,Duration (hours),Notes,Tags,Billable".to_owned(),
        ];
        for entry in &entries {
            let start_local = entry.start.local(tz);
            let fields = [
                start_local.format("%Y-%m-%d").to_string(),
                start_local.format("%H:%M").to_string(),
                match entry.end {
                    Some(end) => end.local(tz).format("%H:%M").to_string(),
                    None => "Active".to_owned(),
                },
                entry.project_name.clone().unwrap_or_default(),
                entry.task_name.clone().unwrap_or_default(),
                if entry.duration_hours.is_zero() {
                    String::new()
                } else {
                    rules::decimal_text(entry.duration_hours)
                },
                entry.notes.clone().unwrap_or_default(),
                entry.tags.clone().unwrap_or_default(),
                if entry.billable { "Yes" } else { "No" }.to_owned(),
            ];
            lines.push(
                fields
                    .iter()
                    .map(|f| csv_field(f))
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        let body = lines.join("\r\n") + "\r\n";
        let name = format!("calendar_export_{from}_to_{to}.csv");
        Ok((
            [
                (header::CONTENT_TYPE, "text/csv".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{name}\""),
                ),
            ],
            body,
        )
            .into_response())
    } else {
        let mut lines = vec![
            "BEGIN:VCALENDAR".to_owned(),
            "VERSION:2.0".to_owned(),
            "PRODID:-//Time Will Bill//Calendar Export//EN".to_owned(),
            "CALSCALE:GREGORIAN".to_owned(),
            "METHOD:PUBLISH".to_owned(),
        ];
        for entry in &entries {
            let Some(end) = entry.end else {
                continue;
            };
            let start_local: NaiveDateTime = entry.start.local(tz);
            let end_local: NaiveDateTime = end.local(tz);
            let mut title = entry
                .project_name
                .clone()
                .unwrap_or_else(|| "Time Entry".to_owned());
            if let Some(task) = &entry.task_name {
                title.push_str(&format!(" - {task}"));
            }
            let mut description = Vec::new();
            if let Some(notes) = &entry.notes {
                description.push(format!("Notes: {notes}"));
            }
            if let Some(tags) = &entry.tags {
                description.push(format!("Tags: {tags}"));
            }
            description.push(format!(
                "Billable: {}",
                if entry.billable { "Yes" } else { "No" }
            ));
            lines.extend([
                "BEGIN:VEVENT".to_owned(),
                format!("UID:{}@timetracker", entry.id),
                format!("DTSTAMP:{now_stamp}"),
                format!("DTSTART:{}", start_local.format("%Y%m%dT%H%M%S")),
                format!("DTEND:{}", end_local.format("%Y%m%dT%H%M%S")),
                format!("SUMMARY:{title}"),
                format!("DESCRIPTION:{}", description.join(" | ")),
                "END:VEVENT".to_owned(),
            ]);
        }
        lines.push("END:VCALENDAR".to_owned());
        let body = lines.join("\r\n");
        let name = format!("calendar_export_{from}_to_{to}.ics");
        Ok((
            [
                (header::CONTENT_TYPE, "text/calendar".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{name}\""),
                ),
            ],
            body,
        )
            .into_response())
    }
}
