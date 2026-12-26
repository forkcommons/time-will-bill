//! Working time limits and violations (old `WorkingTimeLimitService` and
//! `app/models/working_time_violation.py`).

use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Audience, Change, Date, Dec4, Error, Reader, Result, Tx};

use crate::model::{VIOLATION_SELECT, Violation, violation_from_row};
use crate::store;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub daily: Dec4,
    pub weekly: Dec4,
    pub enabled: bool,
}

/// Old `get_limits_for_user`.
pub fn limits_for_user(r: &Reader, user_id: i64) -> Result<Limits> {
    let enabled: bool = r.setting("hour_limits_enabled").unwrap_or(true);
    let office_daily: Dec4 = r
        .setting("daily_hour_limit")
        .unwrap_or(Dec4::from_raw(100_000));
    let office_weekly: Dec4 = r
        .setting("weekly_hour_limit")
        .unwrap_or(Dec4::from_raw(480_000));
    let (daily, weekly): (Option<Dec4>, Option<Dec4>) = r
        .query_row(
            "SELECT daily_hour_limit_override, weekly_hour_limit_override FROM users WHERE id = ?1",
            [user_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?
        .unwrap_or((None, None));
    Ok(Limits {
        daily: daily.unwrap_or(office_daily),
        weekly: weekly.unwrap_or(office_weekly),
        enabled,
    })
}

fn entries_seconds(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<i64> {
    let (from, _) = store::day_bounds(r, user_id, start)?;
    let (_, to) = store::day_bounds(r, user_id, end)?;
    let seconds: i64 = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND start_time >= ?2 AND start_time < ?3",
        params![user_id, from, to],
        |x| x.get(0),
    )?;
    Ok(seconds)
}

/// Old `get_worked_hours_for_day`: the workday hours, else the time entries of the day.
pub fn worked_hours_for_day(r: &Reader, user_id: i64, day: Date) -> Result<Dec4> {
    let hours = store::get_total_hours(r, user_id, day, day)?;
    if hours > Dec4::ZERO {
        return Ok(hours);
    }
    Dec4::hours_from_seconds(entries_seconds(r, user_id, day, day)?)?.round_to(2)
}

/// Old `get_worked_hours_for_week`: the workday hours, else the time entries of the week.
pub fn worked_hours_for_week(
    r: &Reader,
    user_id: i64,
    week_start: Date,
    week_end: Date,
) -> Result<Dec4> {
    let hours = store::get_total_hours(r, user_id, week_start, week_end)?;
    if hours > Dec4::ZERO {
        return Ok(hours);
    }
    Dec4::hours_from_seconds(entries_seconds(r, user_id, week_start, week_end)?)?.round_to(2)
}

pub fn get_violation(r: &Reader, id: i64) -> Result<Option<Violation>> {
    Ok(r.query_row(
        &format!("{VIOLATION_SELECT} WHERE v.id = ?1"),
        [id],
        violation_from_row,
    )
    .optional()?)
}

pub fn violation_of_user(r: &Reader, id: i64, user_id: i64) -> Result<Option<Violation>> {
    Ok(r.query_row(
        &format!("{VIOLATION_SELECT} WHERE v.id = ?1 AND v.user_id = ?2"),
        params![id, user_id],
        violation_from_row,
    )
    .optional()?)
}

fn over_by(actual: Dec4, limit: Dec4) -> Result<Dec4> {
    let over = actual.sub(limit)?;
    if over <= Dec4::ZERO {
        Ok(Dec4::ZERO)
    } else {
        over.round_to(2)
    }
}

/// Old `get_or_create_violation`.
pub fn get_or_create_violation(
    tx: &Tx,
    user_id: i64,
    period_type: &str,
    period_start: Date,
    period_end: Date,
    limit_hours: Dec4,
    actual_hours: Dec4,
) -> Result<Violation> {
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM working_time_violations
             WHERE user_id = ?1 AND period_type = ?2 AND period_start = ?3",
            params![user_id, period_type, period_start],
            |x| x.get(0),
        )
        .optional()?;
    let now = tx.now();
    if let Some(id) = existing {
        tx.execute(
            "UPDATE working_time_violations SET actual_hours = ?1, hours_over = ?2, limit_hours = ?3,
                 updated_at = ?4 WHERE id = ?5",
            params![actual_hours, over_by(actual_hours, limit_hours)?, limit_hours, now, id],
        )?;
        return get_violation(tx, id)?.ok_or_else(|| Error::internal("violation disappeared"));
    }
    tx.execute(
        "INSERT INTO working_time_violations (user_id, period_type, period_start, period_end,
             limit_hours, actual_hours, hours_over, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8, ?8)",
        params![
            user_id,
            period_type,
            period_start,
            period_end,
            limit_hours,
            actual_hours,
            over_by(actual_hours, limit_hours)?,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let violation =
        get_violation(tx, id)?.ok_or_else(|| Error::internal("violation was not saved"))?;
    let name = format!("{period_type} {period_start}");
    tx.log(Change::created("working_time_violation", id, name).after(&violation))?;
    tx.event_for(
        "working_time_violation.created",
        serde_json::json!({"id": id, "user_id": user_id}),
        &Audience::new().user(user_id),
    )?;
    Ok(violation)
}

/// Old `check_user_limits`: creates or updates the daily and weekly violations of a person and
/// returns those that still need a mail.
pub fn check_user_limits(tx: &Tx, user_id: i64) -> Result<Vec<Violation>> {
    let limits = limits_for_user(tx, user_id)?;
    if !limits.enabled {
        return Ok(Vec::new());
    }
    let today = store::now_day(tx, user_id)?;
    let week_start_day: i64 = tx
        .query_row(
            "SELECT week_start_day FROM users WHERE id = ?1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?
        .unwrap_or(1);
    let week_start = today.week_start(week_start_day);
    let mut need_email = Vec::new();
    let day_hours = worked_hours_for_day(tx, user_id, today)?;
    if day_hours > limits.daily {
        let v =
            get_or_create_violation(tx, user_id, "daily", today, today, limits.daily, day_hours)?;
        if v.notified_at.is_none() {
            need_email.push(v);
        }
    }
    let week_hours = worked_hours_for_week(tx, user_id, week_start, today)?;
    if week_hours > limits.weekly {
        let v = get_or_create_violation(
            tx,
            user_id,
            "weekly",
            week_start,
            today,
            limits.weekly,
            week_hours,
        )?;
        if v.notified_at.is_none() {
            need_email.push(v);
        }
    }
    Ok(need_email)
}

/// Old `submit_justification`.
pub fn submit_justification(
    tx: &Tx,
    violation_id: i64,
    user_id: i64,
    justification: &str,
) -> Result<Violation> {
    let Some(old) = violation_of_user(tx, violation_id, user_id)? else {
        return Err(Error::not_found("Violation not found"));
    };
    let justification = justification.trim();
    if justification.is_empty() {
        return Err(Error::field("justification", "Justification is required"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE working_time_violations SET justification = ?1, justification_submitted_at = ?2,
             status = 'submitted', updated_at = ?2 WHERE id = ?3",
        params![justification, now, violation_id],
    )?;
    let saved =
        get_violation(tx, violation_id)?.ok_or_else(|| Error::internal("violation disappeared"))?;
    tx.log(
        Change::updated(
            "working_time_violation",
            violation_id,
            format!("{} {}", saved.period_type, saved.period_start),
        )
        .describe("Submitted a justification")
        .before(&old)
        .after(&saved),
    )?;
    tx.event_for(
        "working_time_violation.updated",
        serde_json::json!({"id": saved.id, "user_id": saved.user_id}),
        &Audience::new().user(saved.user_id),
    )?;
    Ok(saved)
}

/// Old `acknowledge_violation`.
pub fn acknowledge_violation(tx: &Tx, violation_id: i64, admin_user_id: i64) -> Result<Violation> {
    let old =
        get_violation(tx, violation_id)?.ok_or_else(|| Error::not_found("Violation not found"))?;
    let now = tx.now();
    tx.execute(
        "UPDATE working_time_violations SET status = 'acknowledged', acknowledged_by_user_id = ?1,
             acknowledged_at = ?2, updated_at = ?2 WHERE id = ?3",
        params![admin_user_id, now, violation_id],
    )?;
    let saved =
        get_violation(tx, violation_id)?.ok_or_else(|| Error::internal("violation disappeared"))?;
    tx.log(
        Change::updated(
            "working_time_violation",
            violation_id,
            format!("{} {}", saved.period_type, saved.period_start),
        )
        .describe("Acknowledged a working time violation")
        .before(&old)
        .after(&saved),
    )?;
    tx.event_for(
        "working_time_violation.updated",
        serde_json::json!({"id": saved.id, "user_id": saved.user_id}),
        &Audience::new().user(saved.user_id),
    )?;
    Ok(saved)
}

/// Old `get_pending_violations_for_user`: pending and submitted, newest first.
pub fn pending_violations_for_user(r: &Reader, user_id: i64) -> Result<Vec<Violation>> {
    let mut q = r.prepare(&format!(
        "{VIOLATION_SELECT} WHERE v.user_id = ?1 AND v.status IN ('pending', 'submitted')
         ORDER BY v.created_at DESC, v.id DESC"
    ))?;
    let rows = q.query_map([user_id], violation_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Old `get_violations_needing_justification`: pending only, newest first.
pub fn violations_needing_justification(r: &Reader, user_id: i64) -> Result<Vec<Violation>> {
    let mut q = r.prepare(&format!(
        "{VIOLATION_SELECT} WHERE v.user_id = ?1 AND v.status = 'pending'
         ORDER BY v.created_at DESC, v.id DESC"
    ))?;
    let rows = q.query_map([user_id], violation_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Old `admin_working_time_list`: default `submitted`, `all` gives every status.
pub fn list_for_admin(
    r: &Reader,
    status_filter: Option<&str>,
    limit: i64,
) -> Result<Vec<Violation>> {
    let filter = status_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("submitted");
    if filter == "all" {
        let mut q = r.prepare(&format!(
            "{VIOLATION_SELECT} ORDER BY v.created_at DESC, v.id DESC LIMIT ?1"
        ))?;
        let rows = q.query_map([limit], violation_from_row)?;
        return Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?);
    }
    let mut q = r.prepare(&format!(
        "{VIOLATION_SELECT} WHERE v.status = ?1 ORDER BY v.created_at DESC, v.id DESC LIMIT ?2"
    ))?;
    let rows = q.query_map(params![filter, limit], violation_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
