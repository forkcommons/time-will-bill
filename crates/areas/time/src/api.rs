//! The doors of the time area: timer, time entries, timesheet, favourites, approvals and focus.

use std::collections::BTreeMap;

use chrono::NaiveTime;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::body::{Bytes, to_bytes};
use twb_core::axum::extract::{FromRequest, Request};
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{
    Ctx, Date, Dec4, Error, Instant, Json, Path, Query, Reader, Result, Tx, Upload, User,
};

use crate::extras;
use crate::rules;
use crate::store::{self, Entry, EntryPatch, NewEntry};
use crate::timesheet;

/// The note a registered area gives after hours were saved for this person (the overwork note).
fn overwork_notice(tx: &Tx, owner_id: i64, day: Date) -> Result<Option<Value>> {
    match tx.registry().save_note() {
        Some(hook) => hook(tx, owner_id, day),
        None => Ok(None),
    }
}

fn with_notice(mut reply: Value, notice: Option<Value>) -> Value {
    if let Some(note) = notice {
        reply["notice"] = note;
    }
    reply
}

/// The budget warnings of the entry this person is about to save (from the budgets area). The
/// time area shows them in its reply; the check runs before the entry is written, so the entry
/// is not counted twice. A project the actor cannot open gives no warnings.
fn budget_warnings(
    tx: &Tx,
    user: &User,
    project_id: Option<i64>,
    task_id: Option<i64>,
    day: Date,
    seconds: i64,
) -> Result<Vec<twb_budgets::store::TimesheetWarning>> {
    let Some(project_id) = project_id else {
        return Ok(Vec::new());
    };
    if seconds <= 0 {
        return Ok(Vec::new());
    }
    let hours = Dec4::hours_from_seconds(seconds)?;
    match twb_budgets::store::timesheet_warnings(tx, user, project_id, task_id, day, hours) {
        Ok(list) => Ok(list),
        Err(e) if e.code == "not_found" => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn body_or_default<T: DeserializeOwned + Default>(bytes: &Bytes) -> Result<T> {
    let trimmed = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .collect::<Vec<u8>>();
    if trimmed.is_empty() || trimmed == b"null" {
        return Ok(T::default());
    }
    serde_json::from_slice(bytes).map_err(|_| Error::invalid("The request could not be read."))
}

fn parse_date(raw: &str, fallback: Date) -> Date {
    Date::parse(raw.trim()).unwrap_or(fallback)
}

fn flag(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

// ---------------------------------------------------------------- timer

fn owner_tz(r: &Reader, user_id: i64) -> Result<twb_core::Tz> {
    store::zone_of(r, user_id)
}

pub fn timer_status_json(r: &Reader, user: &User) -> Result<Value> {
    let idle_timeout_minutes: i64 = r.setting("idle_timeout_minutes").unwrap_or(30);
    let action: String = r
        .setting("idle_unanswered_action")
        .unwrap_or_else(|_| "review".to_owned());
    let idle_unanswered_action = if action == "auto_stop" {
        "auto_stop"
    } else {
        "review"
    };
    let active = store::active_timer(r, user.id)?;
    match active {
        None => Ok(json!({
            "active": false,
            "timer": null,
            "idle_timeout_minutes": idle_timeout_minutes,
            "idle_unanswered_action": idle_unanswered_action,
            "idle_notified": false,
            "needs_review": false,
        })),
        Some(e) => Ok(json!({
            "active": true,
            "timer": {
                "id": e.id,
                "project_id": e.project_id,
                "project_name": e.project,
                "task_id": e.task_id,
                "task_name": e.task,
                "client_name": e.client,
                "start_time": e.start_time,
                "current_duration": e.current_duration,
                "duration_formatted": e.duration_formatted,
                "paused": e.paused,
                "paused_at": e.paused_at,
                "break_seconds": e.break_seconds,
                "break_formatted": e.break_formatted,
                "idle_notified": e.idle_notified,
                "idle_notified_at": e.idle_notified_at,
                "needs_review": e.needs_review,
                "idle_flagged_at": e.idle_flagged_at,
                "last_heartbeat_at": e.last_heartbeat_at,
                "notes": e.notes,
                "tags": e.tags,
                "entry": e,
            },
            "idle_timeout_minutes": idle_timeout_minutes,
            "idle_unanswered_action": idle_unanswered_action,
            "idle_notified": e.idle_notified,
            "needs_review": e.needs_review,
        })),
    }
}

pub async fn timer_status(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    c.read(move |r| timer_status_json(r, &user)).await.map(Json)
}

#[derive(Debug, Default, Deserialize)]
pub struct TimerStartInput {
    #[serde(default)]
    project_id: Option<i64>,
    #[serde(default)]
    client_id: Option<i64>,
    #[serde(default)]
    task_id: Option<i64>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    template_id: Option<i64>,
    #[serde(default)]
    start_time_override: Option<String>,
}

pub async fn timer_start(c: Ctx, bytes: Bytes) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let input: TimerStartInput = body_or_default(&bytes)?;
    if input.project_id.is_none() && input.client_id.is_none() && input.template_id.is_none() {
        return Err(Error::field(
            "project_id",
            "Either project_id or client_id must be provided",
        ));
    }
    if input.task_id.is_some() && input.project_id.is_none() {
        return Err(Error::field(
            "task_id",
            "task_id can only be set when project_id is provided",
        ));
    }
    let entry = c
        .write(move |tx| {
            store::start_timer(
                tx,
                &user,
                input.project_id,
                input.client_id,
                input.task_id,
                input.notes,
                input.template_id,
                input.start_time_override.as_deref(),
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Timer started successfully", "success": true, "timer": entry})),
    ))
}

#[derive(Debug, Default, Deserialize)]
pub struct StopInput {
    #[serde(default)]
    stop_time: Option<String>,
    #[serde(default)]
    entry_id: Option<i64>,
}

pub async fn timer_stop(c: Ctx, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: StopInput = body_or_default(&bytes)?;
    let owner_id = user.id;
    let (entry, notice) = c
        .write(move |tx| {
            let stop_time = match input
                .stop_time
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(raw) => {
                    let tz = owner_tz(tx, user.id)?;
                    Some(store::parse_instant(raw, tz).map_err(|_| {
                        Error::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_stop_time",
                            "Invalid stop_time format",
                        )
                    })?)
                }
                None => None,
            };
            let entry = store::stop_timer(tx, &user, input.entry_id, stop_time)?;
            let notice = if entry.user_id == owner_id {
                overwork_notice(tx, owner_id, entry.work_date)?
            } else {
                None
            };
            Ok((entry, notice))
        })
        .await?;
    let project_name = entry.project.clone().or_else(|| entry.client.clone());
    Ok(Json(with_notice(
        json!({
            "message": "Timer stopped successfully",
            "success": true,
            "time_entry": entry,
            "duration": entry.duration_formatted,
            "duration_formatted": entry.duration_formatted,
            "project_name": project_name,
        }),
        notice,
    )))
}

pub async fn timer_pause(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let entry = c.write(move |tx| store::pause_timer(tx, &user)).await?;
    Ok(Json(
        json!({"message": "Timer paused", "success": true, "time_entry": entry}),
    ))
}

pub async fn timer_resume(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let entry = c.write(move |tx| store::resume_timer(tx, &user)).await?;
    Ok(Json(
        json!({"message": "Timer resumed", "success": true, "time_entry": entry}),
    ))
}

pub async fn timer_heartbeat(c: Ctx) -> Result<StatusCode> {
    let user = c.user()?;
    c.write(move |tx| store::heartbeat(tx, &user)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Default, Deserialize)]
pub struct ReviewInput {
    #[serde(default)]
    action: String,
    #[serde(default)]
    end_time: Option<String>,
}

pub async fn timer_review(c: Ctx, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: ReviewInput = body_or_default(&bytes)?;
    let (stopped, entry) = c
        .write(move |tx| store::review_timer(tx, &user, &input.action, input.end_time.as_deref()))
        .await?;
    let mut reply = json!({"ok": true, "stopped": stopped});
    if let Some(e) = entry {
        reply["time_entry"] = serde_json::to_value(e)?;
    }
    Ok(Json(reply))
}

#[derive(Debug, Default, Deserialize)]
pub struct IdleResponseInput {
    #[serde(default)]
    answer: String,
    #[serde(default)]
    notified_at: Option<String>,
}

pub async fn timer_idle_response(c: Ctx, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: IdleResponseInput = body_or_default(&bytes)?;
    let (already_resolved, stopped, entry) = c
        .write(move |tx| {
            store::idle_response(tx, &user, &input.answer, input.notified_at.as_deref())
        })
        .await?;
    let mut reply = json!({"ok": true, "already_resolved": already_resolved, "stopped": stopped});
    if let Some(e) = entry {
        reply["time_entry"] = serde_json::to_value(e)?;
    }
    Ok(Json(reply))
}

#[derive(Debug, Default, Deserialize)]
pub struct AdjustInput {
    #[serde(default)]
    delta_minutes: i64,
}

pub async fn timer_adjust(c: Ctx, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: AdjustInput = body_or_default(&bytes)?;
    let entry = c
        .write(move |tx| store::adjust_timer(tx, &user, input.delta_minutes))
        .await?;
    Ok(Json(json!({
        "success": true,
        "start_time": entry.start_time,
        "time_entry": entry,
    })))
}

#[derive(Debug, Default, Deserialize)]
pub struct SetStartInput {
    #[serde(default)]
    start_time: Option<String>,
}

pub async fn timer_set_start(c: Ctx, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: SetStartInput = body_or_default(&bytes)?;
    let raw = input.start_time.unwrap_or_default();
    if raw.trim().is_empty() {
        return Err(Error::field("start_time", "Start time is required"));
    }
    let entry = c
        .write(move |tx| store::set_timer_start(tx, &user, &raw))
        .await?;
    Ok(Json(json!({
        "success": true,
        "start_time": entry.start_time,
        "duration_formatted": entry.duration_formatted,
        "current_duration": entry.current_duration,
        "time_entry": entry,
    })))
}

#[derive(Debug, Default, Deserialize)]
pub struct SwitchInput {
    #[serde(default)]
    project_id: Option<i64>,
}

pub async fn timer_switch_project(c: Ctx, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: SwitchInput = body_or_default(&bytes)?;
    let project_id = input
        .project_id
        .ok_or_else(|| Error::field("project_id", "project_id is required"))?;
    let (entry, name) = c
        .write(move |tx| store::switch_project(tx, &user, project_id))
        .await?;
    Ok(Json(json!({
        "success": true,
        "timer": {
            "id": entry.id,
            "project_id": entry.project_id,
            "project_name": name,
            "task_id": entry.task_id,
            "client_name": entry.client,
            "start_time": entry.start_time,
            "current_duration": entry.current_duration,
            "paused": entry.paused,
            "entry": entry,
        }
    })))
}

/// Start a timer again from a finished entry (the old resume-by-id).
pub async fn timer_resume_entry(
    c: Ctx,
    Path(entry_id): Path<i64>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let entry = c
        .write(move |tx| {
            let old = store::get(tx, entry_id)?;
            if old.user_id != user.id && !user.is_admin {
                return Err(Error::not_found("Time entry not found"));
            }
            let mut notes = old.notes.clone();
            let project_id = old.project_id;
            let client_id = old.client_id;
            let task_id = old.task_id;
            let entry = store::start_timer(
                tx,
                &user,
                project_id,
                if project_id.is_some() {
                    None
                } else {
                    client_id
                },
                task_id,
                notes.take(),
                None,
                None,
            )?;
            Ok(entry)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "message": "Timer resumed", "timer": entry})),
    ))
}

