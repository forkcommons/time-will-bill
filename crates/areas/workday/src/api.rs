//! The doors of the workday area. Old doors: `/api/v1/workday/...` (API keys) and the JSON and form
//! doors of `app/routes/workday.py` (now under `/api/v1/workday/...`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Date, Dec4, Error, Json, Path, Query, Result};

use crate::geofence;
use crate::limits;
use crate::model::{
    AttendanceBreak, ComplianceSettings, Correction, CorrectionView, Day, Session, Violation,
    Warning, WorkPeriod,
};
use crate::store;

// ---------------------------------------------------------------------------
// Reading the body
// ---------------------------------------------------------------------------

fn object(body: &Value) -> Option<&Map<String, Value>> {
    body.as_object()
}

fn text_field(body: &Value, key: &str) -> Option<String> {
    object(body).and_then(|m| m.get(key)).and_then(|v| match v {
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn float_field(body: &Value, key: &str) -> Option<f64> {
    object(body).and_then(|m| m.get(key)).and_then(|v| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    })
}

fn int_field(body: &Value, key: &str) -> Option<i64> {
    object(body).and_then(|m| m.get(key)).and_then(|v| match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    })
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        _ => false,
    }
}

fn end_raw(body: &Value) -> Option<String> {
    for key in ["end_time", "at_time"] {
        if let Some(text) = text_field(body, key) {
            return Some(text);
        }
    }
    None
}

fn keep_flag(body: &Value) -> bool {
    match object(body).and_then(|m| m.get("keep")) {
        Some(Value::Bool(true)) => true,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f == 1.0),
        Some(Value::String(s)) => s.trim() == "1",
        _ => false,
    }
}

fn invalid_leave_time() -> Error {
    Error::new(
        StatusCode::BAD_REQUEST,
        "invalid_end_time",
        "Invalid leave time",
    )
}

// ---------------------------------------------------------------------------
// Workday session doors (old app/routes/api_v1_workday.py)
// ---------------------------------------------------------------------------

pub async fn status(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let session = c.read(move |r| store::active_session(r, id)).await?;
    let active = session.is_some();
    Ok(Json(json!({
        "success": true,
        "data": {"active": active, "session": session},
    })))
}

pub async fn start(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let notes = text_field(&body, "notes");
    let source = text_field(&body, "source").unwrap_or_else(|| "mobile".to_owned());
    let latitude = float_field(&body, "latitude");
    let longitude = float_field(&body, "longitude");
    let accuracy_m = float_field(&body, "accuracy_m");
    let id = user.id;
    let (session, enforcement) = c
        .write(move |tx| {
            let enforcement = geofence::enforce_policy(tx, latitude, longitude)?;
            if enforcement.blocked() {
                let message = enforcement
                    .message
                    .clone()
                    .unwrap_or_else(|| "Clock-in blocked by geofence policy".to_owned());
                return Err(
                    Error::new(StatusCode::FORBIDDEN, "geofence_blocked", message)
                        .with("details", enforcement.payload()),
                );
            }
            let (session, period) = store::start_workday(tx, id, notes, &source, None)?;
            geofence::apply_to_session(
                tx,
                session.id,
                latitude,
                longitude,
                accuracy_m,
                &enforcement,
                Some(period.id),
            )?;
            let saved = store::session_by_id(tx, session.id)?
                .ok_or_else(|| Error::internal("workday session disappeared"))?;
            Ok((saved, enforcement))
        })
        .await?;
    let mut data = json!({"session": session});
    if enforcement.warned() {
        data["geofence"] = enforcement.payload();
    }
    Ok(Json(json!({
        "success": true,
        "message": "Workday started",
        "data": data,
    })))
}

pub async fn end(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let zone = c.read(move |r| store::user_zone(r, id)).await?;
    let at_time = match end_raw(&body) {
        Some(raw) => match store::parse_end_time(&raw, zone) {
            Some(time) => Some(time),
            None => return Err(invalid_leave_time()),
        },
        None => None,
    };
    let notes = text_field(&body, "notes");
    let latitude = float_field(&body, "latitude");
    let longitude = float_field(&body, "longitude");
    let accuracy_m = float_field(&body, "accuracy_m");
    let (session, enforcement) = c
        .write(move |tx| {
            let enforcement = geofence::enforce_policy(tx, latitude, longitude)?;
            if enforcement.blocked() {
                let message = enforcement
                    .message
                    .clone()
                    .unwrap_or_else(|| "Clock-out blocked by geofence policy".to_owned());
                return Err(
                    Error::new(StatusCode::FORBIDDEN, "geofence_blocked", message)
                        .with("details", enforcement.payload()),
                );
            }
            let session = store::end_workday(tx, id, notes, at_time)?;
            geofence::apply_to_session(
                tx,
                session.id,
                latitude,
                longitude,
                accuracy_m,
                &enforcement,
                None,
            )?;
            let saved = store::session_by_id(tx, session.id)?
                .ok_or_else(|| Error::internal("workday session disappeared"))?;
            Ok((saved, enforcement))
        })
        .await?;
    let mut data = json!({"session": session});
    if enforcement.warned() {
        data["geofence"] = enforcement.payload();
    }
    Ok(Json(json!({
        "success": true,
        "message": "Workday ended",
        "data": data,
    })))
}

