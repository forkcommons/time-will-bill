//! The rules of attendance and workday sessions: clock in and out, breaks, the day totals, the
//! correction requests and their review, auto-closed sessions and the mirror into the old
//! `workday_sessions` table. They follow the old `AttendanceComplianceService` and
//! `WorkdaySessionService`.
//!
//! `workday_sessions` is this area's table. The attendance tables (`daily_attendance_records`,
//! `attendance_work_periods`, `attendance_breaks`, `attendance_corrections`) belong to the `belgium`
//! area, whose crate is still empty; this module writes them with SQL as a stand-in (see SHARED).

use serde_json::{Value, json};
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{
    App, Audience, Change, Date, Dec4, Error, Event, Instant, Reader, Result, Tx, Tz, User,
};

use crate::model::{
    AttendanceBreak, BREAK_COLUMNS, CORRECTION_COLUMNS, ComplianceSettings, Correction,
    CorrectionChange, CorrectionView, Day, PERIOD_COLUMNS, SESSION_COLUMNS, Session, Warning,
    WorkPeriod, WorkStatus, break_from_row, correction_from_row, format_duration, hours_text,
    period_from_row, session_from_row,
};

fn bad(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(StatusCode::BAD_REQUEST, code, message)
}

/// The time zone of the person, else of the office.
pub fn user_zone(r: &Reader, user_id: i64) -> Result<Tz> {
    let name: Option<String> = r
        .query_row("SELECT timezone FROM users WHERE id = ?1", [user_id], |x| {
            x.get(0)
        })
        .optional()?
        .flatten();
    match name.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(zone) => twb_core::time::zone(zone).or_else(|_| r.office_zone()),
        None => r.office_zone(),
    }
}

pub fn day_of(r: &Reader, user_id: i64, at: Instant) -> Result<Date> {
    Ok(at.date_in(user_zone(r, user_id)?))
}

pub fn now_day(r: &Reader, user_id: i64) -> Result<Date> {
    day_of(r, user_id, r.now())
}

/// The first and the last moment of a local day (the second is the start of the next day).
pub fn day_bounds(r: &Reader, user_id: i64, day: Date) -> Result<(Instant, Instant)> {
    let tz = user_zone(r, user_id)?;
    let midnight =
        chrono::NaiveTime::from_hms_opt(0, 0, 0).ok_or_else(|| Error::internal("midnight"))?;
    let start = Instant::from_local(day, midnight, tz)?;
    let end = Instant::from_local(day.add_days(1), midnight, tz)?;
    Ok((start, end))
}

/// Reads a wall clock time of the person's form, or an RFC 3339 moment.
pub fn parse_local_or_instant(raw: &str, tz: Tz) -> Option<Instant> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(instant) = Instant::parse(s) {
        return Some(instant);
    }
    let (date_part, time_part) = s.split_once('T').or_else(|| s.split_once(' '))?;
    let date = Date::parse(date_part.trim()).ok()?;
    let time_part = time_part.trim();
    let mut parts = time_part.split(':');
    let hour: u32 = parts.next()?.trim().parse().ok()?;
    let minute: u32 = parts.next()?.trim().parse().ok()?;
    let second: u32 = match parts.next() {
        Some(rest) => rest.trim().parse().unwrap_or(0),
        None => 0,
    };
    let time = chrono::NaiveTime::from_hms_opt(hour, minute, second)?;
    Instant::from_local(date, time, tz).ok()
}

/// Old `parse_workday_end_time`: ISO or datetime-local, as the person's wall clock.
pub fn parse_end_time(raw: &str, tz: Tz) -> Option<Instant> {
    parse_local_or_instant(raw, tz)
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// Old `get_compliance_settings`: the office settings with the person's overrides.
pub fn compliance_settings(r: &Reader, user_id: Option<i64>) -> Result<ComplianceSettings> {
    let mut preset: String = r
        .setting("compliance_jurisdiction_preset")
        .unwrap_or_else(|_| "custom".to_owned());
    let mut daily: Dec4 = r
        .setting("compliance_standard_daily_hours")
        .unwrap_or(Dec4::from_raw(80_000));
    let mut weekly: Dec4 = r
        .setting("compliance_standard_weekly_hours")
        .unwrap_or(Dec4::from_raw(380_000));
    if let Some(id) = user_id {
        let found: Option<(Option<String>, Option<Dec4>, Option<Dec4>)> = r
            .query_row(
                "SELECT compliance_jurisdiction_preset, compliance_standard_daily_hours,
                        compliance_standard_weekly_hours FROM users WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        if let Some((p, d, w)) = found {
            if let Some(p) = p.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
                preset = p;
            }
            if let Some(d) = d {
                daily = d;
            }
            if let Some(w) = w {
                weekly = w;
            }
        }
    }
    let royal_decree_config: Option<Value> = r
        .query_row(
            "SELECT compliance_royal_decree_config FROM settings ORDER BY id LIMIT 1",
            [],
            |x| x.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten()
        .and_then(|text| serde_json::from_str(&text).ok());
    Ok(ComplianceSettings {
        enabled: r.setting("compliance_enabled").unwrap_or(false),
        jurisdiction_preset: preset,
        standard_daily_hours: daily,
        standard_weekly_hours: weekly,
        break_after_hours: r
            .setting("compliance_break_after_hours")
            .unwrap_or(Dec4::from_raw(60_000)),
        min_break_minutes: r.setting("compliance_min_break_minutes").unwrap_or(15),
        min_daily_rest_hours: r
            .setting("compliance_min_daily_rest_hours")
            .unwrap_or(Dec4::from_raw(110_000)),
        retention_years: r
            .setting("compliance_attendance_retention_years")
            .unwrap_or(10),
        require_workday_registration: r
            .setting("compliance_require_workday_registration")
            .unwrap_or(false),
        royal_decree_config,
    })
}

// ---------------------------------------------------------------------------
// Days and their rows
// ---------------------------------------------------------------------------

pub fn find_day(r: &Reader, id: i64) -> Result<Option<Day>> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM daily_attendance_records WHERE id = ?1",
            [id],
            |x| x.get(0),
        )
        .optional()?;
    match found {
        Some(id) => load_day(r, id).map(Some),
        None => Ok(None),
    }
}

pub fn load_day(r: &Reader, id: i64) -> Result<Day> {
    let row = r.query_row(
        "SELECT d.id, d.user_id, d.work_date, d.status, d.time_off_request_id, d.leave_type_id,
                l.name, d.total_work_seconds, d.total_break_seconds, d.locked_at, d.locked_by,
                d.timesheet_period_id, d.compliance_notes, d.created_at, d.updated_at
         FROM daily_attendance_records d LEFT JOIN leave_types l ON l.id = d.leave_type_id
         WHERE d.id = ?1",
        [id],
        |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, i64>(1)?,
                x.get::<_, Date>(2)?,
                x.get::<_, String>(3)?,
                x.get::<_, Option<i64>>(4)?,
                x.get::<_, Option<i64>>(5)?,
                x.get::<_, Option<String>>(6)?,
                x.get::<_, i64>(7)?,
                x.get::<_, i64>(8)?,
                x.get::<_, Option<Instant>>(9)?,
                x.get::<_, Option<i64>>(10)?,
                x.get::<_, Option<i64>>(11)?,
                x.get::<_, Option<String>>(12)?,
                x.get::<_, Instant>(13)?,
                x.get::<_, Instant>(14)?,
            ))
        },
    )?;
    let (
        id,
        user_id,
        work_date,
        status,
        time_off_request_id,
        leave_type_id,
        leave_type_name,
        total_work_seconds,
        total_break_seconds,
        locked_at,
        locked_by,
        timesheet_period_id,
        compliance_notes,
        created_at,
        updated_at,
    ) = row;
    Ok(Day {
        id,
        user_id,
        work_date,
        status,
        time_off_request_id,
        leave_type_id,
        leave_type_name,
        total_work_seconds,
        total_break_seconds,
        total_work_hours: Dec4::hours_from_seconds(total_work_seconds)?.round_to(2)?,
        total_break_hours: Dec4::hours_from_seconds(total_break_seconds)?.round_to(2)?,
        locked_at,
        locked_by,
        is_locked: locked_at.is_some(),
        timesheet_period_id,
        compliance_notes,
        created_at,
        updated_at,
        work_periods: periods_of(r, id)?,
        breaks: breaks_of(r, id)?,
    })
}

pub fn find_day_for(r: &Reader, user_id: i64, work_date: Date) -> Result<Option<Day>> {
    let id: Option<i64> = r
        .query_row(
            "SELECT id FROM daily_attendance_records WHERE user_id = ?1 AND work_date = ?2",
            params![user_id, work_date],
            |x| x.get(0),
        )
        .optional()?;
    match id {
        Some(id) => load_day(r, id).map(Some),
        None => Ok(None),
    }
}