pub async fn timer_projects(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let projects = c.read(move |r| extras::active_projects(r, &user)).await?;
    let simple: Vec<Value> = projects
        .iter()
        .map(|p| json!({"id": p.id, "name": p.name}))
        .collect();
    Ok(Json(json!({"projects": simple})))
}

#[derive(Debug, Deserialize)]
pub struct NotesQuery {
    project_id: Option<i64>,
}

pub async fn timer_notes_suggestions(c: Ctx, Query(q): Query<NotesQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| extras::notes_suggestions(r, user.id, q.project_id))
        .await?;
    Ok(Json(json!({"ok": true, "suggestions": list})))
}

#[derive(Debug, Serialize, TS)]
pub struct FocusPanel {
    pub active: Option<extras::FocusSession>,
    pub defaults: FocusDefaultsOut,
    pub summary: extras::FocusSummary,
}

#[derive(Debug, Serialize, TS)]
pub struct FocusDefaultsOut {
    pub pomodoro_length: i64,
    pub short_break_length: i64,
    pub long_break_length: i64,
    pub long_break_interval: i64,
}

#[derive(Debug, Serialize, TS)]
pub struct TimerPage {
    #[ts(type = "unknown")]
    pub status: Value,
    pub projects: Vec<TimerPageProject>,
    pub clients: Vec<extras::ClientChoice>,
    pub recent_projects: Vec<extras::RecentProject>,
    pub templates: Vec<extras::TemplateChoice>,
    pub favorites: Vec<extras::Favorite>,
    pub tasks: Vec<extras::TaskOption>,
    pub users: Vec<extras::UserChoice>,
    pub focus: FocusPanel,
    pub notes_suggestions: Vec<String>,
    pub tags: Vec<String>,
    pub settings: TimerPageSettings,
}

#[derive(Debug, Serialize, TS)]
pub struct TimerPageProject {
    pub id: i64,
    pub name: String,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub billable: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct TimerPageSettings {
    pub require_task: bool,
    pub require_description: bool,
    pub min_length: i64,
    pub idle_timeout_minutes: i64,
    pub idle_unanswered_action: String,
    pub rounding_minutes: i64,
    pub rounding_method: String,
    pub single_active_timer: bool,
}

pub async fn timer_page(c: Ctx) -> Result<Json<TimerPage>> {
    let user = c.user()?;
    let page = c
        .read(move |r| {
            let status = timer_status_json(r, &user)?;
            let projects: Vec<TimerPageProject> = extras::active_projects(r, &user)?
                .into_iter()
                .map(|p| TimerPageProject {
                    id: p.id,
                    name: p.name,
                    client_id: p.client_id,
                    client_name: p.client_name,
                    billable: p.billable,
                })
                .collect();
            let active = store::active_timer(r, user.id)?;
            let tasks = match active.as_ref().and_then(|e| e.project_id) {
                Some(pid) => extras::project_tasks(r, &user, pid).unwrap_or_default(),
                None => Vec::new(),
            };
            let defaults = extras::focus_defaults(r, user.id)?;
            let focus = FocusPanel {
                active: extras::active_focus_session(r, user.id)?,
                defaults: FocusDefaultsOut {
                    pomodoro_length: defaults.pomodoro_length,
                    short_break_length: defaults.short_break_length,
                    long_break_length: defaults.long_break_length,
                    long_break_interval: defaults.long_break_interval,
                },
                summary: extras::focus_summary(r, user.id, 7)?,
            };
            let req = rules::requirements(r)?;
            let rounding = rules::rounding_for(r, user.id)?;
            let settings = TimerPageSettings {
                require_task: req.require_task,
                require_description: req.require_description,
                min_length: req.min_length,
                idle_timeout_minutes: r.setting("idle_timeout_minutes").unwrap_or(30),
                idle_unanswered_action: r
                    .setting::<String>("idle_unanswered_action")
                    .unwrap_or_else(|_| "review".to_owned()),
                rounding_minutes: rounding.minutes,
                rounding_method: match rounding.method {
                    rules::Method::Nearest => "nearest".into(),
                    rules::Method::Up => "up".into(),
                    rules::Method::Down => "down".into(),
                    rules::Method::Boundary => "boundary".into(),
                },
                single_active_timer: r.setting("single_active_timer").unwrap_or(true),
            };
            Ok(TimerPage {
                status,
                projects,
                clients: extras::active_clients(r, &user)?,
                recent_projects: extras::recent_projects(r, user.id, 5)?,
                templates: extras::templates_for_user(r, user.id, 5)?,
                favorites: extras::list_favorites(r, user.id)?,
                tasks,
                users: if user.is_admin {
                    extras::active_users(r)?
                } else {
                    Vec::new()
                },
                focus,
                notes_suggestions: extras::notes_suggestions(r, user.id, None)?,
                tags: twb_notes::tags::recent(r, user.id, Some(30))?,
                settings,
            })
        })
        .await?;
    Ok(Json(page))
}

// ---------------------------------------------------------------- time entries

#[derive(Debug, Default, Deserialize)]
pub struct EntryListQuery {
    project_id: Option<i64>,
    user_id: Option<i64>,
    client_id: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
    paid: Option<String>,
    billable: Option<String>,
    source: Option<String>,
    include_active: Option<String>,
    search: Option<String>,
    q: Option<String>,
    tag: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
    #[serde(flatten)]
    extra: BTreeMap<String, String>,
}

struct Filters {
    user_id: Option<i64>,
    project_id: Option<i64>,
    client_id: Option<i64>,
    start_date: Option<Date>,
    end_date: Option<Date>,
    paid: Option<bool>,
    billable: Option<bool>,
    source: Option<String>,
    include_active: bool,
    search: Option<String>,
    tag: Option<String>,
    /// Clients whose custom fields match the `custom_field_<key>` filters; None when no filter.
    client_custom_ids: Option<Vec<i64>>,
}

fn build_filters(r: &Reader, user: &User, q: &EntryListQuery) -> Result<Filters> {
    let can_view_all = user.is_admin || user.can("view_all_time_entries");
    if let Some(uid) = q.user_id
        && uid != user.id
        && !can_view_all
    {
        return Err(store::forbidden("Access denied"));
    }
    let owner = match q.user_id {
        Some(uid) if can_view_all => Some(uid),
        Some(uid) if uid == user.id => Some(uid),
        _ if !can_view_all => Some(user.id),
        _ => None,
    };
    let start_date = match q
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(
            Date::parse(raw)
                .map_err(|_| Error::field("start_date", "Enter a date, like 2026-03-04."))?,
        ),
        None => None,
    };
    let end_date = match q
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(
            Date::parse(raw)
                .map_err(|_| Error::field("end_date", "Enter a date, like 2026-03-04."))?,
        ),
        None => None,
    };
    let search = q
        .search
        .clone()
        .or_else(|| q.q.clone())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let mut custom_filter = BTreeMap::new();
    for (name, value) in &q.extra {
        if let Some(field_key) = name.strip_prefix("custom_field_") {
            let value = value.trim();
            if !field_key.is_empty() && !value.is_empty() {
                custom_filter.insert(
                    field_key.to_owned(),
                    serde_json::Value::String(value.to_owned()),
                );
            }
        }
    }
    let client_custom_ids = if custom_filter.is_empty() {
        None
    } else {
        Some(twb_notes::custom_fields::matching_clients(
            r,
            &custom_filter,
        )?)
    };
    Ok(Filters {
        user_id: owner,
        project_id: q.project_id,
        client_id: q.client_id,
        start_date,
        end_date,
        paid: flag(q.paid.as_deref()),
        billable: flag(q.billable.as_deref()),
        source: q
            .source
            .clone()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        include_active: flag(q.include_active.as_deref()) == Some(true),
        search,
        tag: q
            .tag
            .clone()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        client_custom_ids,
    })
}

