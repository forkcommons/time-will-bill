//! The attendance doors of the old `app/routes/api_v1_attendance.py`, the correction apply
//! helpers of `AttendanceComplianceService` and the full correction review (old `_snapshot_entity`,
//! `_apply_correction`, `review_correction`).
//!
//! The attendance clock, breaks, corrections and violations are implemented in `twb_workday`;
//! these doors and helpers call that crate and cover the choices the old service had.

use serde::Deserialize;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Change, Ctx, Error, Json, Query, Result, Tx};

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
    let brk = c
        .write(move |tx| workday::end_break(tx, id, None))
        .await?;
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
    match entity_type {
        "AttendanceWorkPeriod" => Ok(workday::find_period(r, entity_id)?
            .and_then(|p| serde_json::to_value(p).ok())),
        "AttendanceBreak" => Ok(workday::find_break(r, entity_id)?
            .and_then(|b| serde_json::to_value(b).ok())),
        "DailyAttendanceRecord" => {
            let Some(day) = workday::find_day(r, entity_id)? else {
                return Ok(None);
            };
            let mut value = serde_json::to_value(day).unwrap_or(Value::Null);
            if let Some(map) = value.as_object_mut() {
                map.remove("work_periods");
                map.remove("breaks");
            }
            Ok(Some(value))
        }
        _ => Ok(None),
    }
}

fn parse_datetime(raw: &str, tz: twb_core::Tz) -> Option<twb_core::Instant> {
    workday::parse_local_or_instant(raw, tz)
}

fn value_text(values: &Value, key: &str) -> Option<String> {
    match values.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn value_present(values: &Value, key: &str) -> bool {
    match values.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(_) => true,
    }
}


