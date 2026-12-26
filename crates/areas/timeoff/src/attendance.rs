//! Attendance sync for approved time off and company holidays (old `AttendanceComplianceService`).
//!
//! The records live in `daily_attendance_records`, which belongs to the `belgium` area. That crate
//! is still empty, so this module writes the table with SQL as a stand-in; see SHARED in the report.

use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Date, Result, Tx};

/// Approved request -> each day of the request is `absent` (old `sync_time_off_request`).
pub fn sync_time_off_request(tx: &Tx, request_id: i64) -> Result<usize> {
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

/// Removes the `absent` days that an approved request made, when the request is cancelled.
pub fn remove_time_off_attendance(tx: &Tx, request_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM daily_attendance_records WHERE time_off_request_id = ?1 AND status = 'absent'",
        [request_id],
    )?)
}

/// Every approved request, for one person or for all (old `sync_all_approved_time_off`).
pub fn sync_all_approved_time_off(tx: &Tx, user_id: Option<i64>) -> Result<usize> {
    let ids: Vec<i64> = if let Some(uid) = user_id {
        let mut q = tx.prepare(
            "SELECT id FROM time_off_requests WHERE status = 'approved' AND user_id = ?1 ORDER BY id",
        )?;
        q.query_map([uid], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?
    } else {
        let mut q =
            tx.prepare("SELECT id FROM time_off_requests WHERE status = 'approved' ORDER BY id")?;
        q.query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut total = 0usize;
    for id in ids {
        total += sync_time_off_request(tx, id)?;
    }
    Ok(total)
}

/// Enabled holidays in a range -> `holiday` days for active, non-portal people
/// (old `sync_company_holidays`). An `absent` day is left as it is.
pub fn sync_company_holidays(tx: &Tx, start: Date, end: Date) -> Result<usize> {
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