const BILLED_CLAUSE: &str = "(coalesce(t.paid, 0) = 1 OR EXISTS (SELECT 1 FROM invoice_time_links l
    JOIN invoices i ON i.id = l.invoice_id WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.status <> 'draft'))";

fn where_clause(f: &Filters, values: &mut Vec<twb_core::rusqlite::types::Value>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(uid) = f.user_id {
        parts.push("t.user_id = ?".to_owned());
        values.push(uid.into());
    }
    if let Some(pid) = f.project_id {
        parts.push("t.project_id = ?".to_owned());
        values.push(pid.into());
    }
    if let Some(cid) = f.client_id {
        parts.push("(t.client_id = ? OR p.client_id = ?)".to_owned());
        values.push(cid.into());
        values.push(cid.into());
    }
    if let Some(d) = f.start_date {
        parts.push("t.work_date >= ?".to_owned());
        values.push(d.to_string().into());
    }
    if let Some(d) = f.end_date {
        parts.push("t.work_date <= ?".to_owned());
        values.push(d.to_string().into());
    }
    if let Some(b) = f.billable {
        parts.push("t.billable = ?".to_owned());
        values.push((b as i64).into());
    }
    if let Some(paid) = f.paid {
        parts.push(if paid {
            BILLED_CLAUSE.to_string()
        } else {
            format!("NOT {BILLED_CLAUSE}")
        });
    }
    if let Some(source) = &f.source {
        parts.push("t.source = ?".to_owned());
        values.push(source.clone().into());
    }
    if !f.include_active {
        parts.push("t.end_time IS NOT NULL".to_owned());
    }
    if let Some(search) = &f.search {
        parts.push("(twb_lower(t.notes) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(t.tags) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(p.name) LIKE twb_lower(?) ESCAPE '\\' OR twb_lower(k.name) LIKE twb_lower(?) ESCAPE '\\')".to_owned());
        let like = format!(
            "%{}%",
            search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        for _ in 0..4 {
            values.push(like.clone().into());
        }
    }
    if let Some(ids) = &f.client_custom_ids {
        if ids.is_empty() {
            parts.push("0=1".to_owned());
        } else {
            let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
            parts.push(format!("coalesce(t.client_id, p.client_id) IN ({list})"));
        }
    }
    if let Some(tag) = &f.tag {
        parts.push("twb_lower(t.tags) LIKE twb_lower(?) ESCAPE '\\'".to_owned());
        let like = format!(
            "%{}%",
            tag.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        values.push(like.into());
    }
    if parts.is_empty() {
        "1=1".to_owned()
    } else {
        parts.join(" AND ")
    }
}

fn order_clause(sort: Option<&str>) -> &'static str {
    match sort.map(str::trim) {
        Some("start_time") => " ORDER BY t.start_time ASC, t.id ASC",
        Some("-work_date") => " ORDER BY t.work_date DESC, t.start_time DESC, t.id DESC",
        Some("work_date") => " ORDER BY t.work_date ASC, t.start_time ASC, t.id ASC",
        Some("-duration_seconds") => " ORDER BY coalesce(t.duration_seconds, 0) DESC, t.id DESC",
        Some("duration_seconds") => " ORDER BY coalesce(t.duration_seconds, 0) ASC, t.id ASC",
        Some("-user_id") => " ORDER BY t.user_id DESC, t.start_time DESC",
        Some("user_id") => " ORDER BY t.user_id ASC, t.start_time DESC",
        Some("-project_id") => " ORDER BY t.project_id DESC, t.start_time DESC",
        Some("project_id") => " ORDER BY t.project_id ASC, t.start_time DESC",
        _ => " ORDER BY t.start_time DESC, t.id DESC",
    }
}

fn query_entries(
    r: &Reader,
    f: &Filters,
    sort: Option<&str>,
    limit: Option<i64>,
    offset: i64,
) -> Result<Vec<Entry>> {
    let mut values = Vec::new();
    let condition = where_clause(f, &mut values);
    let mut sql = format!("{} WHERE {condition}{}", store::SELECT, order_clause(sort));
    if let Some(limit) = limit {
        sql.push_str(&format!(" LIMIT {limit} OFFSET {offset}"));
    }
    let now = r.now();
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
        store::read_entry_for_sql(x, now)
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn count_entries(r: &Reader, f: &Filters) -> Result<i64> {
    let mut values = Vec::new();
    let condition = where_clause(f, &mut values);
    let sql = format!(
        "SELECT count(*) FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN tasks k ON k.id = t.task_id WHERE {condition}"
    );
    Ok(
        r.query_row(&sql, twb_core::rusqlite::params_from_iter(values), |x| {
            x.get(0)
        })?,
    )
}

pub async fn entries_list(c: Ctx, Query(q): Query<EntryListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let filters = build_filters(r, &user, &q)?;
            let total = count_entries(r, &filters)?;
            let page = q.page.unwrap_or(1).max(1);
            let per_page = q.per_page.unwrap_or(50).clamp(1, 100);
            let entries = query_entries(
                r,
                &filters,
                q.sort.as_deref(),
                Some(per_page as i64),
                ((page - 1) as i64) * per_page as i64,
            )?;
            let pages = (total.max(0) as u64).div_ceil(per_page as u64) as u32;
            let entries_value = serde_json::to_value(&entries)?;
            Ok(json!({
                "items": entries_value,
                "time_entries": entries_value.clone(),
                "total": total,
                "page": page,
                "per_page": per_page,
                "pagination": {
                    "page": page,
                    "per_page": per_page,
                    "total": total,
                    "pages": pages,
                    "has_next": page < pages,
                    "has_prev": page > 1,
                    "next_page": (page < pages).then(|| page + 1),
                    "prev_page": (page > 1).then(|| page - 1),
                }
            }))
        })
        .await?;
    Ok(Json(reply))
}

pub async fn entry_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let entry = c.read(move |r| store::visible(r, &user, id)).await?;
    Ok(Json(json!({"time_entry": entry})))
}

#[derive(Debug, Default, Deserialize)]
pub struct EntryCreateInput {
    #[serde(default)]
    user_id: Option<i64>,
    #[serde(default)]
    project_id: Option<i64>,
    #[serde(default)]
    client_id: Option<i64>,
    #[serde(default)]
    task_id: Option<i64>,
    #[serde(default)]
    start_time: Option<String>,
    #[serde(default)]
    end_time: Option<String>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    duration_seconds: Option<i64>,
    #[serde(default)]
    break_seconds: Option<i64>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    tags: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    billable: Option<bool>,
    #[serde(default)]
    paid: Option<bool>,
    #[serde(default)]
    invoice_number: Option<String>,
    #[serde(default)]
    custom_fields: Option<Value>,
}

fn check_lengths(input: &EntryCreateInput) -> Result<()> {
    if let Some(notes) = &input.notes
        && notes.chars().count() > 5000
    {
        return Err(Error::field("notes", "The notes are too long."));
    }
    if let Some(tags) = &input.tags
        && tags.chars().count() > 500
    {
        return Err(Error::field("tags", "There are too many tags."));
    }
    if let Some(inv) = &input.invoice_number
        && inv.chars().count() > 100
    {
        return Err(Error::field("invoice_number", "The reference is too long."));
    }
    Ok(())
}

struct ResolvedTimes {
    start: Instant,
    end: Option<Instant>,
    duration: Option<i64>,
}

