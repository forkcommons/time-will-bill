//! The attendance doors of the old `app/routes/api_v1_attendance.py`, the correction apply
//! helpers of `AttendanceComplianceService` and the full correction review (old `_snapshot_entity`,
//! `_apply_correction`, `review_correction`).
//!
//! The attendance clock, breaks, corrections and violations are implemented in `twb_workday`;
//! these doors and helpers call that crate and cover the choices the old service had.

use serde::Deserialize;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, Query, Result, Tx};

use twb_workday::model::Correction;
use twb_workday::store as workday;

// ---------------------------------------------------------------------------
// Old API v1 doors
// ---------------------------------------------------------------------------

pub async fn status(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let status = c.read(move |r| workday::work_status(r, id)).await?;
    Ok(Json(json!({"success": true, "data": status})))
}

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    days: Option<i64>,
}

pub async fn history(c: Ctx, Query(q): Query<HistoryQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let days = q.days.unwrap_or(30).max(1);
    let (records, start_date, end_date) = c
        .read(move |r| {
            let end_date = workday::now_day(r, id)?;
            let start_date = end_date.add_days(-days);
            let records = workday::list_days(r, id, start_date, end_date)?;
            Ok((records, start_date, end_date))
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "data": {
            "records": records,
            "start_date": start_date.to_string(),
            "end_date": end_date.to_string(),
        }
    })))
}

pub async fn break_start(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let break_type = body
        .get("break_type")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "rest".to_owned());
    let id = user.id;
    let brk = c
        .write(move |tx| workday::start_break(tx, id, &break_type, None))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Break started",
        "data": {"break": brk}
    })))
}

pub async fn break_end(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let brk = c.write(move |tx| workday::end_break(tx, id, None)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Break ended",
        "data": {"break": brk}
    })))
}

fn as_i64(value: &Value, key: &str) -> Option<i64> {
    match value.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

pub async fn request_correction(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let requested_by = user.id;
    let attendance_day_id = as_i64(&body, "attendance_day_id")
        .ok_or_else(|| Error::invalid("Attendance day not found"))?;
    let entity_type = body
        .get("entity_type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let entity_id = as_i64(&body, "entity_id").unwrap_or(0);
    let corrected_values = match body.get("corrected_values") {
        Some(Value::Null) | None => json!({}),
        Some(v) => v.clone(),
    };
    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let correction = c
        .write(move |tx| {
            workday::request_correction(
                tx,
                attendance_day_id,
                &entity_type,
                entity_id,
                corrected_values,
                &reason,
                requested_by,
                false,
            )
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "data": {"correction": correction}
    })))
}

// ---------------------------------------------------------------------------
// The correction choices of the old service
// ---------------------------------------------------------------------------

/// A snapshot of the entity before a correction (old `_snapshot_entity`):
/// `AttendanceWorkPeriod`, `AttendanceBreak` or `DailyAttendanceRecord`.
pub fn snapshot_entity(
    r: &twb_core::Reader,
    entity_type: &str,
    entity_id: i64,
) -> Result<Option<Value>> {
    workday::snapshot_entity(r, entity_type, entity_id)
}

/// Applies an approved correction (old `_apply_correction`). The workday area owns the
/// attendance tables and every choice: `AttendanceWorkPeriod`, `AttendanceBreak`,
/// `DailyAttendanceRecord` and `AddWorkPeriod`.
pub fn apply_correction(tx: &Tx, correction: &Correction) -> Result<bool> {
    workday::apply_correction(tx, correction)
}

/// The outcome of a reviewed correction (old `review_correction`).
pub type ReviewOutcome = twb_workday::store::ReviewOutcome;

/// Old `review_correction` with every entity type of `apply_correction`.
pub fn review_correction(
    tx: &Tx,
    correction_id: i64,
    reviewer_id: i64,
    approve: bool,
    review_comment: Option<String>,
) -> Result<ReviewOutcome> {
    workday::review_correction(tx, correction_id, reviewer_id, approve, review_comment)
}

// ---------------------------------------------------------------------------
// Attendance records cannot be deleted for good (old `IMMUTABLE_DELETE_MODELS`)
// ---------------------------------------------------------------------------

/// The old audit hook refused a hard delete of `DailyAttendanceRecord`.
pub fn delete_day(tx: &Tx, id: i64) -> Result<()> {
    workday::delete_day(tx, id)
}

/// The old audit hook refused a hard delete of `AttendanceWorkPeriod`.
pub fn delete_work_period(tx: &Tx, id: i64) -> Result<()> {
    workday::delete_work_period(tx, id)
}

/// The old audit hook refused a hard delete of `AttendanceBreak`.
pub fn delete_break(tx: &Tx, id: i64) -> Result<()> {
    workday::delete_break(tx, id)
}
