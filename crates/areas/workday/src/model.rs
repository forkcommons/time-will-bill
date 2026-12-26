//! The records of the workday area and how they look in JSON, as the old
//! `WorkdaySession.to_dict`, `DailyAttendanceRecord.to_dict`, `AttendanceWorkPeriod.to_dict`,
//! `AttendanceBreak.to_dict`, `AttendanceCorrection.to_dict` and `WorkingTimeViolation` gave them.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::Row;
use twb_core::{Date, Dec4, Instant};

use twb_core::rusqlite::types::ValueRef;

/// `"{h}h {m}m"`, `"{m}m {s}s"` or `"{s}s"` (old `WorkdaySession.duration_formatted`).
pub fn format_duration(seconds: i64) -> String {
    let s = seconds.max(0);
    let hours = s / 3600;
    let minutes = (s % 3600) / 60;
    let secs = s % 60;
    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m {secs}s")
    } else {
        format!("{secs}s")
    }
}

/// Hours as text the way the old messages wrote them ("8.0", "7.5").
pub fn hours_text(hours: Dec4) -> String {
    let text = hours.format(2).unwrap_or_else(|_| hours.to_string());
    match text.split_once('.') {
        Some((whole, frac)) => {
            let frac = frac.trim_end_matches('0');
            let frac = if frac.is_empty() { "0" } else { frac };
            format!("{whole}.{frac}")
        }
        None => text,
    }
}

/// A row of `workday_sessions` (old `WorkdaySession.to_dict`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct Session {
    pub id: i64,
    pub user_id: i64,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: Option<i64>,
    pub duration_formatted: String,
    pub current_duration_seconds: i64,
    pub notes: Option<String>,
    pub auto_closed: bool,
    pub auto_close_confirmed_at: Option<Instant>,
    pub source: String,
    pub is_active: bool,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub accuracy_m: Option<f64>,
    pub geofence_id: Option<i64>,
    pub geofence_status: Option<String>,
}

pub const SESSION_COLUMNS: &str =
    "id, user_id, start_time, end_time, duration_seconds, notes, auto_closed,
    auto_close_confirmed_at, source, latitude, longitude, accuracy_m, geofence_id, geofence_status";

/// Builds a session with the fields that follow from `now` (`duration_formatted` and
/// `current_duration_seconds`).
pub fn session_from_row(row: &Row, now: Instant) -> twb_core::rusqlite::Result<Session> {
    let id: i64 = row.get(0)?;
    let user_id: i64 = row.get(1)?;
    let start_time: Instant = row.get(2)?;
    let end_time: Option<Instant> = row.get(3)?;
    let duration_seconds: Option<i64> = row.get(4)?;
    let notes: Option<String> = row.get(5)?;
    let auto_closed: bool = row.get(6)?;
    let auto_close_confirmed_at: Option<Instant> = row.get(7)?;
    let source: String = row.get(8)?;
    let latitude: Option<f64> = row.get(9)?;
    let longitude: Option<f64> = row.get(10)?;
    let accuracy_m: Option<f64> = row.get(11)?;
    let geofence_id: Option<i64> = row.get(12)?;
    let geofence_status: Option<String> = row.get(13)?;
    let is_active = end_time.is_none();
    let current = if is_active {
        now.seconds_since(start_time).max(0)
    } else {
        duration_seconds.unwrap_or(0)
    };
    let shown = if is_active {
        current
    } else {
        duration_seconds.unwrap_or(0)
    };
    Ok(Session {
        id,
        user_id,
        start_time,
        end_time,
        duration_seconds,
        duration_formatted: format_duration(shown),
        current_duration_seconds: current,
        notes,
        auto_closed,
        auto_close_confirmed_at,
        source,
        is_active,
        latitude,
        longitude,
        accuracy_m,
        geofence_id,
        geofence_status,
    })
}

/// A row of `attendance_work_periods` (old `AttendanceWorkPeriod.to_dict`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct WorkPeriod {
    pub id: i64,
    pub attendance_day_id: i64,
    pub user_id: i64,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: Option<i64>,
    pub source: String,
    pub auto_closed: bool,
    pub notes: Option<String>,
    pub is_active: bool,
    pub workday_session_id: Option<i64>,
}

pub const PERIOD_COLUMNS: &str =
    "id, attendance_day_id, user_id, start_time, end_time, duration_seconds,
    source, auto_closed, notes, workday_session_id";