fn resolve_times(r: &Reader, owner_id: i64, input: &EntryCreateInput) -> Result<ResolvedTimes> {
    let tz = owner_tz(r, owner_id)?;
    if input.start_time.is_none() {
        let day = match input
            .date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => Date::parse(raw)
                .map_err(|_| Error::field("date", "Enter a date, like 2026-03-04."))?,
            None => return Err(Error::field("start_time", "start_time is required")),
        };
        let seconds = input
            .duration_seconds
            .ok_or_else(|| Error::field("start_time", "start_time is required"))?;
        let (start, end) = timesheet::place_duration_entry(r, owner_id, day, seconds, None)?;
        return Ok(ResolvedTimes {
            start,
            end: Some(end),
            duration: Some(seconds),
        });
    }
    let start_raw = input.start_time.as_deref().unwrap_or("");
    let start = store::parse_instant(start_raw, tz)
        .map_err(|_| Error::field("start_time", "Enter a date and time."))?;
    let end = match input
        .end_time
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(
            store::parse_instant(raw, tz)
                .map_err(|_| Error::field("end_time", "Enter a date and time."))?,
        ),
        None => Some(start),
    };
    Ok(ResolvedTimes {
        start,
        end,
        duration: input.duration_seconds,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TimeIdemEnvelope {
    method: String,
    path: String,
    body: String,
    reply: Value,
}

enum TimeIdemStart {
    Proceed,
    Replay(u16, Value),
    Conflict,
    Mismatch,
}

pub async fn entry_create(
    c: Ctx,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let input: EntryCreateInput = body_or_default(&bytes)?;
    check_lengths(&input)?;
    // An API key call is handled by the core guard of this route; a person's call has its own
    // row here, tied to the person.
    let idem_key = if c.key_id.is_none() {
        headers
            .get("idempotency-key")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|k| !k.is_empty() && k.chars().count() <= 128)
            .map(str::to_owned)
    } else {
        None
    };
    let body_hash = twb_core::seal::Sealer::fingerprint_of(&bytes);
    let method = "POST".to_owned();
    let path = c.path.clone();
    if let Some(key) = &idem_key {
        let key = key.clone();
        let uid = user.id;
        let method_c = method.clone();
        let path_c = path.clone();
        let body_hash_c = body_hash.clone();
        let start = c
            .write(move |tx| -> Result<TimeIdemStart> {
                let now = tx.now();
                let cutoff = now.add_seconds(-24 * 3600);
                tx.execute(
                    "DELETE FROM time_idempotency_keys WHERE created_at < ?1",
                    [cutoff],
                )?;
                let key_hash = twb_core::auth::token_hash(tx, &key);
                let row: Option<(i64, String, Instant)> = tx
                    .query_row(
                        "SELECT response_status, response_body, created_at FROM time_idempotency_keys
                         WHERE user_id = ?1 AND scope = 'post_time_entry' AND key_hash = ?2",
                        params![uid, &key_hash],
                        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
                    )
                    .optional()?;
                if let Some((status, text, created_at)) = row {
                    if status == 0 {
                        if created_at >= now.add_seconds(-300) {
                            return Ok(TimeIdemStart::Conflict);
                        }
                        tx.execute(
                            "DELETE FROM time_idempotency_keys
                             WHERE user_id = ?1 AND scope = 'post_time_entry' AND key_hash = ?2",
                            params![uid, &key_hash],
                        )?;
                    } else {
                        match serde_json::from_str::<TimeIdemEnvelope>(&text) {
                            Ok(envelope)
                                if envelope.method == method_c
                                    && envelope.path == path_c
                                    && envelope.body == body_hash_c =>
                            {
                                return Ok(TimeIdemStart::Replay(
                                    u16::try_from(status).unwrap_or(201),
                                    envelope.reply,
                                ));
                            }
                            Ok(_) => return Ok(TimeIdemStart::Mismatch),
                            Err(_) => {
                                tx.execute(
                                    "DELETE FROM time_idempotency_keys
                                     WHERE user_id = ?1 AND scope = 'post_time_entry' AND key_hash = ?2",
                                    params![uid, &key_hash],
                                )?;
                            }
                        }
                    }
                }
                let placeholder = TimeIdemEnvelope {
                    method: method_c,
                    path: path_c,
                    body: body_hash_c,
                    reply: Value::Null,
                };
                tx.execute(
                    "INSERT INTO time_idempotency_keys
                         (user_id, scope, key_hash, response_status, response_body, created_at)
                     VALUES (?1, 'post_time_entry', ?2, 0, ?3, ?4)",
                    params![uid, &key_hash, serde_json::to_string(&placeholder)?, now],
                )?;
                Ok(TimeIdemStart::Proceed)
            })
            .await?;
        match start {
            TimeIdemStart::Replay(status, body) => {
                return Ok((
                    StatusCode::from_u16(status).unwrap_or(StatusCode::CREATED),
                    Json(body),
                ));
            }
            TimeIdemStart::Conflict => {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "idempotency_in_progress",
                    "A request with this Idempotency-Key is still running. Try again in a moment.",
                ));
            }
            TimeIdemStart::Mismatch => {
                return Err(Error::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "idempotency_mismatch",
                    "This Idempotency-Key was used with a different request.",
                ));
            }
            TimeIdemStart::Proceed => {}
        }
    }
    let actor_id = user.id;
    let entry_result = c
        .write(move |tx| {
            let owner_id = input.user_id.unwrap_or(actor_id);
            let times = resolve_times(tx, owner_id, &input)?;
            let warn_day = times.start.date_in(owner_tz(tx, owner_id)?);
            let break_seconds = input.break_seconds.unwrap_or(0).max(0);
            let warn_seconds = match (times.duration, times.end) {
                (Some(d), _) => d,
                (None, Some(end)) => end.seconds_since(times.start) - break_seconds,
                (None, None) => 0,
            };
            // The budget warnings of the entry that is about to be saved.
            let warnings = budget_warnings(
                tx,
                &user,
                input.project_id,
                input.task_id,
                warn_day,
                warn_seconds,
            )?;
            let mut new = NewEntry::new(times.start);
            new.user_id = input.user_id;
            new.project_id = input.project_id;
            new.client_id = input.client_id;
            new.task_id = input.task_id;
            new.end_time = times.end;
            new.duration_seconds = times.duration;
            new.break_seconds = input.break_seconds.unwrap_or(0);
            new.notes = input.notes.clone();
            new.tags = input.tags.clone();
            new.source = input.source.clone().unwrap_or_else(|| "api".to_owned());
            new.billable = input.billable;
            new.paid = input.paid.unwrap_or(false);
            new.invoice_number = input.invoice_number.clone();
            new.custom_fields = input.custom_fields.clone();
            let entry = store::save_entry(tx, &user, new)?;
            let notice = if entry.user_id == actor_id {
                overwork_notice(tx, actor_id, entry.work_date)?
            } else {
                None
            };
            Ok((entry, notice, warnings))
        })
        .await;
    let (entry, notice, warnings) = match entry_result {
        Ok(found) => found,
        Err(e) => {
            if let Some(key) = &idem_key {
                let key = key.clone();
                let uid = actor_id;
                let _ = c
                    .write(move |tx| {
                        let key_hash = twb_core::auth::token_hash(tx, &key);
                        tx.execute(
                            "DELETE FROM time_idempotency_keys
                             WHERE user_id = ?1 AND scope = 'post_time_entry'
                               AND key_hash = ?2 AND response_status = 0",
                            params![uid, &key_hash],
                        )?;
                        Ok(())
                    })
                    .await;
            }
            return Err(e);
        }
    };
    let reply = with_notice(
        json!({
            "message": "Time entry created successfully",
            "time_entry": entry,
            "warnings": warnings,
        }),
        notice,
    );
    if let Some(key) = idem_key {
        let body = reply.clone();
        let uid = actor_id;
        c.write(move |tx| {
            let key_hash = twb_core::auth::token_hash(tx, &key);
            let current: Option<String> = tx
                .query_row(
                    "SELECT response_body FROM time_idempotency_keys
                     WHERE user_id = ?1 AND scope = 'post_time_entry'
                       AND key_hash = ?2 AND response_status = 0",
                    params![uid, &key_hash],
                    |x| x.get(0),
                )
                .optional()?;
            if let Some(text) = current {
                let mut envelope =
                    serde_json::from_str::<TimeIdemEnvelope>(&text).unwrap_or(TimeIdemEnvelope {
                        method: String::new(),
                        path: String::new(),
                        body: String::new(),
                        reply: Value::Null,
                    });
                envelope.reply = body;
                tx.execute(
                    "UPDATE time_idempotency_keys SET response_status = 201, response_body = ?1
                     WHERE user_id = ?2 AND scope = 'post_time_entry'
                       AND key_hash = ?3 AND response_status = 0",
                    params![serde_json::to_string(&envelope)?, uid, &key_hash],
                )?;
            }
            Ok(())
        })
        .await?;
    }
    Ok((StatusCode::CREATED, Json(reply)))
}

fn sent<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Default, Deserialize)]
pub struct EntryUpdateInput {
    #[serde(default)]
    if_updated_at: Option<String>,
    #[serde(default)]
    project_id: Option<i64>,
    #[serde(default)]
    client_id: Option<i64>,
    #[serde(default)]
    task_id: Option<i64>,
    #[serde(default)]
    start_time: Option<String>,
    #[serde(default)]
    end_time: Option<String>,
    #[serde(default)]
    break_seconds: Option<i64>,
    #[serde(default, deserialize_with = "sent")]
    notes: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    tags: Option<Option<String>>,
    #[serde(default)]
    billable: Option<bool>,
    #[serde(default)]
    paid: Option<bool>,
    #[serde(default, deserialize_with = "sent")]
    invoice_number: Option<Option<String>>,
    #[serde(default)]
    custom_fields: Option<Value>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn text_patch(value: Option<Option<String>>) -> Option<String> {
    match value {
        None => None,
        Some(None) => Some(String::new()),
        Some(Some(s)) => Some(s),
    }
}

pub async fn entry_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<EntryUpdateInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let actor_id = user.id;
    let (entry, notice) = c
        .write(move |tx| {
            let old = store::get(tx, id)?;
            let tz = owner_tz(tx, old.user_id)?;
            let can_schedule = rules::may_edit_schedule(&user, old.user_id);
            let mut patch = EntryPatch {
                project_id: if can_schedule { input.project_id } else { None },
                client_id: if can_schedule { input.client_id } else { None },
                task_id: if can_schedule { input.task_id } else { None },
                break_seconds: if can_schedule {
                    input.break_seconds
                } else {
                    None
                },
                notes: text_patch(input.notes),
                tags: text_patch(input.tags),
                billable: input.billable,
                paid: input.paid,
                invoice_number: text_patch(input.invoice_number),
                source: input.source.clone(),
                custom_fields: input.custom_fields.clone(),
                reason: input.reason.clone(),
                ..EntryPatch::default()
            };
            if can_schedule
                && let Some(raw) = input
                    .start_time
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            {
                patch.start_time = Some(
                    store::parse_instant(raw, tz)
                        .map_err(|_| Error::field("start_time", "Invalid start_time"))?,
                );
            }
            if can_schedule
                && let Some(raw) = input
                    .end_time
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            {
                patch.end_time = Some(
                    store::parse_instant(raw, tz)
                        .map_err(|_| Error::field("end_time", "Invalid end_time"))?,
                );
            }
            if let Some(raw) = input
                .if_updated_at
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let tz_now = owner_tz(tx, user.id)?;
                patch.expected_updated_at = Some(
                    store::parse_instant(raw, tz_now)
                        .map_err(|_| Error::field("if_updated_at", "Invalid if_updated_at"))?,
                );
            }
            if let Some(notes) = &patch.notes
                && notes.chars().count() > 5000
            {
                return Err(Error::field("notes", "The notes are too long."));
            }
            let entry = store::change_entry(tx, &user, id, patch)?;
            let notice = if entry.user_id == actor_id {
                overwork_notice(tx, actor_id, entry.work_date)?
            } else {
                None
            };
            Ok((entry, notice))
        })
        .await?;
    Ok(Json(with_notice(
        json!({"message": "Time entry updated successfully", "time_entry": entry}),
        notice,
    )))
}