pub async fn resolve_auto_closed(
    c: Ctx,
    Path(session_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let keep = keep_flag(&body);
    let reason = text_field(&body, "reason");
    let zone = c.read(move |r| store::user_zone(r, id)).await?;
    let at_time = if keep {
        None
    } else {
        match end_raw(&body) {
            Some(raw) => match store::parse_end_time(&raw, zone) {
                Some(time) => Some(time),
                None => return Err(invalid_leave_time()),
            },
            None => None,
        }
    };
    let outcome = c
        .write(move |tx| {
            store::resolve_auto_closed_session(tx, id, session_id, at_time, keep, reason)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": outcome.message,
        "data": {
            "session": outcome.session,
            "applied": outcome.applied,
            "pending_review": outcome.pending_review,
            "already_resolved": outcome.already_resolved,
        },
    })))
}

// ---------------------------------------------------------------------------
// Breaks and the status of the day (old app/routes/workday.py)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, TS)]
pub struct BreakReply {
    pub success: bool,
    pub message: String,
    #[serde(rename = "break")]
    #[ts(rename = "break")]
    pub active_break: AttendanceBreak,
}

pub async fn break_start(c: Ctx, Json(body): Json<Value>) -> Result<Json<BreakReply>> {
    let user = c.user()?;
    let break_type = text_field(&body, "break_type").unwrap_or_else(|| "rest".to_owned());
    let id = user.id;
    let active_break = c
        .write(move |tx| store::start_break(tx, id, &break_type, None))
        .await?;
    Ok(Json(BreakReply {
        success: true,
        message: "Break started".to_owned(),
        active_break,
    }))
}

pub async fn break_end(c: Ctx) -> Result<Json<BreakReply>> {
    let user = c.user()?;
    let id = user.id;
    let active_break = c.write(move |tx| store::end_break(tx, id, None)).await?;
    Ok(Json(BreakReply {
        success: true,
        message: "Break ended".to_owned(),
        active_break,
    }))
}

/// The old JSON of `GET /workday/status`.
#[derive(Debug, Serialize, TS)]
pub struct ComplianceStatus {
    pub work_active: bool,
    pub break_active: bool,
    pub work_period: Option<WorkPeriod>,
    #[serde(rename = "break")]
    #[ts(rename = "break")]
    pub active_break: Option<AttendanceBreak>,
    pub today: Option<Day>,
    pub legacy_session: Option<Session>,
    pub active: bool,
    pub session: Option<WorkPeriod>,
}

pub async fn compliance_status(c: Ctx) -> Result<Json<ComplianceStatus>> {
    let user = c.user()?;
    let id = user.id;
    let (status, session) = c
        .read(move |r| Ok((store::work_status(r, id)?, store::active_session(r, id)?)))
        .await?;
    Ok(Json(ComplianceStatus {
        work_active: status.work_active,
        break_active: status.break_active,
        work_period: status.work_period.clone(),
        active_break: status.active_break,
        today: status.today,
        legacy_session: session,
        active: status.work_active,
        session: status.work_period,
    }))
}

/// The data of the dashboard widget.
#[derive(Debug, Serialize, TS)]
pub struct Widget {
    pub work_active: bool,
    pub break_active: bool,
    pub active_session: Option<Session>,
    pub work_period: Option<WorkPeriod>,
    pub workday_today_hours: Dec4,
    pub today_hours: Dec4,
    pub overnight_open_workday: bool,
    pub suggested_leave_time: Option<String>,
    pub auto_closed_session: Option<Session>,
    pub auto_closed_suggested_leave_time: Option<String>,
    pub auto_closed_max_leave_time: Option<String>,
}