/// Applies an approved correction (old `_apply_correction`). The choices are
/// `AttendanceWorkPeriod`, `AttendanceBreak`, `DailyAttendanceRecord` and `AddWorkPeriod`.
pub fn apply_correction(tx: &Tx, correction: &Correction) -> Result<bool> {
    let values = match &correction.corrected_values {
        Value::Object(map) => Value::Object(map.clone()),
        _ => return Ok(false),
    };
    let now = tx.now();
    match correction.entity_type.as_str() {
        "AttendanceWorkPeriod" => {
            let Some(period) = workday::find_period(tx, correction.entity_id)? else {
                return Ok(false);
            };
            let tz = workday::user_zone(tx, period.user_id)?;
            let mut start = period.start_time;
            if value_present(&values, "start_time") {
                let Some(parsed) = values
                    .get("start_time")
                    .and_then(Value::as_str)
                    .and_then(|s| parse_datetime(s, tz))
                else {
                    return Ok(false);
                };
                start = parsed;
            }
            let mut end = period.end_time;
            if let Some(value) = values.get("end_time") {
                if value_present(&values, "end_time") {
                    let Some(parsed) = value.as_str().and_then(|s| parse_datetime(s, tz))
                    else {
                        return Ok(false);
                    };
                    end = Some(parsed);
                } else {
                    end = None;
                }
            }
            let notes = if values.get("notes").is_some() {
                value_text(&values, "notes")
            } else {
                period.notes.clone()
            };
            let duration = end.unwrap_or(now).seconds_since(start).max(0);
            tx.execute(
                "UPDATE attendance_work_periods SET start_time = ?1, end_time = ?2, duration_seconds = ?3,
                     notes = ?4, updated_at = ?5 WHERE id = ?6",
                params![start, end, duration, notes, now, period.id],
            )?;
            if let Some(session_id) = period.workday_session_id {
                tx.execute(
                    "UPDATE workday_sessions SET start_time = ?1, end_time = ?2, duration_seconds = ?3,
                         updated_at = ?4 WHERE id = ?5",
                    params![start, end, duration, now, session_id],
                )?;
            }
            workday::recalculate_totals(tx, period.attendance_day_id)?;
        }
        "AttendanceBreak" => {
            let Some(brk) = workday::find_break(tx, correction.entity_id)? else {
                return Ok(false);
            };
            let tz = workday::user_zone(tx, brk.user_id)?;
            let mut start = brk.start_time;
            if value_present(&values, "start_time") {
                let Some(parsed) = values
                    .get("start_time")
                    .and_then(Value::as_str)
                    .and_then(|s| parse_datetime(s, tz))
                else {
                    return Ok(false);
                };
                start = parsed;
            }
            let mut end = brk.end_time;
            if let Some(value) = values.get("end_time") {
                if value_present(&values, "end_time") {
                    let Some(parsed) = value.as_str().and_then(|s| parse_datetime(s, tz))
                    else {
                        return Ok(false);
                    };
                    end = Some(parsed);
                } else {
                    end = None;
                }
            }
            let duration = end.unwrap_or(now).seconds_since(start).max(0);
            tx.execute(
                "UPDATE attendance_breaks SET start_time = ?1, end_time = ?2, duration_seconds = ?3,
                     updated_at = ?4 WHERE id = ?5",
                params![start, end, duration, now, brk.id],
            )?;
            workday::recalculate_totals(tx, brk.attendance_day_id)?;
        }
        "DailyAttendanceRecord" => {
            let Some(day) = workday::find_day(tx, correction.entity_id)? else {
                return Ok(false);
            };
            let status = match values.get("status").and_then(Value::as_str) {
                Some(s)
                    if matches!(s, "present" | "absent" | "partial" | "holiday") =>
                {
                    s.to_owned()
                }
                _ => day.status.clone(),
            };
            let notes = if values.get("compliance_notes").is_some() {
                value_text(&values, "compliance_notes")
            } else {
                day.compliance_notes.clone()
            };
            tx.execute(
                "UPDATE daily_attendance_records SET status = ?1, compliance_notes = ?2,
                     updated_at = ?3 WHERE id = ?4",
                params![status, notes, now, day.id],
            )?;
        }
        "AddWorkPeriod" => {
            let Some(day) = workday::find_day(tx, correction.attendance_day_id)? else {
                return Ok(false);
            };
            if !day.work_periods.is_empty() {
                return Ok(false);
            }
            let tz = workday::user_zone(tx, day.user_id)?;
            let Some(start_raw) = values.get("start_time").and_then(Value::as_str) else {
                return Ok(false);
            };
            let Some(start) = parse_datetime(start_raw, tz) else {
                return Ok(false);
            };
            let end = match values.get("end_time") {
                Some(Value::String(raw)) if !raw.trim().is_empty() => {
                    let Some(parsed) = parse_datetime(raw, tz) else {
                        return Ok(false);
                    };
                    Some(parsed)
                }
                _ => None,
            };
            let duration = end.unwrap_or(now).seconds_since(start).max(0);
            let notes = value_text(&values, "notes")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            tx.execute(
                "INSERT INTO attendance_work_periods (attendance_day_id, user_id, start_time, end_time,
                     duration_seconds, source, auto_closed, notes, workday_session_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'correction', 0, ?6, NULL, ?7, ?7)",
                params![day.id, day.user_id, start, end, duration, notes, now],
            )?;
            if day.status == "absent" {
                tx.execute(
                    "UPDATE daily_attendance_records SET status = 'present', updated_at = ?1 WHERE id = ?2",
                    params![now, day.id],
                )?;
            }
            workday::recalculate_totals(tx, day.id)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// The outcome of a reviewed correction, as the old `review_correction` returned it.
pub struct ReviewOutcome {
    pub correction: Correction,
    pub applied: bool,
}

/// Old `review_correction` with every entity type of `apply_correction`.
pub fn review_correction(
    tx: &Tx,
    correction_id: i64,
    reviewer_id: i64,
    approve: bool,
    review_comment: Option<String>,
) -> Result<ReviewOutcome> {
    let Some(correction) = find_correction(tx, correction_id)? else {
        return Err(Error::not_found("Correction not found"));
    };
    if correction.status != "pending" {
        return Err(Error::conflict("Correction already reviewed"));
    }
    let now = tx.now();
    let comment = review_comment
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty());
    tx.execute(
        "UPDATE attendance_corrections SET reviewed_by = ?1, reviewed_at = ?2, review_comment = ?3,
             updated_at = ?2 WHERE id = ?4",
        params![reviewer_id, now, comment, correction_id],
    )?;
    if !approve {
        tx.execute(
            "UPDATE attendance_corrections SET status = 'rejected' WHERE id = ?1",
            [correction_id],
        )?;
        let saved = workday::get_correction(tx, correction_id)?;
        tx.log(
            Change::updated("attendance_correction", correction_id, &saved.reason)
                .describe("Rejected attendance correction")
                .before(&correction)
                .after(&saved),
        )?;
        return Ok(ReviewOutcome {
            correction: saved,
            applied: false,
        });
    }
    if !apply_correction(tx, &correction)? {
        return Err(Error::invalid("Could not apply correction"));
    }
    tx.execute(
        "UPDATE attendance_corrections SET status = 'applied', applied_at = ?1 WHERE id = ?2",
        params![now, correction_id],
    )?;
    let saved = workday::get_correction(tx, correction_id)?;
    tx.log(
        Change::updated("attendance_correction", correction_id, &saved.reason)
            .describe("Approved and applied attendance correction")
            .before(&correction)
            .after(&saved),
    )?;
    Ok(ReviewOutcome {
        correction: saved,
        applied: true,
    })
}

fn find_correction(r: &twb_core::Reader, id: i64) -> Result<Option<Correction>> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM attendance_corrections WHERE id = ?1",
            [id],
            |x| x.get(0),
        )
        .optional()?;
    match found {
        Some(_) => workday::get_correction(r, id).map(Some),
        None => Ok(None),
    }
}