#[derive(Debug, Default, Deserialize)]
pub struct DeleteInput {
    #[serde(default)]
    reason: Option<String>,
}

pub async fn entry_delete(c: Ctx, Path(id): Path<i64>, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: DeleteInput = body_or_default(&bytes)?;
    c.write(move |tx| store::delete_entry(tx, &user, id, input.reason.as_deref()))
        .await?;
    Ok(Json(
        json!({"message": "Time entry deleted successfully", "success": true}),
    ))
}

pub async fn entry_preview(c: Ctx, Json(input): Json<EntryCreateInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            check_lengths(&input)?;
            let owner_id = input.user_id.unwrap_or(user.id);
            if owner_id != user.id && !user.is_admin {
                return Err(store::forbidden(
                    "Only admins can create time entries for other users",
                ));
            }
            let times = resolve_times(r, owner_id, &input)?;
            let ok = if input.task_id.is_some() && input.project_id.is_none() {
                return Err(Error::field(
                    "task_id",
                    "task_id can only be set when project_id is provided",
                ));
            } else if input.project_id.is_none() && input.client_id.is_none() {
                return Err(Error::field(
                    "project_id",
                    "Either project_id or client_id must be provided",
                ));
            } else {
                true
            };
            let mut checks = json!({"ok": ok, "locked_period": false, "overlapping_entry": false, "messages": []});
            let tz = owner_tz(r, owner_id)?;
            let start_day = times.start.date_in(tz);
            let end_day = times.end.unwrap_or(times.start).date_in(tz);
            let mut messages: Vec<Value> = Vec::new();
            for day in [start_day, end_day] {
                if let Some(lock) = store::lock_of(r, owner_id, day)? {
                    checks["ok"] = json!(false);
                    checks["locked_period"] = json!(true);
                    messages.push(json!(if lock.reason.trim().is_empty() {
                        "Timesheet period is closed for the selected date range".to_owned()
                    } else {
                        lock.reason
                    }));
                    break;
                }
            }
            if let Some(end) = times.end
                && end > times.start
            {
                let overlapping: i64 = r.query_row(
                    "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND end_time IS NOT NULL
                     AND start_time < ?3 AND end_time > ?2",
                    params![owner_id, times.start, end],
                    |x| x.get(0),
                )?;
                if overlapping > 0 {
                    checks["ok"] = json!(false);
                    checks["overlapping_entry"] = json!(true);
                    messages.push(json!("This time overlaps with an existing entry"));
                }
            }
            checks["messages"] = json!(messages);
            Ok(json!({
                "preview": true,
                "would_write": {
                    "user_id": owner_id,
                    "project_id": input.project_id,
                    "client_id": input.client_id,
                    "task_id": input.task_id,
                    "start_time": times.start,
                    "end_time": times.end,
                    "duration_seconds": times.duration.or_else(|| times.end.map(|e| e.seconds_since(times.start))),
                    "notes": input.notes,
                    "tags": input.tags,
                    "source": input.source.clone().unwrap_or_else(|| "api".to_owned()),
                    "billable": input.billable.unwrap_or(true),
                    "custom_fields": input.custom_fields,
                },
                "checks": checks,
            }))
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Deserialize)]
pub struct BulkInput {
    entry_ids: Vec<i64>,
    action: String,
    #[serde(default)]
    value: Option<Value>,
}

pub async fn entry_bulk(c: Ctx, Json(input): Json<BulkInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let result = c
        .write(move |tx| {
            store::bulk_action(
                tx,
                &user,
                &input.entry_ids,
                &input.action,
                input.value.as_ref(),
            )
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "affected": result.affected,
        "affected_ids": result.affected_ids,
        "skipped": result.skipped,
        "skipped_reasons": result.skipped_reasons,
    })))
}

// ---- exports and csv import ----

fn export_filename(start: Option<&str>, end: Option<&str>, ext: &str) -> String {
    format!(
        "time_entries_{}_to_{}.{ext}",
        start.filter(|s| !s.is_empty()).unwrap_or("all"),
        end.filter(|s| !s.is_empty()).unwrap_or("all")
    )
}

pub async fn entries_export_csv(
    c: Ctx,
    Query(q): Query<EntryListQuery>,
) -> Result<twb_core::axum::response::Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let (table, start, end) = c
        .read(move |r| {
            let filters = build_filters(r, &reader_user, &q)?;
            let entries = query_entries(r, &filters, None, None, 0)?;
            let mut table = twb_core::table::Table::new(
                "Time entries",
                vec![
                    twb_core::table::Column::new("id", "ID"),
                    twb_core::table::Column::new("user", "User"),
                    twb_core::table::Column::new("project", "Project"),
                    twb_core::table::Column::new("client", "Client"),
                    twb_core::table::Column::new("task", "Task"),
                    twb_core::table::Column::new("start_time", "Start Time"),
                    twb_core::table::Column::new("end_time", "End Time"),
                    twb_core::table::Column::new("duration_hours", "Duration (hours)").decimals(2),
                    twb_core::table::Column::new("duration_formatted", "Duration (formatted)"),
                    twb_core::table::Column::new("notes", "Notes"),
                    twb_core::table::Column::new("tags", "Tags"),
                    twb_core::table::Column::new("source", "Source"),
                    twb_core::table::Column::new("billable", "Billable"),
                    twb_core::table::Column::new("paid", "Paid"),
                    twb_core::table::Column::new("created_at", "Created At"),
                    twb_core::table::Column::new("updated_at", "Updated At"),
                ],
            );
            for e in &entries {
                table.row(vec![
                    e.id.into(),
                    e.user_display.clone().unwrap_or_default().into(),
                    e.project.clone().unwrap_or_default().into(),
                    e.client.clone().unwrap_or_default().into(),
                    e.task.clone().unwrap_or_default().into(),
                    e.start_time.to_string().into(),
                    e.end_time.map(|t| t.to_string()).into(),
                    e.duration_hours.into(),
                    e.duration_formatted.clone().into(),
                    e.notes.clone().unwrap_or_default().into(),
                    e.tags.clone().unwrap_or_default().into(),
                    e.source.clone().into(),
                    (if e.billable { "Yes" } else { "No" }).into(),
                    (if e.paid { "Yes" } else { "No" }).into(),
                    e.created_at.to_string().into(),
                    e.updated_at.to_string().into(),
                ]);
            }
            Ok((table, q.start_date.clone(), q.end_date.clone()))
        })
        .await?;
    let delimiter = {
        let d = c
            .read(|r| {
                Ok(r.setting::<String>("export_delimiter")
                    .unwrap_or_else(|_| ",".to_owned()))
            })
            .await?;
        d.chars().next().unwrap_or(',')
    };
    table.download(
        &user,
        twb_core::table::ExportFormat::Csv,
        &export_filename(start.as_deref(), end.as_deref(), "csv"),
        delimiter,
    )
}

pub async fn entries_export_pdf(
    c: Ctx,
    Query(q): Query<EntryListQuery>,
) -> Result<twb_core::axum::response::Response> {
    let user = c.user()?;
    let reader_user = user.clone();
    let (doc, start, end) = c
        .read(move |r| {
            let filters = build_filters(r, &reader_user, &q)?;
            let entries = query_entries(r, &filters, None, None, 0)?;
            let rows: Vec<Vec<String>> = entries
                .iter()
                .map(|e| {
                    vec![
                        e.work_date.to_string(),
                        e.user_display.clone().unwrap_or_default(),
                        e.project
                            .clone()
                            .or_else(|| e.client.clone())
                            .unwrap_or_default(),
                        e.task.clone().unwrap_or_default(),
                        e.duration_formatted.clone(),
                        e.notes.clone().unwrap_or_default(),
                        e.tags.clone().unwrap_or_default(),
                        if e.billable {
                            "Yes".to_owned()
                        } else {
                            "No".to_owned()
                        },
                        if e.paid {
                            "Yes".to_owned()
                        } else {
                            "No".to_owned()
                        },
                    ]
                })
                .collect();
            let total_seconds: i64 = entries.iter().map(|e| e.seconds).sum();
            let total = rules::format_clock(total_seconds);
            let mut table = twb_pdf::ReportTable::simple(
                &[
                    "Date",
                    "User",
                    "Project / Client",
                    "Task",
                    "Duration",
                    "Notes",
                    "Tags",
                    "Billable",
                    "Paid",
                ],
                rows,
            );
            table.totals = vec![
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                total,
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ];
            let mut doc = twb_pdf::ReportDoc::new("Time Entries Report");
            doc.heading = Some(r.setting::<String>("company_name").unwrap_or_default());
            if let Some(s) = q.start_date.as_deref().filter(|s| !s.is_empty()) {
                doc.meta_left.push(format!("From: {s}"));
            }
            if let Some(e) = q.end_date.as_deref().filter(|s| !s.is_empty()) {
                doc.meta_left.push(format!("To: {e}"));
            }
            doc.meta_right.push(format!("Generated: {}", r.now()));
            doc.sections.push(twb_pdf::ReportSection::Table(table));
            Ok((doc, q.start_date.clone(), q.end_date.clone()))
        })
        .await?;
    let bytes = twb_pdf::render_report(&doc).map_err(Error::internal)?;
    twb_core::files::download(
        bytes,
        &export_filename(start.as_deref(), end.as_deref(), "pdf"),
    )
}