fn project_hours_today(r: &twb_core::Reader, user_id: i64) -> Result<Dec4> {
    let today = store::now_day(r, user_id)?;
    let now = r.now();
    let ended: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date = ?2",
        twb_core::rusqlite::params![user_id, today],
        |x| x.get(0),
    )?;
    let active: Option<twb_core::Instant> = r
        .query_row(
            "SELECT start_time FROM time_entries WHERE user_id = ?1 AND end_time IS NULL ORDER BY id LIMIT 1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?;
    let mut total = ended;
    if let Some(start) = active
        && store::day_of(r, user_id, start)? == today
    {
        total += now.seconds_since(start).max(0);
    }
    Dec4::hours_from_seconds(total)?.round_to(2)
}

use twb_core::rusqlite::OptionalExtension;

pub async fn widget(c: Ctx) -> Result<Json<Widget>> {
    let user = c.user()?;
    let id = user.id;
    let widget = c
        .read(move |r| {
            let status = store::work_status(r, id)?;
            let active = store::active_session(r, id)?;
            let today = store::now_day(r, id)?;
            let workday_today_hours = store::session_hours_for_period(r, id, today, today)?;
            let today_hours = project_hours_today(r, id)?;
            let overnight = match &active {
                Some(session) => store::is_overnight_open_session(r, id, session)?,
                None => false,
            };
            let suggested_leave_time = match (&active, overnight) {
                (Some(session), true) => {
                    Some(store::suggested_leave_datetime_local(r, id, session)?)
                }
                _ => None,
            };
            let auto_closed = if overnight {
                None
            } else {
                store::unconfirmed_auto_closed_session(r, id, 7)?
            };
            let auto_closed_suggested_leave_time = match &auto_closed {
                Some(session) => Some(store::suggested_leave_datetime_local(r, id, session)?),
                None => None,
            };
            let tz = store::user_zone(r, id)?;
            let auto_closed_max_leave_time = auto_closed
                .as_ref()
                .and_then(|s| s.end_time)
                .map(|end| end.local(tz).format("%Y-%m-%dT%H:%M").to_string());
            Ok(Widget {
                work_active: status.work_active,
                break_active: status.break_active,
                active_session: active,
                work_period: status.work_period,
                workday_today_hours,
                today_hours,
                overnight_open_workday: overnight,
                suggested_leave_time,
                auto_closed_session: auto_closed,
                auto_closed_suggested_leave_time,
                auto_closed_max_leave_time,
            })
        })
        .await?;
    Ok(Json(widget))
}

// ---------------------------------------------------------------------------
// History and corrections
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, TS)]
pub struct HistoryDay {
    pub id: i64,
    pub work_date: Date,
    pub status: String,
    pub leave_type_name: Option<String>,
    pub is_locked: bool,
    pub locked_at: Option<twb_core::Instant>,
    pub total_work_seconds: i64,
    pub total_work_hours: Dec4,
    pub total_break_seconds: i64,
    pub total_break_hours: Dec4,
    pub compliance_notes: Option<String>,
    pub work_periods: Vec<WorkPeriod>,
    pub breaks: Vec<AttendanceBreak>,
    pub warnings: Vec<Warning>,
}

impl HistoryDay {
    fn new(day: Day, warnings: Vec<Warning>) -> HistoryDay {
        HistoryDay {
            id: day.id,
            work_date: day.work_date,
            status: day.status,
            leave_type_name: day.leave_type_name,
            is_locked: day.is_locked,
            locked_at: day.locked_at,
            total_work_seconds: day.total_work_seconds,
            total_work_hours: day.total_work_hours,
            total_break_seconds: day.total_break_seconds,
            total_break_hours: day.total_break_hours,
            compliance_notes: day.compliance_notes,
            work_periods: day.work_periods,
            breaks: day.breaks,
            warnings,
        }
    }
}

#[derive(Debug, Serialize, TS)]
pub struct HistoryPage {
    pub records: Vec<HistoryDay>,
    #[ts(type = "number")]
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub pages: i64,
    pub has_prev: bool,
    pub has_next: bool,
    pub prev_num: Option<u32>,
    pub next_num: Option<u32>,
    pub days: i64,
    pub my_corrections: Vec<CorrectionView>,
    pub compliance: ComplianceSettings,
}

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    page: Option<u32>,
    per_page: Option<u32>,
    days: Option<i64>,
}