pub fn get_or_create_day(tx: &Tx, user_id: i64, work_date: Date) -> Result<Day> {
    if let Some(day) = find_day_for(tx, user_id, work_date)? {
        return Ok(day);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO daily_attendance_records (user_id, work_date, status, created_at, updated_at)
         VALUES (?1, ?2, 'present', ?3, ?3)",
        params![user_id, work_date, now],
    )?;
    load_day(tx, tx.last_insert_rowid())
}

pub fn periods_of(r: &Reader, day_id: i64) -> Result<Vec<WorkPeriod>> {
    let mut q = r.prepare(&format!(
        "SELECT {PERIOD_COLUMNS} FROM attendance_work_periods WHERE attendance_day_id = ?1 ORDER BY start_time ASC, id ASC"
    ))?;
    let rows = q.query_map([day_id], period_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn breaks_of(r: &Reader, day_id: i64) -> Result<Vec<AttendanceBreak>> {
    let mut q = r.prepare(&format!(
        "SELECT {BREAK_COLUMNS} FROM attendance_breaks WHERE attendance_day_id = ?1 ORDER BY start_time ASC, id ASC"
    ))?;
    let rows = q.query_map([day_id], break_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_period(r: &Reader, id: i64) -> Result<Option<WorkPeriod>> {
    Ok(r.query_row(
        &format!("SELECT {PERIOD_COLUMNS} FROM attendance_work_periods WHERE id = ?1"),
        [id],
        period_from_row,
    )
    .optional()?)
}

pub fn find_break(r: &Reader, id: i64) -> Result<Option<AttendanceBreak>> {
    Ok(r.query_row(
        &format!("SELECT {BREAK_COLUMNS} FROM attendance_breaks WHERE id = ?1"),
        [id],
        break_from_row,
    )
    .optional()?)
}

// ---------------------------------------------------------------------------
// Attendance records cannot be deleted for good (old `IMMUTABLE_DELETE_MODELS`)
// ---------------------------------------------------------------------------

fn refuse_hard_delete(entity_type: &str) -> Error {
    Error::new(
        StatusCode::BAD_REQUEST,
        "immutable_attendance",
        format!(
            "Hard delete of {entity_type} is not allowed. Use the attendance correction workflow."
        ),
    )
}

/// The old audit hook refused a hard delete of `DailyAttendanceRecord`. Attendance is kept for
/// compliance; a correction changes it. This is the delete door and it always refuses.
pub fn delete_day(tx: &Tx, id: i64) -> Result<()> {
    if find_day(tx, id)?.is_none() {
        return Err(Error::not_found("Attendance day not found"));
    }
    Err(refuse_hard_delete("DailyAttendanceRecord"))
}

/// The old audit hook refused a hard delete of `AttendanceWorkPeriod`.
pub fn delete_work_period(tx: &Tx, id: i64) -> Result<()> {
    if find_period(tx, id)?.is_none() {
        return Err(Error::not_found("Work period not found"));
    }
    Err(refuse_hard_delete("AttendanceWorkPeriod"))
}

/// The old audit hook refused a hard delete of `AttendanceBreak`.
pub fn delete_break(tx: &Tx, id: i64) -> Result<()> {
    if find_break(tx, id)?.is_none() {
        return Err(Error::not_found("Attendance break not found"));
    }
    Err(refuse_hard_delete("AttendanceBreak"))
}

pub fn active_period(r: &Reader, user_id: i64) -> Result<Option<WorkPeriod>> {
    Ok(r.query_row(
        &format!(
            "SELECT {PERIOD_COLUMNS} FROM attendance_work_periods WHERE user_id = ?1 AND end_time IS NULL ORDER BY id LIMIT 1"
        ),
        [user_id],
        period_from_row,
    )
    .optional()?)
}

pub fn active_break(r: &Reader, user_id: i64) -> Result<Option<AttendanceBreak>> {
    Ok(r.query_row(
        &format!(
            "SELECT {BREAK_COLUMNS} FROM attendance_breaks WHERE user_id = ?1 AND end_time IS NULL ORDER BY id LIMIT 1"
        ),
        [user_id],
        break_from_row,
    )
    .optional()?)
}

/// Old `is_day_locked`: a locked attendance day, or a closed timesheet period that holds the day.
pub fn is_day_locked(tx: &Tx, user_id: i64, work_date: Date) -> Result<bool> {
    let locked: Option<Option<Instant>> = tx
        .query_row(
            "SELECT locked_at FROM daily_attendance_records WHERE user_id = ?1 AND work_date = ?2",
            params![user_id, work_date],
            |x| x.get(0),
        )
        .optional()?;
    if matches!(locked, Some(Some(_))) {
        return Ok(true);
    }
    Ok(twb_approvals::is_locked(tx, user_id, work_date)?.is_some())
}

/// Old `AttendanceComplianceService.lock_days_for_period`: lock the attendance days of one person
/// in `period_start..=period_end` that are not locked yet. Safe to run twice.
pub fn lock_days_for_period(
    tx: &Tx,
    user_id: i64,
    period_start: Date,
    period_end: Date,
    period_id: i64,
    locker_id: Option<i64>,
) -> Result<usize> {
    let now = tx.now();
    Ok(tx.execute(
        "UPDATE daily_attendance_records
         SET locked_at = ?1, locked_by = ?2, timesheet_period_id = ?3, updated_at = ?1
         WHERE user_id = ?4 AND work_date >= ?5 AND work_date <= ?6 AND locked_at IS NULL",
        params![now, locker_id, period_id, user_id, period_start, period_end],
    )?)
}

/// Listener of `timesheet_period.closed`: locks the attendance days of the closed period.
pub async fn on_timesheet_period_closed(app: App, event: Event) -> Result<()> {
    if event.name != "timesheet_period.closed" {
        return Ok(());
    }
    let id = event.payload.get("id").and_then(Value::as_i64);
    let user_id = event.payload.get("user_id").and_then(Value::as_i64);
    let start = event
        .payload
        .get("period_start")
        .and_then(Value::as_str)
        .and_then(|s| Date::parse(s).ok());
    let end = event
        .payload
        .get("period_end")
        .and_then(Value::as_str)
        .and_then(|s| Date::parse(s).ok());
    let locker_id = event.payload.get("closed_by").and_then(Value::as_i64);
    let (Some(id), Some(user_id), Some(start), Some(end)) = (id, user_id, start, end) else {
        return Ok(());
    };
    app.write(move |tx| lock_days_for_period(tx, user_id, start, end, id, locker_id).map(|_| ()))
        .await
}

/// Old `can_start_work`.
pub fn can_start_work(r: &Reader, user_id: i64) -> Result<()> {
    if active_period(r, user_id)?.is_some() {
        return Err(bad(
            "workday_already_active",
            "You already have an active workday session. End it before starting a new one.",
        ));
    }
    if active_break(r, user_id)?.is_some() {
        return Err(bad(
            "workday_already_active",
            "End your break before starting work.",
        ));
    }
    Ok(())
}

/// Old `recalculate_totals`: the duration of every period and break, the day totals and status.
pub fn recalculate_totals(tx: &Tx, day_id: i64) -> Result<()> {
    let now = tx.now();
    let mut work_secs = 0i64;
    let periods: Vec<(i64, Instant, Option<Instant>)> = {
        let mut q = tx.prepare(
            "SELECT id, start_time, end_time FROM attendance_work_periods WHERE attendance_day_id = ?1",
        )?;
        let rows = q.query_map([day_id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (id, start, end) in periods {
        let duration = (end.unwrap_or(now).seconds_since(start)).max(0);
        tx.execute(
            "UPDATE attendance_work_periods SET duration_seconds = ?1 WHERE id = ?2",
            params![duration, id],
        )?;
        work_secs += duration;
    }
    let mut break_secs = 0i64;
    let breaks: Vec<(i64, Instant, Option<Instant>)> = {
        let mut q = tx.prepare(
            "SELECT id, start_time, end_time FROM attendance_breaks WHERE attendance_day_id = ?1",
        )?;
        let rows = q.query_map([day_id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (id, start, end) in breaks {
        let duration = (end.unwrap_or(now).seconds_since(start)).max(0);
        tx.execute(
            "UPDATE attendance_breaks SET duration_seconds = ?1 WHERE id = ?2",
            params![duration, id],
        )?;
        break_secs += duration;
    }
    let status: String = tx.query_row(
        "SELECT status FROM daily_attendance_records WHERE id = ?1",
        [day_id],
        |x| x.get(0),
    )?;
    let next = if status == "absent" {
        status
    } else if work_secs > 0 && status != "holiday" && status != "absent" {
        "present".to_owned()
    } else {
        status
    };
    tx.execute(
        "UPDATE daily_attendance_records SET total_work_seconds = ?1, total_break_seconds = ?2,
             status = ?3, updated_at = ?4 WHERE id = ?5",
        params![work_secs, break_secs, next, now, day_id],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Workday sessions
// ---------------------------------------------------------------------------

pub fn session_by_id(r: &Reader, id: i64) -> Result<Option<Session>> {
    let now = r.now();
    Ok(r.query_row(
        &format!("SELECT {SESSION_COLUMNS} FROM workday_sessions WHERE id = ?1"),
        [id],
        |row| session_from_row(row, now),
    )
    .optional()?)
}

pub fn session_of_user(r: &Reader, id: i64, user_id: i64) -> Result<Option<Session>> {
    let now = r.now();
    Ok(r.query_row(
        &format!("SELECT {SESSION_COLUMNS} FROM workday_sessions WHERE id = ?1 AND user_id = ?2"),
        params![id, user_id],
        |row| session_from_row(row, now),
    )
    .optional()?)
}

/// The active session of a person (old `WorkdaySession.get_active_for_user`).
pub fn active_session(r: &Reader, user_id: i64) -> Result<Option<Session>> {
    let now = r.now();
    Ok(r.query_row(
        &format!(
            "SELECT {SESSION_COLUMNS} FROM workday_sessions WHERE user_id = ?1 AND end_time IS NULL ORDER BY id LIMIT 1"
        ),
        [user_id],
        |row| session_from_row(row, now),
    )
    .optional()?)
}

fn insert_session(
    tx: &Tx,
    user_id: i64,
    start_time: Instant,
    notes: Option<&str>,
    source: &str,
) -> Result<Session> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO workday_sessions (user_id, start_time, end_time, duration_seconds, notes,
             auto_closed, auto_close_confirmed_at, source, created_at, updated_at)
         VALUES (?1, ?2, NULL, NULL, ?3, 0, NULL, ?4, ?5, ?5)",
        params![user_id, start_time, notes, source, now],
    )?;
    let id = tx.last_insert_rowid();
    session_by_id(tx, id)?.ok_or_else(|| Error::internal("workday session was not saved"))
}

/// Old `WorkdaySessionService.start_workday`: the compliance clock-in and the session row.
pub fn start_workday(
    tx: &Tx,
    user_id: i64,
    notes: Option<String>,
    source: &str,
    at_time: Option<Instant>,
) -> Result<(Session, WorkPeriod)> {
    let notes = notes.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    let now = at_time.unwrap_or(tx.now());
    let work_date = day_of(tx, user_id, now)?;
    if is_day_locked(tx, user_id, work_date)? {
        return Err(bad(
            "attendance_locked",
            "Attendance record is locked for this date",
        ));
    }
    can_start_work(tx, user_id)?;
    let day = get_or_create_day(tx, user_id, work_date)?;
    if day.status == "absent" {
        tx.execute(
            "UPDATE daily_attendance_records SET status = 'present', updated_at = ?1 WHERE id = ?2",
            params![tx.now(), day.id],
        )?;
    }
    let source = if source.trim().is_empty() {
        "manual"
    } else {
        source.trim()
    };
    tx.execute(
        "INSERT INTO attendance_work_periods (attendance_day_id, user_id, start_time, end_time,
             duration_seconds, source, auto_closed, notes, workday_session_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, NULL, NULL, ?4, 0, ?5, NULL, ?6, ?6)",
        params![day.id, user_id, now, source, notes, tx.now()],
    )?;
    let period_id = tx.last_insert_rowid();
    recalculate_totals(tx, day.id)?;
    let session = insert_session(tx, user_id, now, notes.as_deref(), source)?;
    tx.execute(
        "UPDATE attendance_work_periods SET workday_session_id = ?1 WHERE id = ?2",
        params![session.id, period_id],
    )?;
    let period =
        find_period(tx, period_id)?.ok_or_else(|| Error::internal("work period was not saved"))?;
    tx.log(
        Change::created(
            "workday_session",
            session.id,
            format_duration(session.current_duration_seconds),
        )
        .after(&session),
    )?;
    tx.event_for(
        "workday.started",
        json!({"id": session.id, "user_id": user_id}),
        &Audience::new().user(user_id),
    )?;
    Ok((session, period))
}

/// Ends the active work period and appends the notes (old `clock_out`).
fn clock_out(
    tx: &Tx,
    user_id: i64,
    notes: Option<&str>,
    at_time: Option<Instant>,
) -> Result<WorkPeriod> {
    let now = at_time.unwrap_or(tx.now());
    let period = active_period(tx, user_id)?
        .ok_or_else(|| bad("no_active_workday", "No active workday session"))?;
    let day_of_period = day_of(tx, user_id, period.start_time)?;
    if is_day_locked(tx, user_id, day_of_period)? {
        return Err(bad(
            "attendance_locked",
            "Attendance record is locked for this date",
        ));
    }
    if let Some(active) = active_break(tx, user_id)? {
        end_break_row(tx, active.id, now)?;
    }
    let notes = notes.map(str::trim).filter(|n| !n.is_empty());
    let period_notes = match (period.notes.as_deref(), notes) {
        (Some(old), Some(new)) if !old.is_empty() => Some(format!("{old}\n{new}")),
        (_, Some(new)) => Some(new.to_owned()),
        (old, None) => old.map(str::to_owned),
    };
    let duration = now.seconds_since(period.start_time).max(0);
    tx.execute(
        "UPDATE attendance_work_periods SET end_time = ?1, duration_seconds = ?2, notes = ?3,
             updated_at = ?4 WHERE id = ?5",
        params![now, duration, period_notes, now, period.id],
    )?;
    recalculate_totals(tx, period.attendance_day_id)?;
    maybe_apply_auto_break(tx, period.attendance_day_id, &period, now)?;
    recalculate_totals(tx, period.attendance_day_id)?;
    find_period(tx, period.id)?.ok_or_else(|| Error::internal("work period disappeared"))
}

/// Old `_maybe_apply_auto_break`: take off a break on clock-out when the work passed the threshold
/// and the breaks are shorter than the configured time.
fn maybe_apply_auto_break(
    tx: &Tx,
    day_id: i64,
    period: &WorkPeriod,
    clock_out_time: Instant,
) -> Result<()> {
    let enabled: bool = tx.setting("auto_break_enabled").unwrap_or(false);
    if !enabled {
        return Ok(());
    }
    let after_hours: Dec4 = tx
        .setting("auto_break_after_hours")
        .unwrap_or(Dec4::from_raw(60_000));
    let duration_minutes: i64 = tx.setting("auto_break_duration_minutes").unwrap_or(30);
    if after_hours.raw() <= 0 || duration_minutes <= 0 {
        return Ok(());
    }
    let threshold_seconds = ((after_hours.raw() as i128) * 3600 / 10_000) as i64;
    let (work_seconds, break_seconds): (i64, i64) = tx.query_row(
        "SELECT total_work_seconds, total_break_seconds FROM daily_attendance_records WHERE id = ?1",
        [day_id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    if work_seconds < threshold_seconds {
        return Ok(());
    }
    let target_seconds = duration_minutes * 60;
    if break_seconds >= target_seconds {
        return Ok(());
    }
    let deficit = target_seconds - break_seconds;
    if deficit <= 0 {
        return Ok(());
    }
    let mut break_start = period.start_time.add_seconds(threshold_seconds);
    let mut break_end = break_start.add_seconds(deficit);
    if break_end > clock_out_time {
        break_end = clock_out_time;
        break_start = break_end.add_seconds(-deficit);
    }
    if break_start < period.start_time {
        break_start = period.start_time;
    }
    if break_end <= break_start {
        return Ok(());
    }
    let duration = break_end.seconds_since(break_start).max(0);
    let now = tx.now();
    tx.execute(
        "INSERT INTO attendance_breaks (attendance_day_id, work_period_id, user_id, start_time,
             end_time, duration_seconds, break_type, is_auto_break, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'rest', 1, ?7, ?7)",
        params![
            day_id,
            period.id,
            period.user_id,
            break_start,
            break_end,
            duration,
            now
        ],
    )?;
    Ok(())
}

/// Old `WorkdaySessionService.end_workday`.
pub fn end_workday(
    tx: &Tx,
    user_id: i64,
    notes: Option<String>,
    at_time: Option<Instant>,
) -> Result<Session> {
    let session = active_session(tx, user_id)?
        .ok_or_else(|| bad("no_active_workday", "No active workday session"))?;
    let now = tx.now();
    if let Some(at) = at_time {
        if at <= session.start_time {
            return Err(bad(
                "invalid_end_time",
                "Leave time must be after workday start",
            ));
        }
        if at > now {
            return Err(bad(
                "invalid_end_time",
                "Leave time cannot be in the future",
            ));
        }
    }
    let notes = notes.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    let period = clock_out(tx, user_id, notes.as_deref(), at_time)?;
    let end = period
        .end_time
        .ok_or_else(|| Error::internal("ended period has no end time"))?;
    let session_notes = match (session.notes.as_deref(), notes.as_deref()) {
        (Some(old), Some(new)) if !old.is_empty() => Some(format!("{old}\n{new}")),
        (_, Some(new)) => Some(new.to_owned()),
        (old, None) => old.map(str::to_owned),
    };
    let duration = end.seconds_since(session.start_time).max(0);
    tx.execute(
        "UPDATE workday_sessions SET end_time = ?1, duration_seconds = ?2, notes = ?3, updated_at = ?4
         WHERE id = ?5",
        params![end, duration, session_notes, now, session.id],
    )?;
    let saved = session_by_id(tx, session.id)?
        .ok_or_else(|| Error::internal("workday session disappeared"))?;
    tx.log(
        Change::updated(
            "workday_session",
            saved.id,
            saved.duration_formatted.clone(),
        )
        .before(&session)
        .after(&saved),
    )?;
    Ok(saved)
}

fn end_break_row(tx: &Tx, break_id: i64, end: Instant) -> Result<()> {
    let start: Instant = tx.query_row(
        "SELECT start_time FROM attendance_breaks WHERE id = ?1",
        [break_id],
        |x| x.get(0),
    )?;
    let duration = end.seconds_since(start).max(0);
    tx.execute(
        "UPDATE attendance_breaks SET end_time = ?1, duration_seconds = ?2, updated_at = ?3 WHERE id = ?4",
        params![end, duration, tx.now(), break_id],
    )?;
    Ok(())
}

/// Old `AttendanceComplianceService.start_break`.
pub fn start_break(
    tx: &Tx,
    user_id: i64,
    break_type: &str,
    at_time: Option<Instant>,
) -> Result<AttendanceBreak> {
    let now = at_time.unwrap_or(tx.now());
    let period = active_period(tx, user_id)?
        .ok_or_else(|| bad("no_active_workday", "Start work before taking a break"))?;
    if active_break(tx, user_id)?.is_some() {
        return Err(bad("break_already_active", "Break already in progress"));
    }
    let work_date = day_of(tx, user_id, period.start_time)?;
    if is_day_locked(tx, user_id, work_date)? {
        return Err(bad(
            "attendance_locked",
            "Attendance record is locked for this date",
        ));
    }
    let break_type = match break_type.trim().to_ascii_lowercase().as_str() {
        "meal" => "meal",
        "other" => "other",
        _ => "rest",
    };
    tx.execute(
        "INSERT INTO attendance_breaks (attendance_day_id, work_period_id, user_id, start_time,
             end_time, duration_seconds, break_type, is_auto_break, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, NULL, NULL, ?5, 0, ?6, ?6)",
        params![
            period.attendance_day_id,
            period.id,
            user_id,
            now,
            break_type,
            tx.now()
        ],
    )?;
    let id = tx.last_insert_rowid();
    recalculate_totals(tx, period.attendance_day_id)?;
    let saved = find_break(tx, id)?.ok_or_else(|| Error::internal("break was not saved"))?;
    tx.event_for(
        "workday.break_started",
        json!({"id": saved.id, "user_id": user_id}),
        &Audience::new().user(user_id),
    )?;
    Ok(saved)
}

/// Old `AttendanceComplianceService.end_break`.
pub fn end_break(tx: &Tx, user_id: i64, at_time: Option<Instant>) -> Result<AttendanceBreak> {
    let now = at_time.unwrap_or(tx.now());
    let brk =
        active_break(tx, user_id)?.ok_or_else(|| bad("no_active_break", "No active break"))?;
    let work_date = day_of(tx, user_id, brk.start_time)?;
    if is_day_locked(tx, user_id, work_date)? {
        return Err(bad(
            "attendance_locked",
            "Attendance record is locked for this date",
        ));
    }
    end_break_row(tx, brk.id, now)?;
    recalculate_totals(tx, brk.attendance_day_id)?;
    let saved = find_break(tx, brk.id)?.ok_or_else(|| Error::internal("break disappeared"))?;
    tx.event_for(
        "workday.break_ended",
        json!({"id": saved.id, "user_id": user_id}),
        &Audience::new().user(user_id),
    )?;
    Ok(saved)
}

/// Old `get_status`.
pub fn work_status(r: &Reader, user_id: i64) -> Result<WorkStatus> {
    let period = active_period(r, user_id)?;
    let brk = active_break(r, user_id)?;
    let today = find_day_for(r, user_id, now_day(r, user_id)?)?;
    Ok(WorkStatus {
        work_active: period.is_some(),
        break_active: brk.is_some(),
        work_period: period,
        active_break: brk,
        today,
    })
}

/// Old `list_days`: the attendance days of a person between two dates, newest first.
pub fn list_days(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<Vec<Day>> {
    let ids: Vec<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM daily_attendance_records WHERE user_id = ?1 AND work_date >= ?2 AND work_date <= ?3
             ORDER BY work_date DESC, id DESC",
        )?;
        let rows = q.query_map(params![user_id, start, end], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut days = Vec::with_capacity(ids.len());
    for id in ids {
        days.push(load_day(r, id)?);
    }
    Ok(days)
}

/// Old `get_total_hours`: the sum of the stored work seconds of the days.
pub fn total_hours(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<Dec4> {
    let seconds: i64 = r.query_row(
        "SELECT coalesce(sum(total_work_seconds), 0) FROM daily_attendance_records
             WHERE user_id = ?1 AND work_date >= ?2 AND work_date <= ?3",
        params![user_id, start, end],
        |x| x.get(0),
    )?;
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// Old `WorkdaySession.get_total_seconds_for_period`: session time clipped to a date range, with an
/// open session counted up to now.
pub fn session_seconds_for_period(
    r: &Reader,
    user_id: i64,
    start_date: Date,
    end_date: Date,
) -> Result<i64> {
    let (start, _) = day_bounds(r, user_id, start_date)?;
    let (_, end) = day_bounds(r, user_id, end_date)?;
    let now = r.now();
    let mut q = r.prepare(
        "SELECT start_time, end_time FROM workday_sessions
         WHERE user_id = ?1 AND start_time <= ?2 AND (end_time IS NULL OR end_time >= ?3)",
    )?;
    let rows = q.query_map(params![user_id, end, start], |x| {
        Ok((x.get::<_, Instant>(0)?, x.get::<_, Option<Instant>>(1)?))
    })?;
    let mut total = 0i64;
    for row in rows {
        let (s, e) = row?;
        let session_end = e.unwrap_or(now);
        let effective_start = if s < start { start } else { s };
        let effective_end = if session_end > end { end } else { session_end };
        if effective_end > effective_start {
            total += effective_end.seconds_since(effective_start);
        }
    }
    Ok(total)
}

/// Old `WorkdaySession.get_total_hours_for_period`.
pub fn session_hours_for_period(
    r: &Reader,
    user_id: i64,
    start_date: Date,
    end_date: Date,
) -> Result<Dec4> {
    Dec4::hours_from_seconds(session_seconds_for_period(
        r, user_id, start_date, end_date,
    )?)?
    .round_to(2)
}

/// Old `WorkdaySessionService.get_total_hours`: compliance hours first, else the sessions.
pub fn get_total_hours(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<Dec4> {
    let hours = total_hours(r, user_id, start, end)?;
    if hours > Dec4::ZERO {
        return Ok(hours);
    }
    session_hours_for_period(r, user_id, start, end)
}

// ---------------------------------------------------------------------------
// Warnings and daily rest
// ---------------------------------------------------------------------------

/// Old `compute_daily_rest_hours`: hours between the end of the last shift of the day before and
/// the start of the first period of the day.
pub fn compute_daily_rest_hours(r: &Reader, user_id: i64, work_date: Date) -> Result<Option<Dec4>> {
    let prev_day = work_date.add_days(-1);
    let prev_end: Option<Instant> = r
        .query_row(
            "SELECT p.end_time FROM attendance_work_periods p
             JOIN daily_attendance_records d ON d.id = p.attendance_day_id
             WHERE d.user_id = ?1 AND d.work_date = ?2 AND p.end_time IS NOT NULL
             ORDER BY p.end_time DESC LIMIT 1",
            params![user_id, prev_day],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    let today_start: Option<Instant> = r
        .query_row(
            "SELECT p.start_time FROM attendance_work_periods p
             JOIN daily_attendance_records d ON d.id = p.attendance_day_id
             WHERE d.user_id = ?1 AND d.work_date = ?2
             ORDER BY p.start_time ASC LIMIT 1",
            params![user_id, work_date],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    let (Some(prev_end), Some(today_start)) = (prev_end, today_start) else {
        return Ok(None);
    };
    let rest = today_start.seconds_since(prev_end);
    Ok(Some(Dec4::hours_from_seconds(rest)?.round_to(2)?))
}

/// Old `get_compliance_warnings`.
pub fn compliance_warnings(r: &Reader, user_id: i64, work_date: Date) -> Result<Vec<Warning>> {
    let Some(day) = find_day_for(r, user_id, work_date)? else {
        return Ok(Vec::new());
    };
    let cfg = compliance_settings(r, Some(user_id))?;
    let mut warnings = Vec::new();
    let work_seconds = day.total_work_seconds.max(0);
    let break_seconds = day.total_break_seconds.max(0);
    let daily_limit_seconds = ((cfg.standard_daily_hours.raw() as i128) * 3600 / 10_000) as i64;
    if work_seconds > daily_limit_seconds {
        let work_hours = Dec4::hours_from_seconds(work_seconds)?.round_to(2)?;
        warnings.push(Warning {
            r#type: "daily_hours_exceeded".to_owned(),
            message: format!(
                "Worked {}h exceeds standard {}h",
                hours_text(work_hours),
                hours_text(cfg.standard_daily_hours)
            ),
            actual: Some(work_hours),
            limit: Some(cfg.standard_daily_hours),
            actual_break_minutes: None,
            required_minutes: None,
        });
    }
    let break_after_seconds = ((cfg.break_after_hours.raw() as i128) * 3600 / 10_000) as i64;
    let min_break_seconds = cfg.min_break_minutes * 60;
    if work_seconds >= break_after_seconds && break_seconds < min_break_seconds {
        let break_hours = Dec4::hours_from_seconds(break_seconds)?;
        warnings.push(Warning {
            r#type: "break_required".to_owned(),
            message: format!(
                "Break of at least {} min required after {}h work",
                cfg.min_break_minutes,
                hours_text(cfg.break_after_hours)
            ),
            actual: None,
            limit: None,
            actual_break_minutes: Some((break_hours.raw() as i128 * 60 / 10_000) as i64),
            required_minutes: Some(cfg.min_break_minutes),
        });
    }
    if let Some(rest_hours) = compute_daily_rest_hours(r, user_id, work_date)?
        && rest_hours < cfg.min_daily_rest_hours
    {
        warnings.push(Warning {
            r#type: "insufficient_daily_rest".to_owned(),
            message: format!(
                "Only {}h rest since previous shift (minimum {}h)",
                hours_text(rest_hours),
                hours_text(cfg.min_daily_rest_hours)
            ),
            actual: Some(rest_hours),
            limit: Some(cfg.min_daily_rest_hours),
            actual_break_minutes: None,
            required_minutes: None,
        });
    }
    Ok(warnings)
}

// ---------------------------------------------------------------------------
// Corrections
// ---------------------------------------------------------------------------

/// Old `_snapshot_entity`: the row before a correction as JSON.
pub fn snapshot_entity(r: &Reader, entity_type: &str, entity_id: i64) -> Result<Option<Value>> {
    match entity_type {
        "AttendanceWorkPeriod" => {
            Ok(find_period(r, entity_id)?.map(|p| serde_json::to_value(p).unwrap_or(Value::Null)))
        }
        "AttendanceBreak" => {
            Ok(find_break(r, entity_id)?.map(|b| serde_json::to_value(b).unwrap_or(Value::Null)))
        }
        "DailyAttendanceRecord" => {
            let id: Option<i64> = r
                .query_row(
                    "SELECT id FROM daily_attendance_records WHERE id = ?1",
                    [entity_id],
                    |x| x.get(0),
                )
                .optional()?;
            match id {
                Some(id) => Ok(Some(
                    serde_json::to_value(load_day(r, id)?).unwrap_or(Value::Null),
                )),
                None => Ok(None),
            }
        }
        _ => Ok(None),
    }
}

fn values_present(value: &Value, key: &str) -> bool {
    match value.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(_) => true,
    }
}

/// Old `request_correction`.
#[allow(clippy::too_many_arguments)]
pub fn request_correction(
    tx: &Tx,
    attendance_day_id: i64,
    entity_type: &str,
    entity_id: i64,
    corrected_values: Value,
    reason: &str,
    requested_by: i64,
    allow_locked: bool,
) -> Result<Correction> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::invalid("A reason is required for corrections"));
    }
    let Some(day) = find_day(tx, attendance_day_id)? else {
        return Err(Error::invalid("Attendance day not found"));
    };
    let requester = User::load(tx, requested_by)?;
    let is_admin = requester.as_ref().is_some_and(|u| u.is_admin);
    if day.user_id != requested_by && !is_admin {
        return Err(Error::invalid(
            "You can only request corrections for your own attendance",
        ));
    }
    if day.is_locked && !allow_locked {
        return Err(Error::invalid(
            "Locked attendance records require admin-approved corrections",
        ));
    }
    let original_values = if entity_type == "AddWorkPeriod" {
        if !day.work_periods.is_empty() {
            return Err(Error::invalid(
                "This day already has work periods; edit an existing period instead",
            ));
        }
        if !values_present(&corrected_values, "start_time") {
            return Err(Error::invalid("Start time is required"));
        }
        json!({})
    } else {
        match snapshot_entity(tx, entity_type, entity_id)? {
            Some(value) => value,
            None => return Err(Error::invalid("Entity not found")),
        }
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO attendance_corrections (attendance_day_id, entity_type, entity_id, original_values,
             corrected_values, reason, status, requested_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7, ?8, ?8)",
        params![
            attendance_day_id,
            entity_type,
            if entity_id == 0 && entity_type == "AddWorkPeriod" {
                0
            } else {
                entity_id
            },
            original_values.to_string(),
            corrected_values.to_string(),
            reason,
            requested_by,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let correction = get_correction(tx, id)?;
    tx.log(Change::created("attendance_correction", id, reason).after(&correction))?;
    Ok(correction)
}

/// Old `request_missing_work_period`.
#[allow(clippy::too_many_arguments)]
pub fn request_missing_work_period(
    tx: &Tx,
    user_id: i64,
    work_date: Date,
    start_time: Instant,
    end_time: Option<Instant>,
    reason: &str,
    notes: Option<String>,
) -> Result<Correction> {
    if is_day_locked(tx, user_id, work_date)? {
        return Err(Error::invalid("Attendance record is locked for this date"));
    }
    let day = get_or_create_day(tx, user_id, work_date)?;
    let corrected = json!({
        "start_time": start_time,
        "end_time": end_time,
        "notes": notes.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()),
    });
    request_correction(
        tx,
        day.id,
        "AddWorkPeriod",
        0,
        corrected,
        reason,
        user_id,
        false,
    )
}

pub fn get_correction(r: &Reader, id: i64) -> Result<Correction> {
    find_correction(r, id)?.ok_or_else(|| Error::not_found("Correction not found"))
}

fn change_of(values: &Value) -> CorrectionChange {
    let text = |key: &str| -> Option<String> {
        match values.get(key) {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
            Some(Value::Null) | None => None,
            Some(other) => Some(other.to_string()),
        }
    };
    CorrectionChange {
        start_time: text("start_time"),
        end_time: text("end_time"),
        notes: text("notes"),
        status: text("status"),
        compliance_notes: text("compliance_notes"),
    }
}

const VIEW_SELECT: &str =
    "SELECT c.id, c.attendance_day_id, c.entity_type, c.entity_id, c.original_values,
    c.corrected_values, c.reason, c.status, c.requested_by, c.reviewed_by, c.reviewed_at,
    c.review_comment, c.applied_at, c.created_at, d.work_date, u.full_name, u.username
    FROM attendance_corrections c
    LEFT JOIN daily_attendance_records d ON d.id = c.attendance_day_id
    LEFT JOIN users u ON u.id = c.requested_by";

fn view_from_row(row: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<CorrectionView> {
    let correction = correction_from_row(row)?;
    let change_summary = change_of(&correction.corrected_values);
    Ok(CorrectionView {
        id: correction.id,
        attendance_day_id: correction.attendance_day_id,
        entity_type: correction.entity_type,
        entity_id: correction.entity_id,
        original_values: correction.original_values,
        corrected_values: correction.corrected_values,
        reason: correction.reason,
        status: correction.status,
        requested_by: correction.requested_by,
        reviewed_by: correction.reviewed_by,
        reviewed_at: correction.reviewed_at,
        review_comment: correction.review_comment,
        applied_at: correction.applied_at,
        created_at: correction.created_at,
        work_date: row.get(14)?,
        requester_name: row.get(15)?,
        requester_username: row.get(16)?,
        change_summary,
    })
}

/// Old `list_pending_corrections`.
pub fn list_pending_corrections(r: &Reader, limit: i64) -> Result<Vec<CorrectionView>> {
    let mut q = r.prepare(&format!(
        "{VIEW_SELECT} WHERE c.status = 'pending' ORDER BY c.created_at DESC, c.id DESC LIMIT ?1"
    ))?;
    let rows = q.query_map([limit], view_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Old `list_user_corrections`.
pub fn list_user_corrections(r: &Reader, user_id: i64, limit: i64) -> Result<Vec<CorrectionView>> {
    let mut q = r.prepare(&format!(
        "{VIEW_SELECT} WHERE c.requested_by = ?1 ORDER BY c.created_at DESC, c.id DESC LIMIT ?2"
    ))?;
    let rows = q.query_map(params![user_id, limit], view_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Old `_parse_corrected_datetime`.
fn parse_corrected_datetime(raw: &str, tz: Tz) -> Option<Instant> {
    parse_local_or_instant(raw, tz)
}

fn string_of(value: &Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// Removes a geofence from the workday sessions that used it (before the geofence is deleted).
pub fn clear_geofence(tx: &Tx, geofence_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE workday_sessions SET geofence_id = NULL WHERE geofence_id = ?1",
        [geofence_id],
    )?)
}

/// Old `_apply_correction`.
pub fn apply_correction(tx: &Tx, correction: &Correction) -> Result<bool> {
    let values = match &correction.corrected_values {
        Value::Object(map) => Value::Object(map.clone()),
        _ => return Ok(false),
    };
    let now = tx.now();
    match correction.entity_type.as_str() {
        "AttendanceWorkPeriod" => {
            let Some(period) = find_period(tx, correction.entity_id)? else {
                return Ok(false);
            };
            let tz = user_zone(tx, period.user_id)?;
            let mut start = period.start_time;
            if values_present(&values, "start_time") {
                let Some(parsed) = values
                    .get("start_time")
                    .and_then(Value::as_str)
                    .and_then(|s| parse_corrected_datetime(s, tz))
                else {
                    return Ok(false);
                };
                start = parsed;
            }
            let mut end = period.end_time;
            if let Some(value) = values.get("end_time") {
                if values_present(&values, "end_time") {
                    let Some(parsed) = value.as_str().and_then(|s| parse_corrected_datetime(s, tz))
                    else {
                        return Ok(false);
                    };
                    end = Some(parsed);
                } else {
                    end = None;
                }
            }
            let notes = if values.get("notes").is_some() {
                string_of(&values, "notes")
            } else {
                period.notes.clone()
            };
            let duration = end.unwrap_or(now).seconds_since(start).max(0);
            tx.execute(
                "UPDATE attendance_work_periods SET start_time = ?1, end_time = ?2, duration_seconds = ?3,
                     notes = ?4, updated_at = ?5 WHERE id = ?6",
                params![start, end, duration, notes, now, period.id],
            )?;
            recalculate_totals(tx, period.attendance_day_id)?;
            if let Some(session_id) = period.workday_session_id {
                let session_duration = end.unwrap_or(now).seconds_since(start).max(0);
                let session_notes = notes.clone();
                tx.execute(
                    "UPDATE workday_sessions SET start_time = ?1, end_time = ?2, duration_seconds = ?3,
                         notes = ?4, updated_at = ?5 WHERE id = ?6",
                    params![start, end, session_duration, session_notes, now, session_id],
                )?;
            }
            Ok(true)
        }
        "AttendanceBreak" => {
            let Some(brk) = find_break(tx, correction.entity_id)? else {
                return Ok(false);
            };
            let tz = user_zone(tx, brk.user_id)?;
            let mut start = brk.start_time;
            if values_present(&values, "start_time") {
                let Some(parsed) = values
                    .get("start_time")
                    .and_then(Value::as_str)
                    .and_then(|s| parse_corrected_datetime(s, tz))
                else {
                    return Ok(false);
                };
                start = parsed;
            }
            let mut end = brk.end_time;
            if let Some(value) = values.get("end_time") {
                if values_present(&values, "end_time") {
                    let Some(parsed) = value.as_str().and_then(|s| parse_corrected_datetime(s, tz))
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
            recalculate_totals(tx, brk.attendance_day_id)?;
            Ok(true)
        }
        "DailyAttendanceRecord" => {
            let Some(day) = find_day(tx, correction.entity_id)? else {
                return Ok(false);
            };
            let mut status = day.status.clone();
            if let Some(value) = values.get("status").and_then(Value::as_str)
                && ["present", "absent", "partial", "holiday"].contains(&value)
            {
                status = value.to_owned();
            }
            let notes = if values.get("compliance_notes").is_some() {
                string_of(&values, "compliance_notes")
            } else {
                day.compliance_notes.clone()
            };
            tx.execute(
                "UPDATE daily_attendance_records SET status = ?1, compliance_notes = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![status, notes, now, day.id],
            )?;
            Ok(true)
        }
        "AddWorkPeriod" => {
            let Some(day) = find_day(tx, correction.attendance_day_id)? else {
                return Ok(false);
            };
            if !day.work_periods.is_empty() {
                return Ok(false);
            }
            let tz = user_zone(tx, day.user_id)?;
            let Some(start) =
                string_of(&values, "start_time").and_then(|s| parse_corrected_datetime(&s, tz))
            else {
                return Ok(false);
            };
            let end = if values_present(&values, "end_time") {
                let Some(parsed) =
                    string_of(&values, "end_time").and_then(|s| parse_corrected_datetime(&s, tz))
                else {
                    return Ok(false);
                };
                Some(parsed)
            } else {
                None
            };
            let notes = string_of(&values, "notes");
            let duration = end.unwrap_or(now).seconds_since(start).max(0);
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
            recalculate_totals(tx, day.id)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The outcome of reviewing a correction (old `review_correction`).
pub struct ReviewOutcome {
    pub correction: Correction,
    pub applied: bool,
}

/// Old `review_correction`.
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
        let saved = get_correction(tx, correction_id)?;
        tx.log(
            Change::updated("attendance_correction", correction_id, &saved.reason)
                .describe("Rejected attendance correction")
                .before(&correction)
                .after(&saved),
        )?;
        tx.event_for(
            "workday.correction_reviewed",
            json!({"id": saved.id, "user_id": saved.requested_by}),
            &Audience::new().user(saved.requested_by),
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
    let saved = get_correction(tx, correction_id)?;
    tx.log(
        Change::updated("attendance_correction", correction_id, &saved.reason)
            .describe("Approved and applied attendance correction")
            .before(&correction)
            .after(&saved),
    )?;
    tx.event_for(
        "workday.correction_reviewed",
        json!({"id": saved.id, "user_id": saved.requested_by}),
        &Audience::new().user(saved.requested_by),
    )?;
    Ok(ReviewOutcome {
        correction: saved,
        applied: true,
    })
}

fn find_correction(r: &Reader, id: i64) -> Result<Option<Correction>> {
    Ok(r.query_row(
        &format!("SELECT {CORRECTION_COLUMNS} FROM attendance_corrections WHERE id = ?1"),
        [id],
        correction_from_row,
    )
    .optional()?)
}

// ---------------------------------------------------------------------------
// Auto-closed sessions
// ---------------------------------------------------------------------------

/// Old `get_unconfirmed_auto_closed_session`.
pub fn unconfirmed_auto_closed_session(
    r: &Reader,
    user_id: i64,
    lookback_days: i64,
) -> Result<Option<Session>> {
    let now = r.now();
    let cutoff = now.add_seconds(-lookback_days * 86_400);
    Ok(r.query_row(
        &format!(
            "SELECT {SESSION_COLUMNS} FROM workday_sessions
             WHERE user_id = ?1 AND auto_closed = 1 AND auto_close_confirmed_at IS NULL AND start_time >= ?2
             ORDER BY start_time DESC, id DESC LIMIT 1"
        ),
        params![user_id, cutoff],
        |row| session_from_row(row, now),
    )
    .optional()?)
}

/// Old `mirror_workday_session`.
pub fn mirror_workday_session(tx: &Tx, session: &Session) -> Result<()> {
    let work_date = day_of(tx, session.user_id, session.start_time)?;
    let day = get_or_create_day(tx, session.user_id, work_date)?;
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM attendance_work_periods WHERE workday_session_id = ?1 LIMIT 1",
            [session.id],
            |x| x.get(0),
        )
        .optional()?;
    let source = if session.source.trim().is_empty() {
        "manual"
    } else {
        session.source.as_str()
    };
    let now = tx.now();
    match existing {
        Some(id) => {
            tx.execute(
                "UPDATE attendance_work_periods SET start_time = ?1, end_time = ?2, duration_seconds = ?3,
                     auto_closed = ?4, notes = ?5, source = ?6, updated_at = ?7 WHERE id = ?8",
                params![
                    session.start_time,
                    session.end_time,
                    session.duration_seconds,
                    session.auto_closed,
                    session.notes,
                    source,
                    now,
                    id
                ],
            )?;
        }
        None => {
            tx.execute(
                "INSERT INTO attendance_work_periods (attendance_day_id, user_id, start_time, end_time,
                     duration_seconds, source, auto_closed, notes, workday_session_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                params![
                    day.id,
                    session.user_id,
                    session.start_time,
                    session.end_time,
                    session.duration_seconds,
                    source,
                    session.auto_closed,
                    session.notes,
                    session.id,
                    now
                ],
            )?;
        }
    }
    recalculate_totals(tx, day.id)?;
    Ok(())
}

/// Old `resolve_auto_closed_session`.
pub struct ResolveOutcome {
    pub session: Session,
    pub applied: bool,
    pub pending_review: bool,
    pub already_resolved: bool,
    pub message: String,
    pub correction: Option<Correction>,
}

pub fn resolve_auto_closed_session(
    tx: &Tx,
    user_id: i64,
    session_id: i64,
    end_time: Option<Instant>,
    keep: bool,
    reason: Option<String>,
) -> Result<ResolveOutcome> {
    let Some(session) = session_of_user(tx, session_id, user_id)? else {
        return Err(bad("not_found", "Workday session not found"));
    };
    if !session.auto_closed {
        return Err(bad("not_auto_closed", "Session was not auto-closed"));
    }
    if session.auto_close_confirmed_at.is_some() {
        return Ok(ResolveOutcome {
            session,
            applied: false,
            pending_review: false,
            already_resolved: true,
            message: "Auto-closed session already resolved".to_owned(),
            correction: None,
        });
    }
    let now = tx.now();
    let Some(auto_closed_end) = session.end_time else {
        return Err(bad(
            "invalid_session",
            "Auto-closed session has no end time",
        ));
    };
    if keep {
        tx.execute(
            "UPDATE workday_sessions SET auto_close_confirmed_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, session_id],
        )?;
        let saved = session_by_id(tx, session_id)?
            .ok_or_else(|| Error::internal("workday session disappeared"))?;
        tx.log(
            Change::updated(
                "workday_session",
                session_id,
                saved.duration_formatted.clone(),
            )
            .describe("Accepted the recorded leave time")
            .before(&session)
            .after(&saved),
        )?;
        return Ok(ResolveOutcome {
            session: saved,
            applied: true,
            pending_review: false,
            already_resolved: false,
            message: "Recorded time accepted".to_owned(),
            correction: None,
        });
    }
    let Some(end_time) = end_time else {
        return Err(bad("missing_end_time", "Leave time is required"));
    };
    if end_time <= session.start_time {
        return Err(bad(
            "invalid_end_time",
            "Leave time must be after workday start",
        ));
    }
    if end_time > now {
        return Err(bad(
            "invalid_end_time",
            "Leave time cannot be in the future",
        ));
    }
    if end_time > auto_closed_end {
        return Err(bad(
            "invalid_end_time",
            "Leave time cannot be later than the auto-closed end time",
        ));
    }
    let work_date = day_of(tx, user_id, session.start_time)?;
    let period: Option<i64> = tx
        .query_row(
            "SELECT id FROM attendance_work_periods WHERE workday_session_id = ?1 ORDER BY id LIMIT 1",
            [session.id],
            |x| x.get(0),
        )
        .optional()?;
    let entity_id = period.unwrap_or(0);
    let original_values = if entity_id > 0 {
        find_period(tx, entity_id)?
            .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
            .unwrap_or_else(|| json!({"end_time": auto_closed_end}))
    } else {
        json!({"end_time": auto_closed_end})
    };
    let corrected_values = json!({
        "start_time": session.start_time,
        "end_time": end_time,
    });
    let correction_reason = reason
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| "Corrected auto-closed workday leave time".to_owned());
    let day = get_or_create_day(tx, user_id, work_date)?;
    let locked = is_day_locked(tx, user_id, work_date)?;
    if locked {
        let correction = request_correction(
            tx,
            day.id,
            "AttendanceWorkPeriod",
            entity_id,
            corrected_values,
            &correction_reason,
            user_id,
            true,
        )?;
        let audit_note =
            format!("Auto-close correction submitted for review (requested leave: {end_time})");
        let notes = match session.notes.as_deref() {
            Some(old) if !old.is_empty() => format!("{old}\n{audit_note}"),
            _ => audit_note,
        };
        tx.execute(
            "UPDATE workday_sessions SET auto_close_confirmed_at = ?1, notes = ?2, updated_at = ?1 WHERE id = ?3",
            params![now, notes, session_id],
        )?;
        let saved = session_by_id(tx, session_id)?
            .ok_or_else(|| Error::internal("workday session disappeared"))?;
        tx.log(
            Change::updated(
                "workday_session",
                session_id,
                saved.duration_formatted.clone(),
            )
            .describe("Auto-close correction submitted for review")
            .before(&session)
            .after(&saved),
        )?;
        return Ok(ResolveOutcome {
            session: saved,
            applied: false,
            pending_review: true,
            already_resolved: false,
            message: "Correction submitted for admin review".to_owned(),
            correction: Some(correction),
        });
    }
    let duration = end_time.seconds_since(session.start_time).max(0);
    let audit_note = format!("Auto-close corrected by user (leave: {end_time})");
    let notes = match session.notes.as_deref() {
        Some(old) if !old.is_empty() => format!("{old}\n{audit_note}"),
        _ => audit_note,
    };
    tx.execute(
        "UPDATE workday_sessions SET end_time = ?1, duration_seconds = ?2, notes = ?3,
             auto_close_confirmed_at = ?4, updated_at = ?4 WHERE id = ?5",
        params![end_time, duration, notes, now, session_id],
    )?;
    let saved = session_by_id(tx, session_id)?
        .ok_or_else(|| Error::internal("workday session disappeared"))?;
    mirror_workday_session(tx, &saved)?;
    tx.execute(
        "INSERT INTO attendance_corrections (attendance_day_id, entity_type, entity_id, original_values,
             corrected_values, reason, status, requested_by, applied_at, created_at, updated_at)
         VALUES (?1, 'AttendanceWorkPeriod', ?2, ?3, ?4, ?5, 'applied', ?6, ?7, ?7, ?7)",
        params![
            day.id,
            entity_id,
            original_values.to_string(),
            corrected_values.to_string(),
            correction_reason,
            user_id,
            now
        ],
    )?;
    let correction = get_correction(tx, tx.last_insert_rowid())?;
    tx.log(
        Change::updated(
            "workday_session",
            session_id,
            saved.duration_formatted.clone(),
        )
        .describe("Corrected the leave time of an auto-closed workday")
        .before(&session)
        .after(&saved),
    )?;
    Ok(ResolveOutcome {
        session: saved,
        applied: true,
        pending_review: false,
        already_resolved: false,
        message: "Leave time corrected".to_owned(),
        correction: Some(correction),
    })
}

/// Old `auto_close_stale_sessions` (both the attendance periods and the sessions).
pub fn auto_close_stale_sessions(tx: &Tx, max_hours: i64) -> Result<usize> {
    let now = tx.now();
    let max_seconds = max_hours * 3600;
    let cutoff = now.add_seconds(-max_seconds);
    let stale_periods: Vec<(i64, i64, Instant)> = {
        let mut q = tx.prepare(
            "SELECT id, attendance_day_id, start_time FROM attendance_work_periods
             WHERE end_time IS NULL AND start_time < ?1",
        )?;
        let rows = q.query_map([cutoff], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut compliance_closed = 0usize;
    for (id, day_id, start) in stale_periods {
        let end = start.add_seconds(max_seconds);
        tx.execute(
            "UPDATE attendance_work_periods SET end_time = ?1, auto_closed = 1, duration_seconds = ?2,
                 updated_at = ?3 WHERE id = ?4",
            params![end, max_seconds, now, id],
        )?;
        recalculate_totals(tx, day_id)?;
        compliance_closed += 1;
    }
    let stale_sessions: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT id FROM workday_sessions WHERE end_time IS NULL AND start_time < ?1 ORDER BY id",
        )?;
        let rows = q.query_map([cutoff], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut count = 0usize;
    for id in stale_sessions {
        let Some(session) = session_by_id(tx, id)? else {
            continue;
        };
        let end = session.start_time.add_seconds(max_seconds);
        tx.execute(
            "UPDATE workday_sessions SET end_time = ?1, auto_closed = 1, duration_seconds = ?2,
                 updated_at = ?3 WHERE id = ?4",
            params![end, max_seconds, now, id],
        )?;
        let saved =
            session_by_id(tx, id)?.ok_or_else(|| Error::internal("workday session disappeared"))?;
        mirror_workday_session(tx, &saved)?;
        tx.log(
            Change::updated("workday_session", id, saved.duration_formatted.clone())
                .describe("Automatically closed after the maximum shift length")
                .before(&session)
                .after(&saved),
        )?;
        count += 1;
    }
    Ok(count.max(compliance_closed))
}

/// Old `suggested_leave_datetime_local`: end of the start day (the person's end-of-day time), no
/// later than now, as a datetime-local text.
pub fn suggested_leave_datetime_local(
    r: &Reader,
    user_id: i64,
    session: &Session,
) -> Result<String> {
    let tz = user_zone(r, user_id)?;
    let start_day = session.start_time.date_in(tz);
    let eod: String = r
        .person_setting::<String>(user_id, "smart_notify_end_of_day_time")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "17:00".to_owned());
    let (hour, minute) = match eod.split_once(':') {
        Some((h, m)) => (
            h.trim().parse::<u32>().unwrap_or(17),
            m.trim().parse::<u32>().unwrap_or(0),
        ),
        None => (17, 0),
    };
    let (hour, minute) = if hour > 23 || minute > 59 {
        (17, 0)
    } else {
        (hour, minute)
    };
    let time =
        chrono::NaiveTime::from_hms_opt(hour, minute, 0).ok_or_else(|| Error::internal("time"))?;
    let mut leave = Instant::from_local(start_day, time, tz)?;
    if leave <= session.start_time {
        leave = session.start_time.add_seconds(3600);
    }
    let now = r.now();
    if leave > now {
        leave = now;
    }
    Ok(leave.local(tz).format("%Y-%m-%dT%H:%M").to_string())
}

/// Old `is_overnight_open_session`: an active session that started on an earlier local day.
pub fn is_overnight_open_session(r: &Reader, user_id: i64, session: &Session) -> Result<bool> {
    let today = now_day(r, user_id)?;
    Ok(day_of(r, user_id, session.start_time)? < today)
}

/// Old `has_workday_started_today`: an active work period, or any period of that day.
pub fn has_workday_started_today(r: &Reader, user_id: i64, work_date: Date) -> Result<bool> {
    if active_period(r, user_id)?.is_some() {
        return Ok(true);
    }
    let count: i64 = r.query_row(
        "SELECT count(*) FROM attendance_work_periods p
         JOIN daily_attendance_records d ON d.id = p.attendance_day_id
         WHERE d.user_id = ?1 AND d.work_date = ?2",
        params![user_id, work_date],
        |x| x.get(0),
    )?;
    Ok(count > 0)
}

/// Old `has_unconfirmed_auto_closed_workday`.
pub fn has_unconfirmed_auto_closed_workday(
    r: &Reader,
    user_id: i64,
    lookback_days: i64,
) -> Result<bool> {
    Ok(unconfirmed_auto_closed_session(r, user_id, lookback_days)?.is_some())
}

/// Old `has_overnight_open_workday`: an active session or period that started before `today`.
pub fn has_overnight_open_workday(r: &Reader, user_id: i64, today: Date) -> Result<bool> {
    if let Some(session) = active_session(r, user_id)?
        && day_of(r, user_id, session.start_time)? < today
    {
        return Ok(true);
    }
    if let Some(period) = active_period(r, user_id)?
        && day_of(r, user_id, period.start_time)? < today
    {
        return Ok(true);
    }
    Ok(false)
}

// ---------------------------------------------------------------------------
// Time-off attendance (FIXLIST 118): timeoff asks through events; the attendance
// tables belong to this area. One public function applies every request.

/// What timeoff asks of the attendance days.
#[derive(Debug, Clone, Copy)]
pub enum TimeOffAttendance {
    /// One approved request marks each of its days absent.
    Request(i64),
    /// A cancelled request gives its absent days back.
    Remove(i64),
    /// Every approved request, of one person or of all.
    AllApproved(Option<i64>),
    /// Enabled company holidays in a date range mark those days holiday.
    Holidays { start: Date, end: Date },
}

/// Applies an attendance change asked for by timeoff. Safe to run twice.
pub fn apply_time_off_attendance(tx: &Tx, work: TimeOffAttendance) -> Result<usize> {
    match work {
        TimeOffAttendance::Request(id) => sync_request_attendance(tx, id),
        TimeOffAttendance::Remove(id) => remove_request_attendance(tx, id),
        TimeOffAttendance::AllApproved(user_id) => {
            let ids: Vec<i64> = if let Some(uid) = user_id {
                let mut q = tx.prepare(
                    "SELECT id FROM time_off_requests WHERE status = 'approved' AND user_id = ?1 ORDER BY id",
                )?;
                q.query_map([uid], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            } else {
                let mut q = tx.prepare(
                    "SELECT id FROM time_off_requests WHERE status = 'approved' ORDER BY id",
                )?;
                q.query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            };
            let mut total = 0usize;
            for id in ids {
                total += sync_request_attendance(tx, id)?;
            }
            Ok(total)
        }
        TimeOffAttendance::Holidays { start, end } => sync_holiday_attendance(tx, start, end),
    }
}

fn sync_request_attendance(tx: &Tx, request_id: i64) -> Result<usize> {
    type Found = (i64, Date, Date, i64, String);
    let found: Option<Found> = tx
        .query_row(
            "SELECT user_id, start_date, end_date, leave_type_id, status FROM time_off_requests WHERE id = ?1",
            [request_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((user_id, start, end, leave_type_id, status)) = found else {
        return Ok(0);
    };
    if status != "approved" {
        return Ok(0);
    }
    let now = tx.now();
    let mut count = 0usize;
    let span = end.days_since(start).max(0);
    for i in 0..=span {
        let day = start.add_days(i);
        tx.execute(
            "INSERT INTO daily_attendance_records
                 (user_id, work_date, status, time_off_request_id, leave_type_id, created_at, updated_at)
             VALUES (?1, ?2, 'absent', ?3, ?4, ?5, ?5)
             ON CONFLICT(user_id, work_date) DO UPDATE SET
                 status = 'absent', time_off_request_id = excluded.time_off_request_id,
                 leave_type_id = excluded.leave_type_id, updated_at = excluded.updated_at",
            params![user_id, day, request_id, leave_type_id, now],
        )?;
        count += 1;
    }
    Ok(count)
}

fn remove_request_attendance(tx: &Tx, request_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM daily_attendance_records WHERE time_off_request_id = ?1 AND status = 'absent'",
        [request_id],
    )?)
}

fn sync_holiday_attendance(tx: &Tx, start: Date, end: Date) -> Result<usize> {
    let holidays: Vec<(String, Date, Date)> = {
        let mut q = tx.prepare(
            "SELECT name, start_date, end_date FROM company_holidays
             WHERE enabled = 1 AND end_date >= ?1 AND start_date <= ?2 ORDER BY start_date, id",
        )?;
        let rows = q.query_map(params![start, end], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let users: Vec<i64> = {
        let mut q =
            tx.prepare("SELECT id FROM users WHERE is_active = 1 AND portal_only = 0 ORDER BY id")?;
        let rows = q.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let now = tx.now();
    let mut count = 0usize;
    for (name, holiday_start, holiday_end) in holidays {
        let first = if holiday_start < start {
            start
        } else {
            holiday_start
        };
        let last = if holiday_end > end { end } else { holiday_end };
        let span = last.days_since(first).max(0);
        for i in 0..=span {
            let day = first.add_days(i);
            for user_id in &users {
                let current: Option<String> = tx
                    .query_row(
                        "SELECT status FROM daily_attendance_records WHERE user_id = ?1 AND work_date = ?2",
                        params![user_id, day],
                        |row| row.get(0),
                    )
                    .optional()?;
                match current.as_deref() {
                    Some("absent") => continue,
                    Some(_) => {
                        tx.execute(
                            "UPDATE daily_attendance_records
                             SET status = 'holiday', compliance_notes = ?1, updated_at = ?2
                             WHERE user_id = ?3 AND work_date = ?4",
                            params![name, now, user_id, day],
                        )?;
                        count += 1;
                    }
                    None => {
                        tx.execute(
                            "INSERT INTO daily_attendance_records
                                 (user_id, work_date, status, compliance_notes, created_at, updated_at)
                             VALUES (?1, ?2, 'holiday', ?3, ?4, ?4)",
                            params![user_id, day, name, now],
                        )?;
                        count += 1;
                    }
                }
            }
        }
    }
    Ok(count)
}

/// Listener of an approved or cancelled time-off request: keeps the attendance days in step.
pub(crate) async fn on_time_off_request_changed(app: App, event: Event) -> Result<()> {
    let Some(id) = event.payload.get("id").and_then(Value::as_i64) else {
        return Ok(());
    };
    let work = if event.name == "time_off.request.approved" {
        TimeOffAttendance::Request(id)
    } else if event.name == "time_off.request.cancelled" {
        TimeOffAttendance::Remove(id)
    } else {
        return Ok(());
    };
    app.write(move |tx| apply_time_off_attendance(tx, work).map(|_| ()))
        .await
}