/// A small CSV reader (quoted fields, commas, newlines in quotes).
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' {
            row.push(std::mem::take(&mut field));
            if !(row.len() == 1 && row[0].trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else if c != '\r' {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[derive(Debug, Default, Deserialize)]
pub struct ImportInput {
    #[serde(default)]
    csv: Option<String>,
    #[serde(default)]
    data: Option<String>,
}

pub async fn entry_import_csv(c: Ctx, req: Request) -> Result<Json<Value>> {
    let user = c.user()?;
    let content_type = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let text = if content_type.starts_with("multipart/form-data") {
        let upload = <Upload as FromRequest<()>>::from_request(req, &()).await?;
        if let Some(file) = upload.files.iter().find(|f| f.field == "file") {
            String::from_utf8_lossy(&file.bytes).into_owned()
        } else {
            upload
                .fields
                .get("file")
                .or_else(|| upload.fields.get("csv"))
                .or_else(|| upload.fields.get("data"))
                .cloned()
                .unwrap_or_default()
        }
    } else {
        let bytes = to_bytes(req.into_body(), 20 * 1024 * 1024)
            .await
            .map_err(|_| Error::invalid("The body could not be read."))?;
        if content_type.contains("json") {
            let input: ImportInput = body_or_default(&bytes)?;
            input.csv.or(input.data).unwrap_or_default()
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        }
    };
    if text.trim().is_empty() {
        return Err(store::bad("empty_csv", "Empty CSV"));
    }
    let rows = parse_csv(&text);
    let Some(header) = rows.first().cloned() else {
        return Err(store::bad("invalid_csv", "CSV must include a header row"));
    };
    let names: Vec<String> = header
        .iter()
        .map(|h| h.trim().to_lowercase().replace(' ', "_"))
        .collect();
    let find = |wanted: &[&str]| -> Option<usize> {
        names.iter().position(|n| wanted.iter().any(|w| n == w))
    };
    let col_project = find(&["project_id", "project"]);
    let col_start = find(&["start_time", "start"]);
    let col_end = find(&["end_time", "end"]);
    let col_task = find(&["task_id", "task"]);
    let col_notes = find(&["notes", "description"]);
    let col_tags = find(&["tags"]);
    let col_billable = find(&["billable"]);
    let result = c
        .write(move |tx| {
            let tz = owner_tz(tx, user.id)?;
            let mut created = 0i64;
            let mut errors: Vec<Value> = Vec::new();
            let mut failed = 0i64;
            for (index, row) in rows.iter().enumerate().skip(1) {
                let row_num = index + 1;
                let cell = |i: Option<usize>| -> String {
                    i.and_then(|i| row.get(i))
                        .map(|s| s.trim().to_owned())
                        .unwrap_or_default()
                };
                let fail = |reason: &str, errors: &mut Vec<Value>, failed: &mut i64| {
                    *failed += 1;
                    if errors.len() < 50 {
                        errors.push(json!({"row": row_num, "error": reason}));
                    }
                };
                let project_raw = cell(col_project);
                let project_id: i64 = match project_raw.parse() {
                    Ok(v) => v,
                    Err(_) => {
                        fail("project_id is required", &mut errors, &mut failed);
                        continue;
                    }
                };
                let owner = match User::load(tx, user.id)? {
                    Some(u) => u,
                    None => {
                        fail("user not found", &mut errors, &mut failed);
                        continue;
                    }
                };
                if !store::may_track(tx, &owner, project_id)? {
                    fail("no access to project", &mut errors, &mut failed);
                    continue;
                }
                let start = match store::parse_instant(&cell(col_start), tz) {
                    Ok(v) => v,
                    Err(_) => {
                        fail(
                            "start_time and end_time required (ISO 8601)",
                            &mut errors,
                            &mut failed,
                        );
                        continue;
                    }
                };
                let end = match store::parse_instant(&cell(col_end), tz) {
                    Ok(v) => v,
                    Err(_) => {
                        fail(
                            "start_time and end_time required (ISO 8601)",
                            &mut errors,
                            &mut failed,
                        );
                        continue;
                    }
                };
                let task_id = {
                    let raw = cell(col_task);
                    if raw.is_empty() {
                        None
                    } else {
                        match raw.parse::<i64>() {
                            Ok(v) => Some(v),
                            Err(_) => {
                                fail("Invalid task", &mut errors, &mut failed);
                                continue;
                            }
                        }
                    }
                };
                let notes = cell(col_notes);
                let tags = cell(col_tags);
                let billable_raw = cell(col_billable);
                let billable = if billable_raw.is_empty() {
                    None
                } else {
                    flag(Some(&billable_raw)).or(Some(true))
                };
                let mut new = NewEntry::new(start);
                new.project_id = Some(project_id);
                new.task_id = task_id;
                new.end_time = Some(end);
                new.notes = if notes.is_empty() { None } else { Some(notes) };
                new.tags = if tags.is_empty() { None } else { Some(tags) };
                new.source = "api".to_owned();
                new.billable = billable;
                new.skip_requirements = user.is_admin;
                match store::save_entry(tx, &user, new) {
                    Ok(_) => created += 1,
                    Err(e) => fail(&e.message, &mut errors, &mut failed),
                }
            }
            Ok(json!({"success": true, "created": created, "failed": failed, "errors": errors}))
        })
        .await?;
    Ok(Json(result))
}

#[derive(Debug, Deserialize)]
pub struct BulkCreateInput {
    project_id: Option<i64>,
    task_id: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
    start_time: Option<String>,
    end_time: Option<String>,
    notes: Option<String>,
    tags: Option<String>,
    billable: Option<bool>,
    skip_weekends: Option<bool>,
    user_id: Option<i64>,
}

fn parse_hhmm(raw: &str) -> Option<NaiveTime> {
    let mut parts = raw.trim().split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    NaiveTime::from_hms_opt(h, m, 0)
}

pub async fn entry_bulk_create(
    c: Ctx,
    Json(input): Json<BulkCreateInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let entries = c
        .write(move |tx| {
            let project_id = input
                .project_id
                .ok_or_else(|| Error::field("project_id", "All fields are required"))?;
            let start_date_raw = input
                .start_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error::field("start_date", "All fields are required"))?;
            let end_date_raw = input
                .end_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error::field("end_date", "All fields are required"))?;
            let start_time_raw = input
                .start_time
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error::field("start_time", "All fields are required"))?;
            let end_time_raw = input
                .end_time
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Error::field("end_time", "All fields are required"))?;
            let start_date = Date::parse(start_date_raw)
                .map_err(|_| Error::field("start_date", "Invalid date format"))?;
            let end_date = Date::parse(end_date_raw)
                .map_err(|_| Error::field("end_date", "Invalid date format"))?;
            if end_date < start_date {
                return Err(Error::field(
                    "end_date",
                    "End date must be after or equal to start date",
                ));
            }
            if end_date.days_since(start_date) > 31 {
                return Err(Error::field("end_date", "Date range cannot exceed 31 days"));
            }
            let start_time = parse_hhmm(start_time_raw)
                .ok_or_else(|| Error::field("start_time", "Invalid time format"))?;
            let end_time = parse_hhmm(end_time_raw)
                .ok_or_else(|| Error::field("end_time", "Invalid time format"))?;
            if end_time <= start_time {
                return Err(Error::field(
                    "end_time",
                    "End time must be after start time",
                ));
            }
            let owner_id = input.user_id.unwrap_or(user.id);
            if owner_id != user.id && !user.is_admin {
                return Err(store::forbidden(
                    "Only admins can create time entries for other users",
                ));
            }
            let tz = owner_tz(tx, owner_id)?;
            let skip_weekends = input.skip_weekends.unwrap_or(false);
            let mut days = Vec::new();
            let mut d = start_date;
            while d <= end_date {
                if !(skip_weekends && d.is_weekend()) {
                    days.push(d);
                }
                d = d.add_days(1);
            }
            if days.is_empty() {
                return Err(store::bad(
                    "invalid_dates",
                    "No valid dates found in the selected range",
                ));
            }
            let mut spans = Vec::new();
            for day in &days {
                let s = Instant::from_local(*day, start_time, tz)?;
                let e = Instant::from_local(*day, end_time, tz)?;
                if e <= s {
                    return Err(Error::field(
                        "end_time",
                        "End time must be after start time",
                    ));
                }
                if timesheet::clashes(tx, owner_id, s, e, None)? {
                    spans.push(day.to_string());
                }
            }
            if !spans.is_empty() {
                let shown: Vec<String> = spans.iter().take(5).cloned().collect();
                let more = if spans.len() > 5 { "..." } else { "" };
                return Err(store::bad(
                    "overlapping_entry",
                    format!(
                        "Time entries already exist for these dates: {}{more}",
                        shown.join(", ")
                    ),
                ));
            }
            let mut created = Vec::new();
            for day in &days {
                let s = Instant::from_local(*day, start_time, tz)?;
                let e = Instant::from_local(*day, end_time, tz)?;
                let mut new = NewEntry::new(s);
                new.user_id = if owner_id == user.id {
                    None
                } else {
                    Some(owner_id)
                };
                new.project_id = Some(project_id);
                new.task_id = input.task_id.filter(|id| *id != 0);
                new.end_time = Some(e);
                new.notes = input.notes.clone();
                new.tags = input.tags.clone();
                new.source = "bulk".to_owned();
                new.billable = input.billable;
                created.push(store::save_entry(tx, &user, new)?);
            }
            Ok(created)
        })
        .await?;
    let count = entries.len();
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "created": count, "entries": entries})),
    ))
}