pub async fn history(c: Ctx, Query(q): Query<HistoryQuery>) -> Result<Json<HistoryPage>> {
    let user = c.user()?;
    let id = user.id;
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q.per_page.unwrap_or(20).clamp(1, 100);
    let days = q.days.unwrap_or(30).clamp(0, 3650);
    let page_data = c
        .read(move |r| {
            let today = store::now_day(r, id)?;
            let start_date = today.add_days(-days);
            let records = store::list_days(r, id, start_date, today)?;
            let total = records.len() as i64;
            let pages = ((total as f64) / (per_page as f64)).ceil() as i64;
            let pages = pages.max(1);
            let offset = (page as i64 - 1) * per_page as i64;
            let mut shown = Vec::new();
            for day in records
                .into_iter()
                .skip(offset.max(0) as usize)
                .take(per_page as usize)
            {
                let warnings = store::compliance_warnings(r, id, day.work_date)?;
                shown.push(HistoryDay::new(day, warnings));
            }
            let my_corrections = store::list_user_corrections(r, id, 50)?;
            let compliance = store::compliance_settings(r, Some(id))?;
            let has_prev = page > 1;
            let has_next = (page as i64) < pages;
            Ok(HistoryPage {
                records: shown,
                total,
                page,
                per_page,
                pages,
                has_prev,
                has_next,
                prev_num: has_prev.then_some(page - 1),
                next_num: has_next.then_some(page + 1),
                days,
                my_corrections,
                compliance,
            })
        })
        .await?;
    Ok(Json(page_data))
}

#[derive(Debug, Serialize, TS)]
pub struct CorrectionReply {
    pub success: bool,
    pub message: String,
    pub correction: Correction,
}

pub async fn request_correction(c: Ctx, Json(body): Json<Value>) -> Result<Json<CorrectionReply>> {
    let user = c.user()?;
    let id = user.id;
    let zone = c.read(move |r| store::user_zone(r, id)).await?;
    let entity_type = text_field(&body, "entity_type").unwrap_or_default();
    let reason = text_field(&body, "reason").unwrap_or_default();
    let correction = c
        .write(move |tx| {
            if entity_type == "AddWorkPeriod" {
                let work_date = text_field(&body, "work_date")
                    .and_then(|s| Date::parse(&s).ok())
                    .ok_or_else(|| Error::field("work_date", "Invalid date or time"))?;
                let start_raw = text_field(&body, "start_time")
                    .ok_or_else(|| Error::field("start_time", "Start time is required"))?;
                let start = store::parse_local_or_instant(&start_raw, zone)
                    .ok_or_else(|| Error::field("start_time", "Invalid date or time"))?;
                let end = match text_field(&body, "end_time") {
                    Some(raw) => Some(
                        store::parse_local_or_instant(&raw, zone)
                            .ok_or_else(|| Error::field("end_time", "Invalid date or time"))?,
                    ),
                    None => None,
                };
                let notes = text_field(&body, "notes");
                store::request_missing_work_period(tx, id, work_date, start, end, &reason, notes)
            } else {
                let start = match text_field(&body, "start_time") {
                    Some(raw) => Some(
                        store::parse_local_or_instant(&raw, zone)
                            .ok_or_else(|| Error::field("start_time", "Invalid date or time"))?,
                    ),
                    None => None,
                };
                let end = match text_field(&body, "end_time") {
                    Some(raw) => Some(
                        store::parse_local_or_instant(&raw, zone)
                            .ok_or_else(|| Error::field("end_time", "Invalid date or time"))?,
                    ),
                    None => None,
                };
                let day_id = int_field(&body, "attendance_day_id")
                    .ok_or_else(|| Error::invalid("Attendance day not found"))?;
                let entity_id = int_field(&body, "entity_id").unwrap_or(0);
                let corrected = json!({
                    "start_time": start,
                    "end_time": end,
                    "status": text_field(&body, "status"),
                    "compliance_notes": text_field(&body, "compliance_notes"),
                });
                store::request_correction(
                    tx,
                    day_id,
                    &entity_type,
                    entity_id,
                    corrected,
                    &reason,
                    id,
                    false,
                )
            }
        })
        .await?;
    Ok(Json(CorrectionReply {
        success: true,
        message: "Correction request submitted for review".to_owned(),
        correction,
    }))
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    limit: Option<i64>,
}

#[derive(Debug, Serialize, TS)]
pub struct CorrectionList {
    pub items: Vec<CorrectionView>,
    #[ts(type = "number")]
    pub total: i64,
}