pub fn period_from_row(row: &Row) -> twb_core::rusqlite::Result<WorkPeriod> {
    let end_time: Option<Instant> = row.get(4)?;
    Ok(WorkPeriod {
        id: row.get(0)?,
        attendance_day_id: row.get(1)?,
        user_id: row.get(2)?,
        start_time: row.get(3)?,
        end_time,
        duration_seconds: row.get(5)?,
        source: row.get(6)?,
        auto_closed: row.get(7)?,
        notes: row.get(8)?,
        is_active: end_time.is_none(),
        workday_session_id: row.get(9)?,
    })
}

/// A row of `attendance_breaks` (old `AttendanceBreak.to_dict`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct AttendanceBreak {
    pub id: i64,
    pub attendance_day_id: i64,
    pub work_period_id: Option<i64>,
    pub user_id: i64,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: Option<i64>,
    pub break_type: String,
    pub is_auto_break: bool,
    pub is_active: bool,
}

pub const BREAK_COLUMNS: &str =
    "id, attendance_day_id, work_period_id, user_id, start_time, end_time,
    duration_seconds, break_type, is_auto_break";

pub fn break_from_row(row: &Row) -> twb_core::rusqlite::Result<AttendanceBreak> {
    let end_time: Option<Instant> = row.get(5)?;
    Ok(AttendanceBreak {
        id: row.get(0)?,
        attendance_day_id: row.get(1)?,
        work_period_id: row.get(2)?,
        user_id: row.get(3)?,
        start_time: row.get(4)?,
        end_time,
        duration_seconds: row.get(6)?,
        break_type: row.get(7)?,
        is_auto_break: row.get(8)?,
        is_active: end_time.is_none(),
    })
}

/// A row of `daily_attendance_records` with its work periods and breaks (old
/// `DailyAttendanceRecord.to_dict(include_periods=True)`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct Day {
    pub id: i64,
    pub user_id: i64,
    pub work_date: Date,
    pub status: String,
    pub time_off_request_id: Option<i64>,
    pub leave_type_id: Option<i64>,
    pub leave_type_name: Option<String>,
    pub total_work_seconds: i64,
    pub total_break_seconds: i64,
    pub total_work_hours: Dec4,
    pub total_break_hours: Dec4,
    pub locked_at: Option<Instant>,
    pub locked_by: Option<i64>,
    pub is_locked: bool,
    pub timesheet_period_id: Option<i64>,
    pub compliance_notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub work_periods: Vec<WorkPeriod>,
    pub breaks: Vec<AttendanceBreak>,
}

/// A row of `attendance_corrections` (old `AttendanceCorrection.to_dict`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct Correction {
    pub id: i64,
    pub attendance_day_id: i64,
    pub entity_type: String,
    pub entity_id: i64,
    #[ts(type = "unknown | null")]
    pub original_values: Option<serde_json::Value>,
    #[ts(type = "unknown")]
    pub corrected_values: serde_json::Value,
    pub reason: String,
    pub status: String,
    pub requested_by: i64,
    pub reviewed_by: Option<i64>,
    pub reviewed_at: Option<Instant>,
    pub review_comment: Option<String>,
    pub applied_at: Option<Instant>,
    pub created_at: Instant,
}

/// A correction as the admin list and the person's history show it: with the day, the person and the
/// typed change.
#[derive(Debug, Clone, Serialize, TS)]
pub struct CorrectionView {
    pub id: i64,
    pub attendance_day_id: i64,
    pub entity_type: String,
    pub entity_id: i64,
    #[ts(type = "unknown | null")]
    pub original_values: Option<serde_json::Value>,
    #[ts(type = "unknown")]
    pub corrected_values: serde_json::Value,
    pub reason: String,
    pub status: String,
    pub requested_by: i64,
    pub reviewed_by: Option<i64>,
    pub reviewed_at: Option<Instant>,
    pub review_comment: Option<String>,
    pub applied_at: Option<Instant>,
    pub created_at: Instant,
    pub work_date: Option<Date>,
    pub requester_name: Option<String>,
    pub requester_username: Option<String>,
    pub change_summary: CorrectionChange,
}

/// The corrected values the old screens showed: start, end and notes.
#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct CorrectionChange {
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub notes: Option<String>,
    pub status: Option<String>,
    pub compliance_notes: Option<String>,
}

pub const CORRECTION_COLUMNS: &str =
    "id, attendance_day_id, entity_type, entity_id, original_values,
    corrected_values, reason, status, requested_by, reviewed_by, reviewed_at, review_comment,
    applied_at, created_at";