/// The office break rule for the "Suggest" button of the manual hours screen
/// (`break_after_hours_1/2`, `break_minutes_1/2` from the workday settings).
#[derive(Debug, Clone, Serialize, TS)]
pub struct BreakRule {
    pub after_hours_1: Dec4,
    pub minutes_1: i64,
    pub after_hours_2: Dec4,
    pub minutes_2: i64,
}

fn declared_setting<T: twb_core::settings::FromSetting>(
    r: &twb_core::Reader,
    key: &str,
    default: T,
) -> T {
    if r.registry().settings.contains_key(key) {
        r.setting::<T>(key).unwrap_or(default)
    } else {
        default
    }
}

fn break_rule(r: &twb_core::Reader) -> BreakRule {
    BreakRule {
        after_hours_1: declared_setting(r, "break_after_hours_1", Dec4::from_raw(60_000)),
        minutes_1: declared_setting(r, "break_minutes_1", 30),
        after_hours_2: declared_setting(r, "break_after_hours_2", Dec4::from_raw(90_000)),
        minutes_2: declared_setting(r, "break_minutes_2", 45),
    }
}

#[derive(Debug, Serialize, TS)]
pub struct FormOptions {
    pub projects: Vec<extras::ProjectChoice>,
    pub clients: Vec<extras::ClientChoice>,
    pub users: Vec<extras::UserChoice>,
    pub templates: Vec<extras::TemplateChoice>,
    pub can_book_others: bool,
    pub rule: timesheet::DescriptionRule,
    pub break_rule: BreakRule,
    pub client_custom_fields: Vec<CustomFieldChoice>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CustomFieldChoice {
    pub field_key: String,
    pub label: String,
    pub description: Option<String>,
}

pub async fn entry_form_options(c: Ctx) -> Result<Json<FormOptions>> {
    let user = c.user()?;
    let options = c
        .read(move |r| {
            Ok(FormOptions {
                projects: extras::active_projects(r, &user)?,
                clients: extras::active_clients(r, &user)?,
                users: if user.is_admin {
                    extras::active_users(r)?
                } else {
                    Vec::new()
                },
                templates: extras::templates_for_user(r, user.id, 50)?,
                can_book_others: user.is_admin,
                rule: timesheet::description_rule(r)?,
                break_rule: break_rule(r),
                client_custom_fields: twb_notes::custom_fields::active(r, Some("client"))?
                    .into_iter()
                    .map(|d| CustomFieldChoice {
                        field_key: d.field_key,
                        label: d.label,
                        description: d.description,
                    })
                    .collect(),
            })
        })
        .await?;
    Ok(Json(options))
}

// ---------------------------------------------------------------- timesheet

#[derive(Debug, Deserialize)]
pub struct DateQuery {
    date: Option<String>,
}

pub async fn timesheet_day(
    c: Ctx,
    Query(q): Query<DateQuery>,
) -> Result<Json<timesheet::TimesheetDay>> {
    let user = c.user()?;
    let view = c
        .read(move |r| {
            let today = r.today_for(&user)?;
            let day = q
                .date
                .as_deref()
                .map(|d| parse_date(d, today))
                .unwrap_or(today);
            timesheet::day_view(r, &user, day)
        })
        .await?;
    Ok(Json(view))
}

pub async fn timesheet_week(
    c: Ctx,
    Query(q): Query<DateQuery>,
) -> Result<Json<timesheet::TimesheetWeek>> {
    let user = c.user()?;
    let view = c
        .read(move |r| {
            let today = r.today_for(&user)?;
            let day = q
                .date
                .as_deref()
                .map(|d| parse_date(d, today))
                .unwrap_or(today);
            timesheet::week_view(r, &user, day)
        })
        .await?;
    Ok(Json(view))
}

pub async fn timesheet_tasks(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let tasks = c
        .read(move |r| extras::project_tasks(r, &user, project_id))
        .await?;
    Ok(Json(json!({"tasks": tasks})))
}

#[derive(Debug, Default, Deserialize)]
pub struct TimesheetEntryInput {
    #[serde(default)]
    project_id: Option<i64>,
    #[serde(default)]
    task_id: Option<i64>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    hours: Option<String>,
    #[serde(default)]
    duration_seconds: Option<i64>,
}

fn check_task_belongs(r: &Reader, project_id: i64, task_id: Option<i64>) -> Result<Option<i64>> {
    let Some(tid) = task_id.filter(|id| *id != 0) else {
        return Ok(None);
    };
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM tasks WHERE id = ?1 AND project_id = ?2",
            params![tid, project_id],
            |x| x.get(0),
        )
        .optional()?;
    match found {
        Some(id) => Ok(Some(id)),
        None => Err(store::bad(
            "invalid_task",
            "This task is not in the chosen project",
        )),
    }
}

pub async fn timesheet_create_entry(
    c: Ctx,
    Json(input): Json<TimesheetEntryInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            let project_id = input
                .project_id
                .ok_or_else(|| Error::field("project_id", "Choose a project"))?;
            let owner = User::load(tx, user.id)?.unwrap_or_else(|| (*user).clone());
            if !store::may_track(tx, &owner, project_id)? {
                return Err(store::forbidden("You do not have access to this project"));
            }
            let task_id = check_task_belongs(tx, project_id, input.task_id)?;
            let notes = input
                .notes
                .clone()
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty());
            let today = tx.today_for(&user)?;
            let day = input
                .date
                .as_deref()
                .map(|d| parse_date(d, today))
                .unwrap_or(today);
            let hours_raw = input.hours.clone().unwrap_or_default().trim().to_owned();
            if hours_raw.is_empty() && input.duration_seconds.is_none() {
                if day != today {
                    return Err(store::bad(
                        "invalid_date",
                        "Enter hours for this day. A timer can only run today.",
                    ));
                }
                if let Some(active) = store::active_timer(tx, user.id)? {
                    store::stop_timer(tx, &user, Some(active.id), None)?;
                }
                let timer = store::start_timer(
                    tx,
                    &user,
                    Some(project_id),
                    None,
                    task_id,
                    notes,
                    None,
                    None,
                )?;
                return Ok(json!({
                    "success": true,
                    "entry_id": timer.id,
                    "running": true,
                    "entry": timer,
                }));
            }
            let seconds = match input.duration_seconds {
                Some(s) if hours_raw.is_empty() => s,
                _ => rules::parse_hours(&hours_raw).ok_or_else(|| {
                    store::bad("invalid_hours", "Enter hours as 1:30, 1.5 or 90m")
                })?,
            };
            let (start, end) = timesheet::place_duration_entry(tx, user.id, day, seconds, None)?;
            let warnings = budget_warnings(tx, &user, Some(project_id), task_id, day, seconds)?;
            let mut new = NewEntry::new(start);
            new.project_id = Some(project_id);
            new.task_id = task_id;
            new.end_time = Some(end);
            new.duration_seconds = Some(seconds);
            new.notes = notes;
            new.source = "manual".to_owned();
            let entry = store::save_entry(tx, &user, new)?;
            let notice = overwork_notice(tx, user.id, entry.work_date)?;
            let view = timesheet::day_view(tx, &user, day)?;
            Ok(with_notice(
                json!({
                    "success": true,
                    "entry_id": entry.id,
                    "running": false,
                    "entry": entry,
                    "overwork_level": view.overwork_level,
                    "day_seconds": view.day_seconds,
                    "day_total": view.day_total,
                    "week_seconds": view.week_seconds,
                    "week_total": view.week_total,
                    "warnings": warnings,
                }),
                notice,
            ))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

#[derive(Debug, Default, Deserialize)]
pub struct TimesheetPatchInput {
    #[serde(default)]
    project_id: Option<i64>,
    /// Present = set (0 clears).
    #[serde(default, deserialize_with = "sent")]
    task_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "sent")]
    notes: Option<Option<String>>,
    #[serde(default)]
    hours: Option<String>,
}