pub async fn corrections_admin(
    c: Ctx,
    Query(q): Query<LimitQuery>,
) -> Result<Json<CorrectionList>> {
    let limit = q.limit.unwrap_or(200).clamp(1, 500);
    let items = c
        .read(move |r| store::list_pending_corrections(r, limit))
        .await?;
    Ok(Json(CorrectionList {
        total: items.len() as i64,
        items,
    }))
}

fn review_decision(body: &Value) -> Option<bool> {
    let map = object(body);
    let approve = truthy(map.and_then(|m| m.get("approve")));
    let reject = truthy(map.and_then(|m| m.get("reject")));
    if approve && !reject {
        return Some(true);
    }
    if reject && !approve {
        return Some(false);
    }
    let actions: Vec<String> = match map.and_then(|m| m.get("action")) {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) if !s.trim().is_empty() => {
            vec![s.trim().to_ascii_lowercase()]
        }
        _ => Vec::new(),
    };
    match actions.last().map(String::as_str) {
        Some("approve") => Some(true),
        Some("reject") => Some(false),
        _ => None,
    }
}

#[derive(Debug, Serialize, TS)]
pub struct ReviewReply {
    pub success: bool,
    pub message: String,
    pub applied: bool,
    pub correction: Correction,
}

pub async fn review_correction(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<ReviewReply>> {
    let user = c.user()?;
    let Some(approve) = review_decision(&body) else {
        return Err(Error::invalid("Please choose Approve or Reject"));
    };
    let comment = text_field(&body, "review_comment");
    let reviewer = user.id;
    let outcome = c
        .write(move |tx| store::review_correction(tx, id, reviewer, approve, comment))
        .await?;
    Ok(Json(ReviewReply {
        success: true,
        message: if approve {
            "Correction approved and applied".to_owned()
        } else {
            "Correction rejected".to_owned()
        },
        applied: outcome.applied,
        correction: outcome.correction,
    }))
}

// ---------------------------------------------------------------------------
// Working time violations
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, TS)]
pub struct ViolationList {
    pub items: Vec<Violation>,
    #[ts(type = "number")]
    pub total: i64,
}

pub async fn my_violations(c: Ctx) -> Result<Json<ViolationList>> {
    let user = c.user()?;
    let id = user.id;
    let items = c
        .read(move |r| limits::pending_violations_for_user(r, id))
        .await?;
    Ok(Json(ViolationList {
        total: items.len() as i64,
        items,
    }))
}

pub async fn my_violation(c: Ctx, Path(id): Path<i64>) -> Result<Json<Violation>> {
    let user = c.user()?;
    let uid = user.id;
    let violation = c
        .read(move |r| limits::violation_of_user(r, id, uid))
        .await?
        .ok_or_else(|| Error::not_found("Violation not found"))?;
    Ok(Json(violation))
}

#[derive(Debug, Serialize, TS)]
pub struct ViolationReply {
    pub success: bool,
    pub message: String,
    pub violation: Violation,
}

pub async fn justify_violation(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<ViolationReply>> {
    let user = c.user()?;
    let uid = user.id;
    let justification = text_field(&body, "justification").unwrap_or_default();
    let violation = c
        .write(move |tx| limits::submit_justification(tx, id, uid, &justification))
        .await?;
    Ok(Json(ViolationReply {
        success: true,
        message: "Justification submitted".to_owned(),
        violation,
    }))
}

#[derive(Debug, Deserialize)]
pub struct AdminViolationQuery {
    status: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize, TS)]
pub struct AdminViolationList {
    pub items: Vec<Violation>,
    #[ts(type = "number")]
    pub total: i64,
    pub status: String,
}

pub async fn admin_violations(
    c: Ctx,
    Query(q): Query<AdminViolationQuery>,
) -> Result<Json<AdminViolationList>> {
    let filter = q
        .status
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "submitted".to_owned());
    let limit = q.limit.unwrap_or(200).clamp(1, 500);
    let wanted = filter.clone();
    let items = c
        .read(move |r| limits::list_for_admin(r, Some(&wanted), limit))
        .await?;
    Ok(Json(AdminViolationList {
        total: items.len() as i64,
        items,
        status: filter,
    }))
}

pub async fn acknowledge_violation(c: Ctx, Path(id): Path<i64>) -> Result<Json<ViolationReply>> {
    let user = c.user()?;
    let admin = user.id;
    let violation = c
        .write(move |tx| limits::acknowledge_violation(tx, id, admin))
        .await?;
    Ok(Json(ViolationReply {
        success: true,
        message: "Violation acknowledged".to_owned(),
        violation,
    }))
}
