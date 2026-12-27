//! Reading and writing `leave_types`, `time_off_requests` and `company_holidays`.

use std::collections::HashSet;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::json;
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, list,
};

use crate::holidays;
use crate::rules::{self, BalanceParts, Entitlement, TimeOffRequestStatus, UsedRequest};

#[derive(Debug, Clone, Serialize, TS)]
pub struct LeaveType {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub is_paid: bool,
    pub annual_allowance_hours: Option<Dec4>,
    pub accrual_hours_per_month: Option<Dec4>,
    pub enabled: bool,
    pub carryover_max_hours: Option<Dec4>,
    pub carryover_expiry: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeOffRequest {
    pub id: i64,
    pub user_id: i64,
    pub user_name: Option<String>,
    pub leave_type_id: i64,
    pub leave_type: Option<String>,
    pub start_date: Date,
    pub end_date: Date,
    pub start_half_day: bool,
    pub end_half_day: bool,
    pub requested_hours: Option<Dec4>,
    pub status: TimeOffRequestStatus,
    pub requested_comment: Option<String>,
    pub review_comment: Option<String>,
    pub submitted_at: Option<Instant>,
    pub reviewed_at: Option<Instant>,
    pub reviewed_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CompanyHoliday {
    pub id: i64,
    pub name: String,
    pub start_date: Date,
    pub end_date: Date,
    pub region: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Balance {
    pub leave_type_id: i64,
    pub leave_type_code: String,
    pub leave_type_name: String,
    pub allowance_hours: Option<Dec4>,
    pub used_hours: Dec4,
    pub remaining_hours: Option<Dec4>,
    pub accrued_hours: Option<Dec4>,
    pub carried_over_hours: Dec4,
}

/// One day of a calendar view (the shape of the old `calendar_overlay`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct CalendarItem {
    pub id: String,
    pub title: String,
    pub start: Instant,
    pub end: Instant,
    #[serde(rename = "allDay")]
    #[ts(rename = "allDay")]
    pub all_day: bool,
    pub color: String,
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub r#type: String,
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

pub const HOLIDAY_COLOR: &str = "#9333ea";
pub const TIME_OFF_COLOR: &str = "#ec4899";
pub const TIME_OFF_PENDING_COLOR: &str = "#f472b6";

// ----------------------------------------------------------------- leave types

const LEAVE_TYPE_COLUMNS: &str =
    "id, name, code, is_paid, annual_allowance_hours, accrual_hours_per_month,
    enabled, carryover_max_hours, carryover_expiry, created_at, updated_at";

fn read_leave_type(row: &Row) -> rusqlite::Result<LeaveType> {
    Ok(LeaveType {
        id: row.get(0)?,
        name: row.get(1)?,
        code: row.get(2)?,
        is_paid: row.get(3)?,
        annual_allowance_hours: row.get(4)?,
        accrual_hours_per_month: row.get(5)?,
        enabled: row.get(6)?,
        carryover_max_hours: row.get(7)?,
        carryover_expiry: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

/// The leave types, by name, as the old `list_leave_types`.
pub fn list_leave_types(r: &Reader, enabled_only: bool) -> Result<Vec<LeaveType>> {
    let sql = if enabled_only {
        format!(
            "SELECT {LEAVE_TYPE_COLUMNS} FROM leave_types WHERE enabled = 1 ORDER BY name ASC, id ASC"
        )
    } else {
        format!("SELECT {LEAVE_TYPE_COLUMNS} FROM leave_types ORDER BY name ASC, id ASC")
    };
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map([], read_leave_type)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn find_leave_type(r: &Reader, id: i64) -> Result<Option<LeaveType>> {
    Ok(r.query_row(
        &format!("SELECT {LEAVE_TYPE_COLUMNS} FROM leave_types WHERE id = ?1"),
        [id],
        read_leave_type,
    )
    .optional()?)
}

pub fn get_leave_type(r: &Reader, id: i64) -> Result<LeaveType> {
    find_leave_type(r, id)?.ok_or_else(|| Error::invalid("Leave type not found"))
}

/// The leave type with the code `overtime` that is on (old `get_overtime_leave_type`).
pub fn get_overtime_leave_type(r: &Reader) -> Result<Option<LeaveType>> {
    Ok(r.query_row(
        &format!("SELECT {LEAVE_TYPE_COLUMNS} FROM leave_types WHERE code = 'overtime' AND enabled = 1 LIMIT 1"),
        [],
        read_leave_type,
    )
    .optional()?)
}

/// What a leave type holds when it is made or changed.
#[derive(Debug, Clone)]
pub struct LeaveTypeValues {
    pub name: String,
    pub code: String,
    pub is_paid: bool,
    pub annual_allowance_hours: Option<Dec4>,
    pub accrual_hours_per_month: Option<Dec4>,
    pub enabled: bool,
    pub carryover_max_hours: Option<Dec4>,
    pub carryover_expiry: Option<String>,
}

fn clean_text(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn check_leave_type(
    r: &Reader,
    v: &LeaveTypeValues,
    except_id: Option<i64>,
) -> Result<(String, String)> {
    let name = v.name.trim().to_owned();
    let code = v.code.trim().to_ascii_lowercase();
    if name.is_empty() {
        return Err(Error::field("name", "name and code are required"));
    }
    if code.is_empty() {
        return Err(Error::field("code", "name and code are required"));
    }
    for (field, value) in [
        ("annual_allowance_hours", v.annual_allowance_hours),
        ("accrual_hours_per_month", v.accrual_hours_per_month),
        ("carryover_max_hours", v.carryover_max_hours),
    ] {
        if value.is_some_and(|x| x.is_negative()) {
            return Err(Error::field(field, "Enter zero or a positive number."));
        }
    }
    if let Some(expiry) = v.carryover_expiry.as_deref() {
        rules::parse_expiry(expiry)?;
    }
    let taken: Option<i64> = r
        .query_row(
            "SELECT id FROM leave_types WHERE code = ?1 AND id <> ?2 LIMIT 1",
            params![code, except_id.unwrap_or(0)],
            |row| row.get(0),
        )
        .optional()?;
    if taken.is_some() {
        return Err(Error::field(
            "code",
            "A leave type with this code already exists.",
        ));
    }
    Ok((name, code))
}

pub fn create_leave_type(tx: &Tx, v: LeaveTypeValues) -> Result<LeaveType> {
    let (name, code) = check_leave_type(tx, &v, None)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO leave_types (name, code, is_paid, annual_allowance_hours, accrual_hours_per_month,
             enabled, carryover_max_hours, carryover_expiry, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            name,
            code,
            v.is_paid,
            v.annual_allowance_hours,
            v.accrual_hours_per_month,
            v.enabled,
            v.carryover_max_hours,
            clean_text(v.carryover_expiry),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let created = get_leave_type(tx, id)?;
    tx.log(Change::created("leave_type", id, &created.name).after(&created))?;
    tx.event(
        "time_off.leave_type.created",
        json!({"id": id, "code": created.code}),
    )?;
    Ok(created)
}

pub fn update_leave_type(tx: &Tx, id: i64, v: LeaveTypeValues) -> Result<LeaveType> {
    let old = find_leave_type(tx, id)?;
    let Some(old) = old else {
        return Err(Error::not_found("Leave type not found"));
    };
    let (name, code) = check_leave_type(tx, &v, Some(id))?;
    tx.execute(
        "UPDATE leave_types SET name = ?1, code = ?2, is_paid = ?3, annual_allowance_hours = ?4,
             accrual_hours_per_month = ?5, enabled = ?6, carryover_max_hours = ?7, carryover_expiry = ?8,
             updated_at = ?9 WHERE id = ?10",
        params![
            name,
            code,
            v.is_paid,
            v.annual_allowance_hours,
            v.accrual_hours_per_month,
            v.enabled,
            v.carryover_max_hours,
            clean_text(v.carryover_expiry),
            tx.now(),
            id
        ],
    )?;
    let after = get_leave_type(tx, id)?;
    tx.log(
        Change::updated("leave_type", id, &after.name)
            .before(&old)
            .after(&after),
    )?;
    tx.event("time_off.leave_type.updated", json!({"id": id}))?;
    Ok(after)
}

/// Old `delete_leave_type`: fails while a time-off request uses it.
pub fn delete_leave_type(tx: &Tx, id: i64) -> Result<()> {
    let old = get_leave_type(tx, id)?;
    let used: i64 = tx.query_row(
        "SELECT count(*) FROM time_off_requests WHERE leave_type_id = ?1",
        [id],
        |row| row.get(0),
    )?;
    if used > 0 {
        return Err(Error::invalid(
            "Cannot delete leave type that has time-off requests",
        ));
    }
    tx.execute("DELETE FROM leave_types WHERE id = ?1", [id])?;
    tx.log(Change::deleted("leave_type", id, &old.name).before(&old))?;
    tx.event("time_off.leave_type.deleted", json!({"id": id}))?;
    Ok(())
}

// ----------------------------------------------------------------- requests

const REQUEST_SELECT: &str = "t.id, t.user_id, coalesce(nullif(trim(u.full_name), ''), u.username) AS user_name,
    t.leave_type_id, lt.name AS leave_type_name, t.start_date, t.end_date, t.start_half_day, t.end_half_day,
    t.requested_hours, t.status, t.requested_comment, t.review_comment, t.submitted_at, t.reviewed_at,
    t.reviewed_by, t.created_at, t.updated_at";
const REQUEST_FROM: &str = "time_off_requests t LEFT JOIN leave_types lt ON lt.id = t.leave_type_id
     LEFT JOIN users u ON u.id = t.user_id";

fn read_request(row: &Row) -> rusqlite::Result<TimeOffRequest> {
    Ok(TimeOffRequest {
        id: row.get(0)?,
        user_id: row.get(1)?,
        user_name: row.get(2)?,
        leave_type_id: row.get(3)?,
        leave_type: row.get(4)?,
        start_date: row.get(5)?,
        end_date: row.get(6)?,
        start_half_day: row.get(7)?,
        end_half_day: row.get(8)?,
        requested_hours: row.get(9)?,
        status: row.get(10)?,
        requested_comment: row.get(11)?,
        review_comment: row.get(12)?,
        submitted_at: row.get(13)?,
        reviewed_at: row.get(14)?,
        reviewed_by: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

pub fn find_request(r: &Reader, id: i64) -> Result<Option<TimeOffRequest>> {
    Ok(r.query_row(
        &format!("SELECT {REQUEST_SELECT} FROM {REQUEST_FROM} WHERE t.id = ?1"),
        [id],
        read_request,
    )
    .optional()?)
}

pub fn get_request(r: &Reader, id: i64) -> Result<TimeOffRequest> {
    find_request(r, id)?.ok_or_else(|| Error::not_found("Time-off request not found"))
}

/// An admin, or a person in `timesheet_policies.approver_user_ids` (old `_is_api_approver`).
pub fn can_approve(r: &Reader, user: &User) -> Result<bool> {
    if user.is_admin {
        return Ok(true);
    }
    let raw: Option<Option<String>> = r
        .query_row(
            "SELECT approver_user_ids FROM timesheet_policies ORDER BY id ASC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(Some(text)) = raw else {
        return Ok(false);
    };
    Ok(text
        .split(',')
        .filter_map(|part| part.trim().parse::<i64>().ok())
        .any(|id| id == user.id))
}

#[derive(Debug, Clone, Default)]
pub struct RequestFilter {
    pub status: Option<TimeOffRequestStatus>,
    pub user_id: Option<i64>,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
}

/// One page of requests. A person who may not approve sees only their own.
pub fn page_requests(
    r: &Reader,
    user: &User,
    filter: &RequestFilter,
    query: &ListQuery,
) -> Result<Page<TimeOffRequest>> {
    const SPEC: ListSpec = ListSpec {
        select: REQUEST_SELECT,
        from: REQUEST_FROM,
        sort: &[
            ("start_date", "t.start_date"),
            ("end_date", "t.end_date"),
            ("status", "t.status"),
            ("leave_type", "lt.name"),
            ("user_name", "u.username"),
            ("created_at", "t.created_at"),
            ("updated_at", "t.updated_at"),
        ],
        default_sort: "-start_date",
        search: &[
            "lt.name",
            "u.username",
            "coalesce(u.full_name, '')",
            "t.requested_comment",
        ],
        ..ListSpec::DEFAULT
    };
    let approver = can_approve(r, user)?;
    let mut f = Filter::new();
    if !approver {
        f.bind("t.user_id = ?", user.id);
    } else if let Some(uid) = filter.user_id {
        f.bind("t.user_id = ?", uid);
    }
    if let Some(status) = filter.status {
        f.bind("t.status = ?", status.as_str().to_owned());
    }
    if let Some(start) = filter.start_date {
        f.bind("t.end_date >= ?", start.to_string());
    }
    if let Some(end) = filter.end_date {
        f.bind("t.start_date <= ?", end.to_string());
    }
    list(r, user, &SPEC, query, f, read_request)
}

/// The daily working hours of a person (`users.standard_hours_per_day`), 8 when unset.
pub fn user_daily_hours(r: &Reader, user_id: i64) -> Result<Dec4> {
    let raw: Option<i64> = r
        .query_row(
            "SELECT standard_hours_per_day FROM users WHERE id = ?1",
            [user_id],
            |row| row.get(0),
        )
        .optional()?;
    let hours = raw
        .map(Dec4::from_raw)
        .unwrap_or_else(|| Dec4::from_raw(80_000));
    if hours > Dec4::ZERO {
        Ok(hours)
    } else {
        Ok(Dec4::from_raw(80_000))
    }
}

/// The days of the company holidays that fall inside [start, end].
fn holiday_days(r: &Reader, start: Date, end: Date) -> Result<HashSet<Date>> {
    let mut days = HashSet::new();
    let mut q = r.prepare(
        "SELECT start_date, end_date FROM company_holidays
         WHERE enabled = 1 AND end_date >= ?1 AND start_date <= ?2",
    )?;
    let rows = q.query_map(params![start, end], |row| {
        Ok((row.get::<_, Date>(0)?, row.get::<_, Date>(1)?))
    })?;
    for row in rows {
        let (from, to) = row?;
        let first = if from < start { start } else { from };
        let last = if to > end { end } else { to };
        let span = last.days_since(first);
        for i in 0..=span.max(0) {
            days.insert(first.add_days(i));
        }
    }
    Ok(days)
}

/// Overtime of the year to date (old `get_overtime_ytd`).
pub fn overtime_ytd(r: &Reader, user_id: i64, today: Date) -> Result<Dec4> {
    type SettingsRow = (i64, bool, String, Option<i64>, i64);
    let settings: Option<SettingsRow> = r
        .query_row(
            "SELECT standard_hours_per_day, overtime_include_weekends, overtime_calculation_mode,
                    standard_hours_per_week, week_start_day
             FROM users WHERE id = ?1",
            [user_id],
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
    let (daily_raw, include_weekends, mode, weekly_raw, week_start_day) =
        settings.unwrap_or((80_000, true, "daily".to_owned(), None, 1));
    let standard_daily = if daily_raw > 0 {
        Dec4::from_raw(daily_raw)
    } else {
        Dec4::from_int(8)?
    };
    let standard_weekly = weekly_raw.map(Dec4::from_raw).filter(|w| *w > Dec4::ZERO);
    let start = Date::new(today.year(), 1, 1)?;
    let mut days: Vec<(Date, Dec4)> = Vec::new();
    let mut q = r.prepare(
        "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2 AND work_date <= ?3
         GROUP BY work_date ORDER BY work_date",
    )?;
    let rows = q.query_map(params![user_id, start, today], |row| {
        Ok((row.get::<_, Date>(0)?, row.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (day, seconds) = row?;
        days.push((day, Dec4::hours_from_seconds(seconds)?));
    }
    let overtime = rules::overtime_hours(
        &rules::OvertimeSettings {
            standard_daily,
            standard_weekly,
            mode,
            include_weekends,
            week_start_day,
        },
        &days,
        start,
        today,
    )?;
    Ok(overtime)
}

pub struct NewRequest {
    pub leave_type_id: i64,
    pub start_date: Date,
    pub end_date: Date,
    pub requested_hours: Option<Dec4>,
    pub comment: Option<String>,
    pub submit: bool,
    pub start_half_day: bool,
    pub end_half_day: bool,
}

pub fn create_request(tx: &Tx, user: &User, new: NewRequest) -> Result<TimeOffRequest> {
    let Some(leave_type) = find_leave_type(tx, new.leave_type_id)? else {
        return Err(Error::invalid("Invalid leave type"));
    };
    if !leave_type.enabled {
        return Err(Error::invalid("Invalid leave type"));
    }
    if new.end_date < new.start_date {
        return Err(Error::invalid("end_date must be after start_date"));
    }
    if new.requested_hours.is_some_and(|h| h.is_negative()) {
        return Err(Error::field(
            "requested_hours",
            "Enter zero or a positive number.",
        ));
    }
    let hours = match new.requested_hours {
        Some(h) => Some(h),
        None => {
            let daily = user_daily_hours(tx, user.id)?;
            let holidays = holiday_days(tx, new.start_date, new.end_date)?;
            Some(rules::request_hours(
                new.start_date,
                new.end_date,
                new.start_half_day,
                new.end_half_day,
                daily,
                &holidays,
            )?)
        }
    };
    if leave_type.code == "overtime"
        && let Some(requested) = hours
        && requested > Dec4::ZERO
    {
        let today = tx.today_for(user)?;
        let ytd = overtime_ytd(tx, user.id, today)?;
        if requested > ytd {
            return Err(Error::invalid(format!(
                "Requested hours ({}) exceed your accumulated overtime (YTD: {}h). Please request at most {} hours.",
                requested.format(2)?,
                ytd.format(2)?,
                ytd.format(2)?
            )));
        }
    }
    let status = if new.submit {
        TimeOffRequestStatus::Submitted
    } else {
        TimeOffRequestStatus::Draft
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, start_half_day,
             end_half_day, requested_hours, status, requested_comment, submitted_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            user.id,
            leave_type.id,
            new.start_date,
            new.end_date,
            new.start_half_day,
            new.end_half_day,
            hours,
            status,
            clean_text(new.comment),
            new.submit.then_some(now),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let created = get_request(tx, id)?;
    tx.log(
        Change::created(
            "time_off_request",
            id,
            format!("{} {} - {}", leave_type.name, new.start_date, new.end_date),
        )
        .after(&created),
    )?;
    tx.event_for(
        "time_off.request.created",
        json!({"id": id, "user_id": user.id, "status": status.as_str()}),
        &Audience::new()
            .user(user.id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(created)
}

pub fn review_request(
    tx: &Tx,
    reviewer: &User,
    request_id: i64,
    approve: bool,
    comment: Option<String>,
) -> Result<TimeOffRequest> {
    let old = match find_request(tx, request_id)? {
        Some(r) => r,
        None => return Err(Error::invalid("Request not found")),
    };
    if !matches!(
        old.status,
        TimeOffRequestStatus::Submitted | TimeOffRequestStatus::Draft
    ) {
        return Err(Error::invalid("Request has already been processed"));
    }
    let status = if approve {
        TimeOffRequestStatus::Approved
    } else {
        TimeOffRequestStatus::Rejected
    };
    let now = tx.now();
    let comment = clean_text(comment);
    tx.execute(
        "UPDATE time_off_requests SET status = ?1, reviewed_at = ?2, reviewed_by = ?3, review_comment = ?4,
             updated_at = ?2 WHERE id = ?5",
        params![status, now, reviewer.id, comment, request_id],
    )?;
    let after = get_request(tx, request_id)?;
    let label = format!(
        "{} {} - {}",
        after
            .leave_type
            .clone()
            .unwrap_or_else(|| after.leave_type_id.to_string()),
        after.start_date,
        after.end_date
    );
    tx.log(
        Change::updated("time_off_request", request_id, &label)
            .before(&old)
            .after(&after),
    )?;
    let event = if approve {
        "time_off.request.approved"
    } else {
        "time_off.request.rejected"
    };
    tx.event_for(
        event,
        json!({"id": request_id, "user_id": after.user_id, "reviewer_id": reviewer.id}),
        &Audience::new()
            .user(after.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(after)
}

/// Cancels a request: the owner while it waits (draft or submitted), or an approver an approved
/// one. An approved request stops holding days and its attendance days are removed.
pub fn cancel_request(tx: &Tx, actor: &User, request_id: i64) -> Result<TimeOffRequest> {
    let approver = can_approve(tx, actor)?;
    let Some(old) = find_request(tx, request_id)? else {
        return Err(Error::not_found("Time-off request not found"));
    };
    let own = old.user_id == actor.id;
    if !own && !approver {
        return Err(Error::not_found("Time-off request not found"));
    }
    let waiting = matches!(
        old.status,
        TimeOffRequestStatus::Draft | TimeOffRequestStatus::Submitted
    );
    let allowed = if old.status == TimeOffRequestStatus::Approved {
        approver
    } else {
        waiting && (own || approver)
    };
    if !allowed {
        return Err(if old.status == TimeOffRequestStatus::Approved {
            Error::forbidden()
        } else {
            Error::invalid("This request cannot be cancelled")
        });
    }
    let now = tx.now();
    tx.execute(
        "UPDATE time_off_requests SET status = 'cancelled', updated_at = ?1 WHERE id = ?2",
        params![now, request_id],
    )?;
    let after = get_request(tx, request_id)?;
    let label = format!(
        "{} {} - {}",
        after
            .leave_type
            .clone()
            .unwrap_or_else(|| after.leave_type_id.to_string()),
        after.start_date,
        after.end_date
    );
    tx.log(
        Change::updated("time_off_request", request_id, &label)
            .describe("Cancelled the request")
            .before(&old)
            .after(&after),
    )?;
    tx.event_for(
        "time_off.request.cancelled",
        json!({"id": request_id, "user_id": after.user_id, "actor_id": actor.id}),
        &Audience::new()
            .user(after.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(after)
}

/// Old `delete_leave_request`: only draft, submitted or cancelled; owner or approver.
pub fn delete_request(tx: &Tx, actor: &User, request_id: i64) -> Result<()> {
    let approver = can_approve(tx, actor)?;
    let Some(old) = find_request(tx, request_id)? else {
        return Err(Error::not_found("Time-off request not found"));
    };
    if old.user_id != actor.id && !approver {
        return Err(Error::not_found("Time-off request not found"));
    }
    if !matches!(
        old.status,
        TimeOffRequestStatus::Draft
            | TimeOffRequestStatus::Submitted
            | TimeOffRequestStatus::Cancelled
    ) {
        return Err(Error::invalid(
            "Only draft, submitted, or cancelled requests can be deleted",
        ));
    }
    tx.execute("DELETE FROM time_off_requests WHERE id = ?1", [request_id])?;
    let label = format!(
        "{} {} - {}",
        old.leave_type
            .clone()
            .unwrap_or_else(|| old.leave_type_id.to_string()),
        old.start_date,
        old.end_date
    );
    tx.log(Change::deleted("time_off_request", request_id, &label).before(&old))?;
    tx.event_for(
        "time_off.request.deleted",
        json!({"id": request_id, "user_id": old.user_id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(())
}

// ----------------------------------------------------------------- balances

fn balance_parts(ent: &Entitlement, requests: &[UsedRequest], as_of: Date) -> Result<BalanceParts> {
    rules::balance(ent, requests, as_of)
}

/// A request that crosses a year boundary charges each year its own workdays' share of the
/// hours, so that the days in January count in January's year.
fn split_request_hours(
    start: Date,
    end: Date,
    start_half: bool,
    end_half: bool,
    hours: Dec4,
    holidays: &HashSet<Date>,
) -> Result<Vec<(Date, Dec4)>> {
    if start.year() == end.year() {
        return Ok(vec![(start, hours)]);
    }
    let total_halves = rules::request_halves(start, end, start_half, end_half, holidays);
    if total_halves <= 0 {
        return Ok(vec![(start, hours)]);
    }
    let mut portions: Vec<(Date, i64)> = Vec::new();
    for year in start.year()..=end.year() {
        let year_start = Date::new(year, 1, 1)?;
        let year_end = Date::new(year, 12, 31)?;
        let portion_start = if year_start < start {
            start
        } else {
            year_start
        };
        let portion_end = if year_end > end { end } else { year_end };
        let halves = rules::request_halves(
            portion_start,
            portion_end,
            start_half && portion_start == start,
            end_half && portion_end == end,
            holidays,
        );
        if halves > 0 {
            portions.push((portion_start, halves));
        }
    }
    let mut out: Vec<(Date, Dec4)> = Vec::new();
    let mut assigned = Dec4::ZERO;
    let count = portions.len();
    for (index, (portion_start, halves)) in portions.into_iter().enumerate() {
        let portion_hours = if index + 1 == count {
            hours.sub(assigned)?
        } else {
            let share = hours
                .mul_round(Dec4::from_int(halves)?, 4)?
                .div_to(Dec4::from_int(total_halves)?, 2)?;
            assigned = assigned.add(share)?;
            share
        };
        out.push((portion_start, portion_hours));
    }
    Ok(out)
}

/// The leave balance of a person on a date (old `get_leave_balance`, with accrual and carry-over).
pub fn balances(r: &Reader, user_id: i64, as_of: Date) -> Result<Vec<Balance>> {
    let types = list_leave_types(r, true)?;
    let year = as_of.year();
    let from = Date::new(year - 1, 1, 1)?;
    let mut q = r.prepare(
        "SELECT leave_type_id, start_date, end_date, start_half_day, end_half_day, requested_hours
         FROM time_off_requests
         WHERE user_id = ?1 AND status = 'approved' AND requested_hours IS NOT NULL
           AND start_date >= ?2 AND start_date <= ?3",
    )?;
    let rows = q.query_map(params![user_id, from, as_of], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, Date>(1)?,
            row.get::<_, Date>(2)?,
            row.get::<_, bool>(3)?,
            row.get::<_, bool>(4)?,
            row.get::<_, Dec4>(5)?,
        ))
    })?;
    let mut by_type: std::collections::HashMap<i64, Vec<UsedRequest>> =
        std::collections::HashMap::new();
    for row in rows {
        let (leave_type_id, start_date, end_date, start_half, end_half, requested_hours) = row?;
        let holidays = holiday_days(r, start_date, end_date)?;
        for (portion_start, portion_hours) in split_request_hours(
            start_date,
            end_date,
            start_half,
            end_half,
            requested_hours,
            &holidays,
        )? {
            by_type.entry(leave_type_id).or_default().push(UsedRequest {
                start_date: portion_start,
                requested_hours: portion_hours,
            });
        }
    }
    let mut out = Vec::new();
    for lt in types {
        // Hours do not carry over from a year before the leave type existed.
        let created_year = lt.created_at.date_in(r.office_zone()?).year();
        let carryover_max_hours = if created_year < year {
            lt.carryover_max_hours
        } else {
            None
        };
        let ent = Entitlement {
            annual_allowance_hours: lt.annual_allowance_hours,
            accrual_hours_per_month: lt.accrual_hours_per_month,
            carryover_max_hours,
            carryover_expiry: lt.carryover_expiry.clone(),
        };
        let requests = by_type.get(&lt.id).map(Vec::as_slice).unwrap_or(&[]);
        let parts = balance_parts(&ent, requests, as_of)?;
        out.push(Balance {
            leave_type_id: lt.id,
            leave_type_code: lt.code,
            leave_type_name: lt.name,
            allowance_hours: parts.allowance_hours,
            used_hours: parts.used_hours,
            remaining_hours: parts.remaining_hours,
            accrued_hours: parts.accrued_hours,
            carried_over_hours: parts.carried_over_hours,
        });
    }
    Ok(out)
}

// ----------------------------------------------------------------- holidays

const HOLIDAY_COLUMNS: &str = "h.id, h.name, h.start_date, h.end_date, h.region, h.enabled";

fn read_holiday(row: &Row) -> rusqlite::Result<CompanyHoliday> {
    Ok(CompanyHoliday {
        id: row.get(0)?,
        name: row.get(1)?,
        start_date: row.get(2)?,
        end_date: row.get(3)?,
        region: row.get(4)?,
        enabled: row.get(5)?,
    })
}

/// One page of company holidays, date filters included (old `list_holidays_api`).
pub fn page_holidays(
    r: &Reader,
    user: &User,
    start_date: Option<Date>,
    end_date: Option<Date>,
    query: &ListQuery,
) -> Result<Page<CompanyHoliday>> {
    const SPEC: ListSpec = ListSpec {
        select: HOLIDAY_COLUMNS,
        from: "company_holidays h",
        sort: &[
            ("start_date", "h.start_date"),
            ("end_date", "h.end_date"),
            ("name", "h.name"),
        ],
        default_sort: "start_date",
        search: &["h.name", "h.region"],
        ..ListSpec::DEFAULT
    };
    let mut f = Filter::new();
    if let Some(start) = start_date {
        f.bind("h.end_date >= ?", start.to_string());
    }
    if let Some(end) = end_date {
        f.bind("h.start_date <= ?", end.to_string());
    }
    list(r, user, &SPEC, query, f, read_holiday)
}

/// All enabled holidays that overlap [start, end], by start date.
pub fn holidays_between(r: &Reader, start: Date, end: Date) -> Result<Vec<CompanyHoliday>> {
    let mut q = r.prepare(&format!(
        "SELECT {HOLIDAY_COLUMNS} FROM company_holidays h
         WHERE h.enabled = 1 AND h.end_date >= ?1 AND h.start_date <= ?2
         ORDER BY h.start_date ASC, h.id ASC"
    ))?;
    let rows = q.query_map(params![start, end], read_holiday)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn find_holiday(r: &Reader, id: i64) -> Result<Option<CompanyHoliday>> {
    Ok(r.query_row(
        &format!("SELECT {HOLIDAY_COLUMNS} FROM company_holidays h WHERE h.id = ?1"),
        [id],
        read_holiday,
    )
    .optional()?)
}

pub fn get_holiday(r: &Reader, id: i64) -> Result<CompanyHoliday> {
    find_holiday(r, id)?.ok_or_else(|| Error::invalid("Holiday not found"))
}

pub struct NewHoliday {
    pub name: String,
    pub start_date: Date,
    pub end_date: Date,
    pub region: Option<String>,
    pub enabled: bool,
}

pub fn create_holiday(tx: &Tx, new: NewHoliday) -> Result<CompanyHoliday> {
    let name = new.name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::field(
            "name",
            "name, start_date and end_date are required",
        ));
    }
    if new.end_date < new.start_date {
        return Err(Error::field(
            "end_date",
            "The end date is before the start date.",
        ));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO company_holidays (name, start_date, end_date, region, enabled, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![
            name,
            new.start_date,
            new.end_date,
            clean_text(new.region),
            new.enabled,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let created = find_holiday(tx, id)?.ok_or_else(|| Error::internal("holiday not saved"))?;
    tx.log(Change::created("company_holiday", id, &created.name).after(&created))?;
    tx.event("time_off.holiday.created", json!({"id": id}))?;
    Ok(created)
}

pub fn delete_holiday(tx: &Tx, id: i64) -> Result<()> {
    let old = get_holiday(tx, id)?;
    tx.execute("DELETE FROM company_holidays WHERE id = ?1", [id])?;
    tx.log(Change::deleted("company_holiday", id, &old.name).before(&old))?;
    tx.event("time_off.holiday.deleted", json!({"id": id}))?;
    Ok(())
}

/// Adds the holidays of a country (and region) into `company_holidays`, skipping days that are there.
/// Returns (created, skipped, created rows).
pub fn import_holidays(
    tx: &Tx,
    country: &str,
    region: Option<&str>,
    start: Date,
    end: Date,
) -> Result<(usize, usize, Vec<CompanyHoliday>)> {
    let found = holidays::occurrences(country, region, start, end)?;
    let country_code = country.trim().to_ascii_uppercase();
    let now = tx.now();
    let mut created = Vec::new();
    let mut skipped = 0usize;
    for item in found {
        let stored_region = match item.region.as_deref() {
            Some(r) => format!("{country_code}-{r}"),
            None => country_code.clone(),
        };
        let exists: i64 = tx.query_row(
            "SELECT count(*) FROM company_holidays
             WHERE name = ?1 AND start_date = ?2 AND end_date = ?2 AND coalesce(region, '') = ?3",
            params![item.name, item.date, stored_region],
            |row| row.get(0),
        )?;
        if exists > 0 {
            skipped += 1;
            continue;
        }
        tx.execute(
            "INSERT INTO company_holidays (name, start_date, end_date, region, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?2, ?3, 1, ?4, ?4)",
            params![item.name, item.date, stored_region, now],
        )?;
        let id = tx.last_insert_rowid();
        let holiday = find_holiday(tx, id)?.ok_or_else(|| Error::internal("holiday not saved"))?;
        tx.log(
            Change::created("company_holiday", id, &holiday.name)
                .describe(format!("Imported holiday {}", holiday.name))
                .after(&holiday),
        )?;
        created.push(holiday);
    }
    tx.event(
        "time_off.holidays.imported",
        json!({"country": country_code, "region": region, "created": created.len(), "skipped": skipped}),
    )?;
    Ok((created.len(), skipped, created))
}

// ----------------------------------------------------------------- checks and overlays

/// A company holiday day (old `is_holiday`).
pub fn is_holiday(r: &Reader, day: Date) -> Result<bool> {
    let found: i64 = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM company_holidays WHERE enabled = 1 AND start_date <= ?1 AND end_date >= ?1)",
        [day],
        |row| row.get(0),
    )?;
    Ok(found != 0)
}

/// Mon-Fri, not a company holiday and not an approved day off for this person
/// (old `is_expected_work_day`).
pub fn is_expected_work_day(r: &Reader, user_id: i64, day: Date) -> Result<bool> {
    if day.is_weekend() || is_holiday(r, day)? {
        return Ok(false);
    }
    let off: i64 = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM time_off_requests
         WHERE user_id = ?1 AND status = 'approved' AND start_date <= ?2 AND end_date >= ?2)",
        params![user_id, day],
        |row| row.get(0),
    )?;
    Ok(off == 0)
}

fn day_bounds(day: Date) -> (Instant, Instant) {
    let start = Instant::parse(&format!("{day}T00:00:00Z")).unwrap_or_else(|_| Instant::now());
    let end = start.add_seconds(86_400);
    (start, end)
}

enum RangeExtra<'a> {
    Holiday {
        region: &'a Option<String>,
    },
    TimeOff {
        status: TimeOffRequestStatus,
        leave_type: &'a str,
    },
}

fn range_items(
    item_id: i64,
    name: &str,
    start: Date,
    end: Date,
    item_type: &str,
    color: &str,
    extra: RangeExtra<'_>,
) -> Vec<CalendarItem> {
    let mut items = Vec::new();
    let span = end.days_since(start);
    for i in 0..=span.max(0) {
        let day = start.add_days(i);
        let (day_start, day_end) = day_bounds(day);
        let (holiday_id, region, request_id, status, leave_type) = match &extra {
            RangeExtra::Holiday { region } => (Some(item_id), (*region).clone(), None, None, None),
            RangeExtra::TimeOff { status, leave_type } => (
                None,
                None,
                Some(item_id),
                Some(status.as_str().to_owned()),
                Some((*leave_type).to_owned()),
            ),
        };
        items.push(CalendarItem {
            id: format!("{item_type}_{item_id}_{day}"),
            title: name.to_owned(),
            start: day_start,
            end: day_end,
            all_day: true,
            color: color.to_owned(),
            r#type: item_type.to_owned(),
            item_type: item_type.to_owned(),
            holiday_id,
            region,
            request_id,
            status,
            leave_type,
        });
    }
    items
}

/// Holidays as all-day calendar items, per day (old `get_holidays_for_calendar`).
pub fn get_holidays_for_calendar(r: &Reader, start: Date, end: Date) -> Result<Vec<CalendarItem>> {
    let rows = holidays_between(r, start, end)?;
    let mut items = Vec::new();
    for h in rows {
        let span_start = if h.start_date < start {
            start
        } else {
            h.start_date
        };
        let span_end = if h.end_date > end { end } else { h.end_date };
        items.extend(range_items(
            h.id,
            &h.name,
            span_start,
            span_end,
            "holiday",
            HOLIDAY_COLOR,
            RangeExtra::Holiday { region: &h.region },
        ));
    }
    Ok(items)
}

/// A person's time off as all-day calendar items (approved, submitted and draft),
/// per day (old `get_time_off_for_calendar`).
pub fn get_time_off_for_calendar(
    r: &Reader,
    user_id: i64,
    start: Date,
    end: Date,
) -> Result<Vec<CalendarItem>> {
    let mut q = r.prepare(
        "SELECT t.id, t.status, coalesce(lt.name, 'Time off'), t.start_date, t.end_date
         FROM time_off_requests t LEFT JOIN leave_types lt ON lt.id = t.leave_type_id
         WHERE t.user_id = ?1 AND t.end_date >= ?2 AND t.start_date <= ?3
           AND t.status IN ('approved', 'submitted', 'draft')
         ORDER BY t.id ASC",
    )?;
    let rows = q.query_map(params![user_id, start, end], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, TimeOffRequestStatus>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Date>(3)?,
            row.get::<_, Date>(4)?,
        ))
    })?;
    let mut items = Vec::new();
    for row in rows {
        let (id, status, leave_name, req_start, req_end) = row?;
        let approved = status == TimeOffRequestStatus::Approved;
        let title = if approved {
            leave_name.clone()
        } else {
            format!("{leave_name} ({status})")
        };
        let color = if approved {
            TIME_OFF_COLOR
        } else {
            TIME_OFF_PENDING_COLOR
        };
        let span_start = if req_start < start { start } else { req_start };
        let span_end = if req_end > end { end } else { req_end };
        items.extend(range_items(
            id,
            &title,
            span_start,
            span_end,
            "time_off",
            color,
            RangeExtra::TimeOff {
                status,
                leave_type: leave_name.as_str(),
            },
        ));
    }
    Ok(items)
}

/// The default leave time for datetime-local inputs (old `suggested_leave_datetime_local`).
/// The session starts at `session_start`; the time is the end-of-day preference of the person,
/// at least one hour after the start and never in the future.
pub fn suggested_leave_datetime_local(
    r: &Reader,
    user_id: i64,
    session_start: Instant,
) -> Result<String> {
    let user = User::load(r, user_id)?.ok_or_else(|| Error::not_found("User not found"))?;
    let tz = r.zone_of(&user)?;
    let pref: Option<String> = r
        .query_row(
            "SELECT smart_notify_end_of_day_time FROM users WHERE id = ?1",
            [user_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let (hour, minute) = parse_clock(pref.as_deref()).unwrap_or((17, 0));
    let start_local = session_start.local(tz);
    let start_day = start_local.date();
    let mut leave = start_day
        .and_hms_opt(hour, minute, 0)
        .unwrap_or(start_local);
    if leave <= start_local {
        leave = session_start.add_seconds(3600).local(tz);
    }
    let now_local = r.now().local(tz);
    if leave > now_local {
        leave = now_local;
    }
    Ok(leave.format("%Y-%m-%dT%H:%M").to_string())
}

fn parse_clock(text: Option<&str>) -> Option<(u32, u32)> {
    let text = text?.trim();
    let mut parts = text.split(':');
    let hour: u32 = parts.next()?.trim().parse().ok()?;
    let minute: u32 = parts.next().unwrap_or("0").trim().parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}