pub async fn timesheet_update_entry(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<TimesheetPatchInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            let entry = store::get(tx, id)?;
            if entry.user_id != user.id {
                return Err(Error::not_found("Time entry not found"));
            }
            let can_schedule = rules::may_edit_schedule(&user, entry.user_id);
            let mut patch = EntryPatch::default();
            let mut changed = false;
            let project_id = input.project_id.unwrap_or(entry.project_id.unwrap_or(0));
            if project_id == 0 {
                return Err(Error::field("project_id", "Choose a project"));
            }
            if can_schedule && input.project_id.is_some() && entry.project_id != Some(project_id) {
                let owner = User::load(tx, user.id)?.unwrap_or_else(|| (*user).clone());
                if !store::may_track(tx, &owner, project_id)? {
                    return Err(store::forbidden("You do not have access to this project"));
                }
                patch.project_id = Some(project_id);
                changed = true;
            }
            if can_schedule && let Some(task) = input.task_id {
                let task_id = match task {
                    Some(0) | None => None,
                    Some(other) => check_task_belongs(tx, project_id, Some(other))?,
                };
                patch.task_id = Some(task_id.unwrap_or(0));
                changed = true;
            }
            if let Some(notes) = &input.notes {
                patch.notes = Some(notes.clone().unwrap_or_default());
                changed = true;
            }
            let hours_raw = input.hours.clone().unwrap_or_default().trim().to_owned();
            if can_schedule && !hours_raw.is_empty() && !entry.is_active {
                let seconds = rules::parse_hours(&hours_raw).ok_or_else(|| {
                    store::bad("invalid_hours", "Enter hours as 1:30, 1.5 or 90m")
                })?;
                if Some(seconds) != entry.duration_seconds {
                    let start = entry.start_time;
                    let end = start.add_seconds(seconds);
                    let tz = owner_tz(tx, user.id)?;
                    let local_date = entry.start_time.date_in(tz);
                    let next_day = Instant::from_local(
                        local_date.add_days(1),
                        NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default(),
                        tz,
                    )?;
                    if end > next_day
                        || timesheet::clashes(tx, user.id, start, end, Some(entry.id))?
                    {
                        let (s, e) = timesheet::place_duration_entry(
                            tx,
                            user.id,
                            local_date,
                            seconds,
                            Some(entry.id),
                        )?;
                        patch.start_time = Some(s);
                        patch.end_time = Some(e);
                    } else {
                        patch.start_time = Some(start);
                        patch.end_time = Some(end);
                    }
                    changed = true;
                }
            }
            if !changed {
                let view = timesheet::day_view(tx, &user, entry.work_date)?;
                return Ok(json!({
                    "success": true,
                    "entry_id": entry.id,
                    "entry": entry,
                    "overwork_level": view.overwork_level,
                    "day_seconds": view.day_seconds,
                    "day_total": view.day_total,
                    "week_seconds": view.week_seconds,
                    "week_total": view.week_total,
                }));
            }
            let saved = store::change_entry(tx, &user, id, patch)?;
            let notice = overwork_notice(tx, user.id, saved.work_date)?;
            let view = timesheet::day_view(tx, &user, saved.work_date)?;
            Ok(with_notice(
                json!({
                    "success": true,
                    "entry_id": saved.id,
                    "entry": saved,
                    "overwork_level": view.overwork_level,
                    "day_seconds": view.day_seconds,
                    "day_total": view.day_total,
                    "week_seconds": view.week_seconds,
                    "week_total": view.week_total,
                }),
                notice,
            ))
        })
        .await?;
    Ok(Json(reply))
}

pub async fn timesheet_delete_entry(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let deleted = c
        .write(move |tx| {
            let entry = store::get(tx, id)?;
            if entry.user_id != user.id {
                return Err(Error::not_found("Time entry not found"));
            }
            if entry.is_active {
                return Err(store::bad(
                    "timer_active",
                    "Stop the timer before deleting this entry",
                ));
            }
            store::delete_entry(tx, &user, id, None)
        })
        .await?;
    Ok(Json(json!({"success": true, "deleted": deleted})))
}

pub async fn timesheet_start_from_entry(
    c: Ctx,
    Path(id): Path<i64>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let timer = c
        .write(move |tx| {
            let entry = store::get(tx, id)?;
            if entry.user_id != user.id {
                return Err(Error::not_found("Time entry not found"));
            }
            let project_id = entry
                .project_id
                .ok_or_else(|| store::bad("no_project", "This entry has no project"))?;
            if let Some(active) = store::active_timer(tx, user.id)? {
                store::stop_timer(tx, &user, Some(active.id), None)?;
            }
            store::start_timer(
                tx,
                &user,
                Some(project_id),
                None,
                entry.task_id,
                entry.notes.clone(),
                None,
                None,
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "entry_id": timer.id, "timer": timer})),
    ))
}

pub async fn timesheet_stop(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let active = store::active_timer(tx, user.id)?
            .ok_or_else(|| store::bad("no_active_timer", "No timer is running"))?;
        store::stop_timer(tx, &user, Some(active.id), None)?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({"success": true})))
}

#[derive(Debug, Default, Deserialize)]
pub struct RemoveRowInput {
    #[serde(default)]
    project_id: Option<i64>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    task_id: Option<i64>,
}

pub async fn timesheet_remove_row(
    c: Ctx,
    Json(input): Json<RemoveRowInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let deleted = c
        .write(move |tx| {
            let project_id = input
                .project_id
                .ok_or_else(|| Error::field("project_id", "Choose a project"))?;
            let today = tx.today_for(&user)?;
            let day = input
                .date
                .as_deref()
                .map(|d| parse_date(d, today))
                .unwrap_or(today);
            timesheet::delete_week_row(
                tx,
                &user,
                day,
                project_id,
                input.task_id.filter(|t| *t != 0),
            )
        })
        .await?;
    Ok(Json(json!({"success": true, "deleted": deleted})))
}

#[derive(Debug, Default, Deserialize)]
pub struct CopyInput {
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    week: Option<bool>,
    #[serde(default)]
    source: Option<String>,
}

pub async fn timesheet_copy(
    c: Ctx,
    Json(input): Json<CopyInput>,
) -> Result<Json<timesheet::Copied>> {
    let user = c.user()?;
    let copied = c
        .write(move |tx| {
            let today = tx.today_for(&user)?;
            let day = input
                .date
                .as_deref()
                .map(|d| parse_date(d, today))
                .unwrap_or(today);
            timesheet::copy_entries_to(
                tx,
                &user,
                day,
                input.week.unwrap_or(false),
                input.source.as_deref().unwrap_or("yesterday"),
            )
        })
        .await?;
    Ok(Json(copied))
}

// ---------------------------------------------------------------- favourites

pub async fn favorites_list(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c.read(move |r| extras::list_favorites(r, user.id)).await?;
    Ok(Json(json!({"favorites": list})))
}

#[derive(Debug, Deserialize)]
pub struct FavoriteInput {
    project_id: Option<i64>,
}

pub async fn favorites_add(
    c: Ctx,
    Json(input): Json<FavoriteInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let project_id = input
        .project_id
        .ok_or_else(|| Error::field("project_id", "project_id is required"))?;
    let (fav, created) = c
        .write(move |tx| extras::add_favorite(tx, user.id, project_id))
        .await?;
    if created {
        Ok((
            StatusCode::CREATED,
            Json(json!({"message": "Project favorited successfully", "favorite": fav})),
        ))
    } else {
        Ok((
            StatusCode::OK,
            Json(json!({"message": "Already favorited", "favorite": fav})),
        ))
    }
}

pub async fn favorites_remove(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| extras::remove_favorite(tx, user.id, project_id))
        .await?;
    Ok(Json(json!({"message": "Favorite removed successfully"})))
}

// ---------------------------------------------------------------- approvals
// The approval rules live in `twb_approvals`; these are the old doors of the time area.

pub async fn approvals_list(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| twb_approvals::store::pending_for_approver(r, &user))
        .await?;
    Ok(Json(json!({"approvals": list})))
}

pub async fn approvals_mine(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let list = c
        .read(move |r| twb_approvals::store::pending_mine(r, &user))
        .await?;
    Ok(Json(json!({"approvals": list})))
}

#[derive(Debug, Deserialize)]
pub struct RequestApprovalInput {
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    approver_ids: Option<Vec<i64>>,
}

pub async fn entry_request_approval(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RequestApprovalInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let approval = c
        .write(move |tx| {
            twb_approvals::store::request_approval(tx, &user, id, input.comment, input.approver_ids)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Approval requested",
        "approval": approval,
    })))
}

// ---------------------------------------------------------------- focus sessions

pub async fn focus_active(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let session = c
        .read(move |r| extras::active_focus_session(r, user.id))
        .await?;
    Ok(Json(json!({"session": session})))
}

#[derive(Debug, Default, Deserialize)]
pub struct FocusStartInput {
    #[serde(default)]
    project_id: Option<i64>,
    #[serde(default)]
    task_id: Option<i64>,
    #[serde(default)]
    pomodoro_length: Option<i64>,
    #[serde(default)]
    short_break_length: Option<i64>,
    #[serde(default)]
    long_break_length: Option<i64>,
    #[serde(default)]
    long_break_interval: Option<i64>,
}

pub async fn focus_start(c: Ctx, bytes: Bytes) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let input: FocusStartInput = body_or_default(&bytes)?;
    let (session, entry) = c
        .write(move |tx| {
            extras::start_focus(
                tx,
                &user,
                extras::FocusStart {
                    project_id: input.project_id,
                    task_id: input.task_id,
                    pomodoro_length: input.pomodoro_length,
                    short_break_length: input.short_break_length,
                    long_break_length: input.long_break_length,
                    long_break_interval: input.long_break_interval,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "session": session, "time_entry": entry})),
    ))
}

pub async fn focus_cycle(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| extras::focus_cycle(tx, &user, id))
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Default, Deserialize)]
pub struct FocusInterruptInput {
    #[serde(default)]
    reason: Option<String>,
}

pub async fn focus_interrupt(c: Ctx, Path(id): Path<i64>, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: FocusInterruptInput = body_or_default(&bytes)?;
    let reply = c
        .write(move |tx| extras::focus_interrupt(tx, &user, id, input.reason))
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Default, Deserialize)]
pub struct FocusFinishInput {
    #[serde(default)]
    session_id: Option<i64>,
    #[serde(default)]
    notes: Option<String>,
}

pub async fn focus_finish(c: Ctx, bytes: Bytes) -> Result<Json<Value>> {
    let user = c.user()?;
    let input: FocusFinishInput = body_or_default(&bytes)?;
    let session_id = input
        .session_id
        .ok_or_else(|| Error::field("session_id", "session_id is required"))?;
    let reply = c
        .write(move |tx| extras::focus_finish(tx, &user, session_id, input.notes))
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Deserialize)]
pub struct DaysQuery {
    days: Option<i64>,
}

pub async fn focus_summary(
    c: Ctx,
    Query(q): Query<DaysQuery>,
) -> Result<Json<extras::FocusSummary>> {
    let user = c.user()?;
    let days = q.days.unwrap_or(7);
    let summary = c
        .read(move |r| extras::focus_summary(r, user.id, days))
        .await?;
    Ok(Json(summary))
}