fn json_text(v: ValueRef<'_>) -> twb_core::rusqlite::Result<Option<serde_json::Value>> {
    match v {
        ValueRef::Null => Ok(None),
        ValueRef::Text(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|e| {
                twb_core::rusqlite::Error::FromSqlConversionFailure(0, v.data_type(), Box::new(e))
            })?;
            serde_json::from_str(text).map(Some).map_err(|e| {
                twb_core::rusqlite::Error::FromSqlConversionFailure(0, v.data_type(), Box::new(e))
            })
        }
        other => Err(twb_core::rusqlite::Error::InvalidColumnType(
            0,
            "json".into(),
            other.data_type(),
        )),
    }
}

pub fn correction_from_row(row: &Row) -> twb_core::rusqlite::Result<Correction> {
    Ok(Correction {
        id: row.get(0)?,
        attendance_day_id: row.get(1)?,
        entity_type: row.get(2)?,
        entity_id: row.get(3)?,
        original_values: json_text(row.get_ref(4)?)?,
        corrected_values: json_text(row.get_ref(5)?)?.unwrap_or(serde_json::Value::Null),
        reason: row.get(6)?,
        status: row.get(7)?,
        requested_by: row.get(8)?,
        reviewed_by: row.get(9)?,
        reviewed_at: row.get(10)?,
        review_comment: row.get(11)?,
        applied_at: row.get(12)?,
        created_at: row.get(13)?,
    })
}

/// A row of `working_time_violations` with the person's name for the admin list.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Violation {
    pub id: i64,
    pub user_id: i64,
    pub user_name: Option<String>,
    pub username: Option<String>,
    pub period_type: String,
    pub period_start: Date,
    pub period_end: Date,
    pub limit_hours: Dec4,
    pub actual_hours: Dec4,
    pub hours_over: Dec4,
    pub status: String,
    pub justification: Option<String>,
    pub justification_submitted_at: Option<Instant>,
    pub acknowledged_by_user_id: Option<i64>,
    pub acknowledged_at: Option<Instant>,
    pub notified_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

pub const VIOLATION_SELECT: &str =
    "SELECT v.id, v.user_id, u.full_name, u.username, v.period_type, v.period_start,
    v.period_end, v.limit_hours, v.actual_hours, v.hours_over, v.status, v.justification,
    v.justification_submitted_at, v.acknowledged_by_user_id, v.acknowledged_at, v.notified_at,
    v.created_at, v.updated_at
    FROM working_time_violations v LEFT JOIN users u ON u.id = v.user_id";

pub fn violation_from_row(row: &Row) -> twb_core::rusqlite::Result<Violation> {
    let full_name: Option<String> = row.get(2)?;
    let username: Option<String> = row.get(3)?;
    let user_name = full_name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .or_else(|| username.clone());
    Ok(Violation {
        id: row.get(0)?,
        user_id: row.get(1)?,
        user_name,
        username,
        period_type: row.get(4)?,
        period_start: row.get(5)?,
        period_end: row.get(6)?,
        limit_hours: row.get(7)?,
        actual_hours: row.get(8)?,
        hours_over: row.get(9)?,
        status: row.get(10)?,
        justification: row.get(11)?,
        justification_submitted_at: row.get(12)?,
        acknowledged_by_user_id: row.get(13)?,
        acknowledged_at: row.get(14)?,
        notified_at: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

/// The compliance settings of the office, with the person's overrides (old `get_compliance_settings`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct ComplianceSettings {
    pub enabled: bool,
    pub jurisdiction_preset: String,
    pub standard_daily_hours: Dec4,
    pub standard_weekly_hours: Dec4,
    pub break_after_hours: Dec4,
    pub min_break_minutes: i64,
    pub min_daily_rest_hours: Dec4,
    pub retention_years: i64,
    pub require_workday_registration: bool,
    #[ts(type = "unknown | null")]
    pub royal_decree_config: Option<serde_json::Value>,
}

/// One compliance warning of a day (old `get_compliance_warnings` items).
#[derive(Debug, Clone, Serialize, TS)]
pub struct Warning {
    pub r#type: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<Dec4>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<Dec4>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_break_minutes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_minutes: Option<i64>,
}

/// The status of the active workday (old `AttendanceComplianceService.get_status`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct WorkStatus {
    pub work_active: bool,
    pub break_active: bool,
    pub work_period: Option<WorkPeriod>,
    #[serde(rename = "break")]
    pub active_break: Option<AttendanceBreak>,
    pub today: Option<Day>,
}
