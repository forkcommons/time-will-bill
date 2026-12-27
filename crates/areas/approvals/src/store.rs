//! Reading and writing the tables of this area: `timesheet_policies`, `timesheet_periods`,
//! `time_entry_approvals` and the read of `approval_policies`. Time entries, users and projects are
//! read with SQL; their areas write them.

use serde::Serialize;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{Connection, OptionalExtension, Row, params};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, list,
};

use crate::rules::{self, ApprovalStatus, PeriodStatus, PolicyFacts};

/// A 400 with the error code of the old service (`not_found`, `invalid_status`, `unauthorized`,
/// `already_pending`, `no_approvers`), because the old doors gave 400 for these failures.
pub(crate) fn bad(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(StatusCode::BAD_REQUEST, code, message)
}

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

// ---------------------------------------------------------------------------
// Timesheet policy
// ---------------------------------------------------------------------------

/// The lock and approval policy of timesheets (old TimesheetPolicy.to_dict).
#[derive(Debug, Clone, Serialize, TS)]
pub struct TimesheetPolicy {
    pub id: i64,
    pub default_period_type: String,
    pub auto_lock_days: Option<i64>,
    pub approver_user_ids: Vec<i64>,
    pub enable_multi_level_approval: bool,
    pub require_rejection_comment: bool,
    pub enable_admin_override: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const POLICY_COLUMNS: &str = "id, default_period_type, auto_lock_days, approver_user_ids,
    enable_multi_level_approval, require_rejection_comment, enable_admin_override, created_at, updated_at";

fn read_policy(row: &Row) -> twb_core::rusqlite::Result<TimesheetPolicy> {
    let stored: Option<String> = row.get(3)?;
    Ok(TimesheetPolicy {
        id: row.get(0)?,
        default_period_type: row.get(1)?,
        auto_lock_days: row.get(2)?,
        approver_user_ids: rules::parse_id_list(stored.as_deref()),
        enable_multi_level_approval: row.get(4)?,
        require_rejection_comment: row.get(5)?,
        enable_admin_override: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

/// The first policy by id, if there is one.
pub fn find_default_policy(c: &Connection) -> Result<Option<TimesheetPolicy>> {
    Ok(c.query_row(
        &format!("SELECT {POLICY_COLUMNS} FROM timesheet_policies ORDER BY id ASC LIMIT 1"),
        [],
        read_policy,
    )
    .optional()?)
}

/// The first policy by id; made with the defaults of the old program when there is none.
pub fn get_or_create_default_policy(tx: &Tx) -> Result<TimesheetPolicy> {
    if let Some(policy) = find_default_policy(tx)? {
        return Ok(policy);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO timesheet_policies (default_period_type, auto_lock_days, approver_user_ids,
             enable_multi_level_approval, require_rejection_comment, enable_admin_override, created_at, updated_at)
         VALUES ('weekly', NULL, NULL, 0, 1, 1, ?1, ?1)",
        [now],
    )?;
    find_default_policy(tx)?
        .ok_or_else(|| Error::internal("the default timesheet policy was not saved"))
}

/// What a policy change sets. `None`: stays as it is.
#[derive(Debug, Default)]
pub struct PolicyChange {
    pub default_period_type: Option<String>,
    /// `Some(None)` removes the number of days.
    pub auto_lock_days: Option<Option<i64>>,
    /// `Some(vec)` sets the list; an empty list removes all approvers.
    pub approver_user_ids: Option<Vec<i64>>,
    pub enable_multi_level_approval: Option<bool>,
    pub require_rejection_comment: Option<bool>,
    pub enable_admin_override: Option<bool>,
}

pub fn update_policy(tx: &Tx, change: PolicyChange) -> Result<TimesheetPolicy> {
    let old = get_or_create_default_policy(tx)?;
    let next = TimesheetPolicy {
        default_period_type: change
            .default_period_type
            .unwrap_or_else(|| old.default_period_type.clone()),
        auto_lock_days: change.auto_lock_days.unwrap_or(old.auto_lock_days),
        approver_user_ids: change
            .approver_user_ids
            .unwrap_or_else(|| old.approver_user_ids.clone()),
        enable_multi_level_approval: change
            .enable_multi_level_approval
            .unwrap_or(old.enable_multi_level_approval),
        require_rejection_comment: change
            .require_rejection_comment
            .unwrap_or(old.require_rejection_comment),
        enable_admin_override: change
            .enable_admin_override
            .unwrap_or(old.enable_admin_override),
        updated_at: tx.now(),
        ..old
    };
    tx.execute(
        "UPDATE timesheet_policies SET default_period_type = ?1, auto_lock_days = ?2, approver_user_ids = ?3,
             enable_multi_level_approval = ?4, require_rejection_comment = ?5, enable_admin_override = ?6,
             updated_at = ?7 WHERE id = ?8",
        params![
            next.default_period_type,
            next.auto_lock_days,
            rules::join_id_list(&next.approver_user_ids),
            next.enable_multi_level_approval,
            next.require_rejection_comment,
            next.enable_admin_override,
            next.updated_at,
            old.id
        ],
    )?;
    let saved = find_default_policy(tx)?
        .ok_or_else(|| Error::internal("the timesheet policy was not saved"))?;
    tx.log(
        Change::updated("timesheet_policy", saved.id, "Timesheet policy")
            .before(&old)
            .after(&saved),
    )?;
    Ok(saved)
}

/// An admin, or a person in the approver list of the policy (old `_can_approve`).
pub fn is_approver(c: &Connection, user: &User) -> Result<bool> {
    if user.is_admin {
        return Ok(true);
    }
    Ok(find_default_policy(c)?.is_some_and(|policy| policy.approver_user_ids.contains(&user.id)))
}

// ---------------------------------------------------------------------------
// Timesheet periods
// ---------------------------------------------------------------------------

/// One timesheet period (old TimesheetPeriod.to_dict).
#[derive(Debug, Clone, Serialize, TS)]
pub struct TimesheetPeriod {
    pub id: i64,
    pub user_id: i64,
    pub period_type: String,
    pub period_start: Date,
    pub period_end: Date,
    pub status: PeriodStatus,
    pub is_locked: bool,
    pub submitted_at: Option<Instant>,
    pub submitted_by: Option<i64>,
    pub approved_at: Option<Instant>,
    pub approved_by: Option<i64>,
    pub secondary_approved_at: Option<Instant>,
    pub secondary_approved_by: Option<i64>,
    pub rejected_at: Option<Instant>,
    pub rejected_by: Option<i64>,
    pub rejection_reason: Option<String>,
    pub closed_at: Option<Instant>,
    pub closed_by: Option<i64>,
    pub close_reason: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    /// The user name of `user_id`, for the screens.
    pub username: Option<String>,
}

const PERIOD_COLUMNS: &str =
    "p.id, p.user_id, p.period_type, p.period_start, p.period_end, p.status,
    p.submitted_at, p.submitted_by, p.approved_at, p.approved_by,
    p.secondary_approved_at, p.secondary_approved_by,
    p.rejected_at, p.rejected_by, p.rejection_reason,
    p.closed_at, p.closed_by, p.close_reason,
    p.created_at, p.updated_at, u.username";

fn read_period(row: &Row) -> twb_core::rusqlite::Result<TimesheetPeriod> {
    let status: PeriodStatus = row.get(5)?;
    Ok(TimesheetPeriod {
        id: row.get(0)?,
        user_id: row.get(1)?,
        period_type: row.get(2)?,
        period_start: row.get(3)?,
        period_end: row.get(4)?,
        status,
        is_locked: rules::period_is_locked(status),
        submitted_at: row.get(6)?,
        submitted_by: row.get(7)?,
        approved_at: row.get(8)?,
        approved_by: row.get(9)?,
        secondary_approved_at: row.get(10)?,
        secondary_approved_by: row.get(11)?,
        rejected_at: row.get(12)?,
        rejected_by: row.get(13)?,
        rejection_reason: row.get(14)?,
        closed_at: row.get(15)?,
        closed_by: row.get(16)?,
        close_reason: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
        username: row.get(20)?,
    })
}

fn load_period(c: &Connection, id: i64) -> Result<Option<TimesheetPeriod>> {
    Ok(c.query_row(
        &format!(
            "SELECT {PERIOD_COLUMNS} FROM timesheet_periods p LEFT JOIN users u ON u.id = p.user_id WHERE p.id = ?1"
        ),
        [id],
        read_period,
    )
    .optional()?)
}

fn period_or_error(c: &Connection, id: i64) -> Result<TimesheetPeriod> {
    load_period(c, id)?.ok_or_else(|| bad("not_found", "Timesheet period not found"))
}

fn period_label(period: &TimesheetPeriod) -> String {
    format!(
        "Timesheet period {} - {}",
        period.period_start, period.period_end
    )
}

fn period_log_value(period: &TimesheetPeriod) -> twb_core::serde_json::Value {
    twb_core::serde_json::json!({
        "id": period.id,
        "user_id": period.user_id,
        "period_type": period.period_type,
        "period_start": period.period_start,
        "period_end": period.period_end,
        "status": period.status.as_str(),
        "submitted_at": period.submitted_at,
        "submitted_by": period.submitted_by,
        "approved_at": period.approved_at,
        "approved_by": period.approved_by,
        "secondary_approved_at": period.secondary_approved_at,
        "secondary_approved_by": period.secondary_approved_by,
        "rejected_at": period.rejected_at,
        "rejected_by": period.rejected_by,
        "rejection_reason": period.rejection_reason,
        "closed_at": period.closed_at,
        "closed_by": period.closed_by,
        "close_reason": period.close_reason,
    })
}

fn log_period(
    tx: &Tx,
    action: &'static str,
    period: &TimesheetPeriod,
    old: Option<&TimesheetPeriod>,
) -> Result<()> {
    let mut change = Change::new(action, "timesheet_period", period.id, period_label(period));
    if let Some(old) = old {
        change = change.before(&period_log_value(old));
    }
    change = change.after(&period_log_value(period));
    tx.log(change)
}

fn announce(
    tx: &Tx,
    name: &str,
    period: &TimesheetPeriod,
    extra: twb_core::serde_json::Value,
) -> Result<()> {
    let mut payload = twb_core::serde_json::json!({
        "id": period.id,
        "user_id": period.user_id,
        "period_start": period.period_start,
        "period_end": period.period_end,
    });
    if let (Some(payload), Some(extra)) = (payload.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            payload.insert(key.clone(), value.clone());
        }
    }
    tx.event_for(
        name,
        payload,
        &Audience::new()
            .user(period.user_id)
            .or_can("view_all_time_entries"),
    )
}

/// The periods of a person or of everybody, newest week first.
pub fn page_periods(
    r: &Reader,
    user: &User,
    which: &PeriodFilter,
    query: &ListQuery,
) -> Result<Page<TimesheetPeriod>> {
    const SPEC: ListSpec = ListSpec {
        select: PERIOD_COLUMNS,
        from: "timesheet_periods p LEFT JOIN users u ON u.id = p.user_id",
        sort: &[
            ("period_start", "p.period_start"),
            ("period_end", "p.period_end"),
            ("status", "p.status"),
            ("user_id", "p.user_id"),
            ("id", "p.id"),
        ],
        default_sort: "-period_start",
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    if !user.is_admin {
        filter.bind("p.user_id = ?", user.id);
    } else if let Some(user_id) = which.user_id {
        filter.bind("p.user_id = ?", user_id);
    }
    if let Some(status) = which.status {
        filter.bind("p.status = ?", status.as_str().to_owned());
    }
    if let Some(start) = which.start_date {
        filter.bind("p.period_end >= ?", start.to_string());
    }
    if let Some(end) = which.end_date {
        filter.bind("p.period_start <= ?", end.to_string());
    }
    list(r, user, &SPEC, query, filter, read_period)
}

/// The filters of the old `/api/v1/timesheet-periods` door.
#[derive(Debug, Default, Clone, Copy)]
pub struct PeriodFilter {
    pub user_id: Option<i64>,
    pub status: Option<PeriodStatus>,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
}

/// Old `get_or_create_period_for_date`: the week that holds `reference`, made as a draft if missing.
pub fn get_or_create_period_for_date(
    tx: &Tx,
    user_id: i64,
    reference: Date,
    period_type: &str,
) -> Result<TimesheetPeriod> {
    let (start, end) = rules::period_range(reference);
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM timesheet_periods WHERE user_id = ?1 AND period_type = ?2 AND period_start = ?3 AND period_end = ?4 LIMIT 1",
            params![user_id, period_type, start, end],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return period_or_error(tx, id);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO timesheet_periods (user_id, period_type, period_start, period_end, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'draft', ?5, ?5)",
        params![user_id, period_type, start, end, now],
    )?;
    let period = period_or_error(tx, tx.last_insert_rowid())?;
    log_period(tx, "created", &period, None)?;
    announce(
        tx,
        "timesheet_period.created",
        &period,
        twb_core::serde_json::json!({}),
    )?;
    Ok(period)
}

fn has_open_timer(c: &Connection, user_id: i64, period: &TimesheetPeriod) -> Result<bool> {
    let found: Option<i64> = c
        .query_row(
            "SELECT id FROM time_entries WHERE user_id = ?1 AND end_time IS NULL AND work_date BETWEEN ?2 AND ?3 LIMIT 1",
            params![user_id, period.period_start, period.period_end],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Old `submit_period`.
pub fn submit_period(tx: &Tx, period_id: i64, actor_id: i64) -> Result<TimesheetPeriod> {
    let old = period_or_error(tx, period_id)?;
    if old.user_id != actor_id {
        return Err(bad("unauthorized", "You can only submit your own period"));
    }
    if old.status == PeriodStatus::Closed {
        return Err(bad("invalid_status", "Closed period cannot be submitted"));
    }
    if has_open_timer(tx, old.user_id, &old)? {
        return Err(bad(
            "invalid_status",
            "Stop active timers in this period before submitting",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE timesheet_periods SET status = 'submitted', submitted_at = ?1, submitted_by = ?2, updated_at = ?1 WHERE id = ?3",
        params![now, actor_id, period_id],
    )?;
    let period = period_or_error(tx, period_id)?;
    log_period(tx, "updated", &period, Some(&old))?;
    announce(
        tx,
        "timesheet_period.submitted",
        &period,
        twb_core::serde_json::json!({}),
    )?;
    Ok(period)
}

/// The result of an approval: the period and whether a second approver must still sign.
#[derive(Debug, Clone)]
pub struct ApprovedPeriod {
    pub period: TimesheetPeriod,
    pub pending_secondary: bool,
    pub message: String,
}

/// Old `approve_period`, with the primary and secondary approvers of the policy.
pub fn approve_period(
    tx: &Tx,
    period_id: i64,
    approver_id: i64,
    comment: Option<&str>,
) -> Result<ApprovedPeriod> {
    let old = period_or_error(tx, period_id)?;
    if !matches!(old.status, PeriodStatus::Submitted | PeriodStatus::Rejected) {
        return Err(bad(
            "invalid_status",
            "Only submitted/rejected periods can be approved",
        ));
    }
    let policy = find_default_policy(tx)?;
    let approvers = policy
        .as_ref()
        .map(|p| p.approver_user_ids.clone())
        .unwrap_or_default();
    let multi_level = policy.as_ref().is_some_and(|p| {
        rules::is_multi_level(p.enable_multi_level_approval, &p.approver_user_ids)
    });
    let comment = clean(comment.map(str::to_owned));
    let now = tx.now();

    if multi_level {
        if old.approved_by.is_none() {
            if Some(approver_id) != approvers.first().copied() {
                return Err(bad(
                    "unauthorized",
                    "This period is awaiting primary approver sign-off",
                ));
            }
            tx.execute(
                "UPDATE timesheet_periods SET approved_by = ?1, approved_at = ?2,
                     secondary_approved_by = NULL, secondary_approved_at = NULL,
                     close_reason = coalesce(?3, close_reason), updated_at = ?2 WHERE id = ?4",
                params![approver_id, now, comment, period_id],
            )?;
            let period = period_or_error(tx, period_id)?;
            log_period(tx, "updated", &period, Some(&old))?;
            announce(
                tx,
                "timesheet_period.approved",
                &period,
                twb_core::serde_json::json!({"pending_secondary": true}),
            )?;
            return Ok(ApprovedPeriod {
                period,
                pending_secondary: true,
                message: "Primary approval recorded; awaiting secondary approver".to_owned(),
            });
        }
        if old.secondary_approved_by.is_none() {
            if Some(approver_id) != approvers.get(1).copied() {
                return Err(bad(
                    "unauthorized",
                    "Only the secondary approver may complete this approval",
                ));
            }
            tx.execute(
                "UPDATE timesheet_periods SET secondary_approved_by = ?1, secondary_approved_at = ?2,
                     status = 'approved', close_reason = coalesce(?3, close_reason), updated_at = ?2 WHERE id = ?4",
                params![approver_id, now, comment, period_id],
            )?;
            let period = period_or_error(tx, period_id)?;
            log_period(tx, "updated", &period, Some(&old))?;
            announce(
                tx,
                "timesheet_period.approved",
                &period,
                twb_core::serde_json::json!({"pending_secondary": false}),
            )?;
            return Ok(ApprovedPeriod {
                period,
                pending_secondary: false,
                message: "Timesheet period approved".to_owned(),
            });
        }
    }

    tx.execute(
        "UPDATE timesheet_periods SET status = 'approved', approved_by = ?1, approved_at = ?2,
             secondary_approved_by = NULL, secondary_approved_at = NULL,
             close_reason = coalesce(?3, close_reason), updated_at = ?2 WHERE id = ?4",
        params![approver_id, now, comment, period_id],
    )?;
    let period = period_or_error(tx, period_id)?;
    log_period(tx, "updated", &period, Some(&old))?;
    announce(
        tx,
        "timesheet_period.approved",
        &period,
        twb_core::serde_json::json!({"pending_secondary": false}),
    )?;
    Ok(ApprovedPeriod {
        period,
        pending_secondary: false,
        message: "Timesheet period approved".to_owned(),
    })
}

/// Old `reject_period`.
pub fn reject_period(
    tx: &Tx,
    period_id: i64,
    approver_id: i64,
    reason: &str,
) -> Result<TimesheetPeriod> {
    let old = period_or_error(tx, period_id)?;
    if old.status != PeriodStatus::Submitted {
        return Err(bad(
            "invalid_status",
            "Only submitted periods can be rejected",
        ));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE timesheet_periods SET status = 'rejected', rejected_by = ?1, rejected_at = ?2,
             rejection_reason = ?3, approved_by = NULL, approved_at = NULL,
             secondary_approved_by = NULL, secondary_approved_at = NULL, updated_at = ?2 WHERE id = ?4",
        params![approver_id, now, reason, period_id],
    )?;
    let period = period_or_error(tx, period_id)?;
    log_period(tx, "updated", &period, Some(&old))?;
    announce(
        tx,
        "timesheet_period.rejected",
        &period,
        twb_core::serde_json::json!({}),
    )?;
    Ok(period)
}

/// Old `close_period`. Closing an already closed period changes nothing. The event
/// `timesheet_period.closed` is the signal for the attendance area to lock the days of the period
/// (old `AttendanceComplianceService.lock_days_for_period`).
pub fn close_period(
    tx: &Tx,
    period_id: i64,
    closer_id: i64,
    reason: Option<&str>,
) -> Result<TimesheetPeriod> {
    let old = period_or_error(tx, period_id)?;
    if old.status == PeriodStatus::Closed {
        return Ok(old);
    }
    let now = tx.now();
    tx.execute(
        "UPDATE timesheet_periods SET status = 'closed', closed_by = ?1, closed_at = ?2,
             close_reason = coalesce(?3, close_reason), updated_at = ?2 WHERE id = ?4",
        params![closer_id, now, clean(reason.map(str::to_owned)), period_id],
    )?;
    let period = period_or_error(tx, period_id)?;
    log_period(tx, "updated", &period, Some(&old))?;
    announce(
        tx,
        "timesheet_period.closed",
        &period,
        twb_core::serde_json::json!({"auto_locked": false, "closed_by": closer_id}),
    )?;
    Ok(period)
}

/// The clock job: close approved or submitted periods whose end is `auto_lock_days` days old or
/// older. Safe to run twice. Returns how many periods it closed.
pub fn apply_auto_lock(tx: &Tx, actor_id: Option<i64>) -> Result<usize> {
    let policy = get_or_create_default_policy(tx)?;
    let Some(days) = policy.auto_lock_days else {
        return Ok(0);
    };
    let today = tx.today()?;
    let threshold = today.add_days(-days);
    let mut q = tx.prepare(&format!(
        "SELECT {PERIOD_COLUMNS} FROM timesheet_periods p LEFT JOIN users u ON u.id = p.user_id
         WHERE p.period_end <= ?1 AND p.status IN ('approved', 'submitted') ORDER BY p.id"
    ))?;
    let rows = q
        .query_map([threshold], read_period)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let now = tx.now();
    let mut count = 0;
    for old in rows {
        if !rules::auto_lock_due(old.period_end, old.status, today, Some(days)) {
            continue;
        }
        tx.execute(
            "UPDATE timesheet_periods SET status = 'closed', closed_at = ?1, closed_by = ?2, updated_at = ?1 WHERE id = ?3",
            params![now, actor_id, old.id],
        )?;
        let period = period_or_error(tx, old.id)?;
        log_period(tx, "updated", &period, Some(&old))?;
        announce(
            tx,
            "timesheet_period.closed",
            &period,
            twb_core::serde_json::json!({"auto_locked": true, "closed_by": actor_id}),
        )?;
        count += 1;
    }
    Ok(count)
}

/// A WHERE part with `?` values, for the reads that do not go through `core::list`.
#[derive(Default)]
struct Where {
    clauses: Vec<String>,
    values: Vec<twb_core::rusqlite::types::Value>,
}

impl Where {
    fn and(&mut self, clause: &str) {
        self.clauses.push(clause.to_owned());
    }

    fn bind(&mut self, clause: &str, value: impl Into<twb_core::rusqlite::types::Value>) {
        self.clauses.push(clause.to_owned());
        self.values.push(value.into());
    }

    fn sql(&self) -> String {
        if self.clauses.is_empty() {
            "1=1".to_owned()
        } else {
            self.clauses
                .iter()
                .map(|c| format!("({c})"))
                .collect::<Vec<_>>()
                .join(" AND ")
        }
    }
}

/// Old `locked_periods_report`: the closed periods that touch the range, newest first.
pub fn locked_periods_report(
    c: &Connection,
    start_date: Option<Date>,
    end_date: Option<Date>,
) -> Result<Vec<TimesheetPeriod>> {
    let mut filter = Where::default();
    filter.and("p.status = 'closed'");
    if let Some(start) = start_date {
        filter.bind("p.period_end >= ?", start.to_string());
    }
    if let Some(end) = end_date {
        filter.bind("p.period_start <= ?", end.to_string());
    }
    let mut q = c.prepare(&format!(
        "SELECT {PERIOD_COLUMNS} FROM timesheet_periods p LEFT JOIN users u ON u.id = p.user_id
         WHERE {} ORDER BY p.period_start DESC, p.id DESC",
        filter.sql()
    ))?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(filter.values.iter()),
        read_period,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

/// Old `delete_period`: only a draft or rejected period, by its owner or an admin.
pub fn delete_period(tx: &Tx, period_id: i64, actor: &User) -> Result<()> {
    let old = period_or_error(tx, period_id)?;
    if old.user_id != actor.id && !actor.is_admin {
        return Err(bad(
            "unauthorized",
            "Only the period owner or an admin can delete it",
        ));
    }
    if !matches!(old.status, PeriodStatus::Draft | PeriodStatus::Rejected) {
        return Err(bad(
            "invalid_status",
            "Only draft or rejected periods can be deleted",
        ));
    }
    tx.execute("DELETE FROM timesheet_periods WHERE id = ?1", [period_id])?;
    tx.log(
        Change::deleted("timesheet_period", old.id, period_label(&old))
            .before(&period_log_value(&old)),
    )?;
    announce(
        tx,
        "timesheet_period.deleted",
        &old,
        twb_core::serde_json::json!({}),
    )?;
    Ok(())
}

/// The closed period that holds `day`, if there is one (the rule behind `is_locked`).
pub fn lock_for_day(c: &Connection, user_id: i64, day: Date) -> Result<Option<(i64, Date, Date)>> {
    Ok(c.query_row(
        "SELECT id, period_start, period_end FROM timesheet_periods
         WHERE user_id = ?1 AND status = 'closed' AND period_start <= ?2 AND period_end >= ?2
         ORDER BY period_start LIMIT 1",
        params![user_id, day],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()?)
}

/// A closed period that touches the days from `start` to `end`, as the old `is_time_entry_locked`.
pub fn lock_for_range(
    c: &Connection,
    user_id: i64,
    start: Date,
    end: Date,
) -> Result<Option<(i64, Date, Date)>> {
    Ok(c.query_row(
        "SELECT id, period_start, period_end FROM timesheet_periods
         WHERE user_id = ?1 AND status = 'closed' AND period_start <= ?3 AND period_end >= ?2
         ORDER BY period_start LIMIT 1",
        params![user_id, start, end],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()?)
}

// ---------------------------------------------------------------------------
// Time entry approvals
// ---------------------------------------------------------------------------

/// A time entry as the approval screens show it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct EntrySummary {
    pub id: i64,
    pub user_id: i64,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: i64,
    pub billable: bool,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub task_name: Option<String>,
    pub notes: Option<String>,
}

/// A time entry approval with the keys of the old `to_dict` and the details that its screens show.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ApprovalView {
    pub id: i64,
    pub time_entry_id: i64,
    pub status: ApprovalStatus,
    pub requested_by: i64,
    pub approved_by: Option<i64>,
    pub requested_at: Instant,
    pub approved_at: Option<Instant>,
    pub rejected_at: Option<Instant>,
    pub request_comment: Option<String>,
    pub approval_comment: Option<String>,
    pub rejection_reason: Option<String>,
    pub parent_approval_id: Option<i64>,
    pub approval_level: i64,
    pub time_entry: EntrySummary,
    pub requester_username: Option<String>,
    pub approver_username: Option<String>,
    pub can_approve: bool,
}

#[derive(Debug, Clone)]
struct EntryRow {
    id: i64,
    user_id: i64,
    project_id: Option<i64>,
    client_id: Option<i64>,
    work_date: Date,
    start_time: Instant,
    end_time: Option<Instant>,
    duration_seconds: Option<i64>,
    billable: bool,
    notes: Option<String>,
    project_name: Option<String>,
    client_name: Option<String>,
    task_name: Option<String>,
}

impl EntryRow {
    fn summary(&self) -> EntrySummary {
        EntrySummary {
            id: self.id,
            user_id: self.user_id,
            work_date: self.work_date,
            start_time: self.start_time,
            end_time: self.end_time,
            duration_seconds: self.duration_seconds.unwrap_or(0),
            billable: self.billable,
            project_id: self.project_id,
            project_name: self.project_name.clone(),
            client_id: self.client_id,
            client_name: self.client_name.clone(),
            task_name: self.task_name.clone(),
            notes: self.notes.clone(),
        }
    }
}

fn read_entry(row: &Row) -> twb_core::rusqlite::Result<EntryRow> {
    Ok(EntryRow {
        id: row.get(0)?,
        user_id: row.get(1)?,
        project_id: row.get(2)?,
        client_id: row.get(3)?,
        work_date: row.get(4)?,
        start_time: row.get(5)?,
        end_time: row.get(6)?,
        duration_seconds: row.get(7)?,
        billable: row.get(8)?,
        notes: row.get(9)?,
        project_name: row.get(10)?,
        client_name: row.get(11)?,
        task_name: row.get(12)?,
    })
}

const ENTRY_SELECT: &str =
    "SELECT t.id, t.user_id, t.project_id, coalesce(t.client_id, p.client_id),
    t.work_date, t.start_time, t.end_time, t.duration_seconds, t.billable, t.notes,
    p.name, c.name, k.name
    FROM time_entries t
    LEFT JOIN projects p ON p.id = t.project_id
    LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
    LEFT JOIN tasks k ON k.id = t.task_id";

fn load_entry(c: &Connection, id: i64) -> Result<Option<EntryRow>> {
    Ok(
        c.query_row(&format!("{ENTRY_SELECT} WHERE t.id = ?1"), [id], read_entry)
            .optional()?,
    )
}

/// One approval policy row (old ApprovalPolicy).
#[derive(Debug, Clone)]
struct PolicyRow {
    #[allow(dead_code)]
    id: i64,
    project_id: Option<i64>,
    user_id: Option<i64>,
    requires_approval: bool,
    approver_user_ids: Option<String>,
    min_hours: Option<Dec4>,
    billable_only: bool,
    enabled: bool,
}

const POLICY_ROW_COLUMNS: &str = "id, project_id, user_id, requires_approval, approver_user_ids, min_hours, billable_only, enabled";

fn read_approval_policy(row: &Row) -> twb_core::rusqlite::Result<PolicyRow> {
    Ok(PolicyRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        user_id: row.get(2)?,
        requires_approval: row.get(3)?,
        approver_user_ids: row.get(4)?,
        min_hours: row.get(5)?,
        billable_only: row.get(6)?,
        enabled: row.get(7)?,
    })
}

fn first_policy(
    c: &Connection,
    condition: &str,
    value: twb_core::rusqlite::types::Value,
) -> Result<Option<PolicyRow>> {
    Ok(c.query_row(
        &format!(
            "SELECT {POLICY_ROW_COLUMNS} FROM approval_policies WHERE {condition} AND enabled = 1 ORDER BY id ASC LIMIT 1"
        ),
        [value],
        read_approval_policy,
    )
    .optional()?)
}

fn policy_facts(policy: &PolicyRow) -> PolicyFacts {
    PolicyFacts {
        project_id: policy.project_id,
        user_id: policy.user_id,
        enabled: policy.enabled,
        requires_approval: policy.requires_approval,
        billable_only: policy.billable_only,
        min_hours: policy.min_hours,
    }
}

/// Old `_get_approvers_for_entry`: project policy, then user policy, then global policy, then the
/// admins. (The new projects table has no manager column, so the old project manager step is gone.)
fn approvers_for(c: &Connection, entry: &EntryRow) -> Result<Vec<i64>> {
    let project_policy = match entry.project_id {
        Some(project_id) => first_policy(
            c,
            "project_id = ?1",
            twb_core::rusqlite::types::Value::Integer(project_id),
        )?,
        // As the old `filter_by(project_id=None)`: a policy with no project.
        None => first_policy(
            c,
            "project_id IS NULL AND ?1 IS NULL",
            twb_core::rusqlite::types::Value::Null,
        )?,
    };
    let user_policy = first_policy(
        c,
        "user_id = ?1",
        twb_core::rusqlite::types::Value::Integer(entry.user_id),
    )?;
    let global_policy = first_policy(
        c,
        "applies_to_all = 1 AND ?1 IS NULL",
        twb_core::rusqlite::types::Value::Null,
    )?;
    for policy in [project_policy, user_policy, global_policy]
        .into_iter()
        .flatten()
    {
        if rules::policy_applies(
            &policy_facts(&policy),
            entry.project_id,
            entry.user_id,
            entry.billable,
            entry.duration_seconds,
        ) {
            return Ok(rules::parse_id_list(policy.approver_user_ids.as_deref()));
        }
    }
    // Fallback: the active admins (the time area's rule; inactive accounts cannot approve).
    let mut q = c.prepare(
        "SELECT u.id FROM users u WHERE u.is_active = 1 AND (
            u.role = 'admin' OR EXISTS (
                SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                WHERE ur.user_id = u.id AND r.name IN ('admin', 'super_admin')
            )
        ) ORDER BY u.id",
    )?;
    let rows = q.query_map([], |row| row.get::<_, i64>(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

/// The users who may approve a time entry (old `_get_approvers_for_entry`).
pub fn approvers_for_time_entry(c: &Connection, time_entry_id: i64) -> Result<Vec<i64>> {
    let entry =
        load_entry(c, time_entry_id)?.ok_or_else(|| bad("not_found", "Time entry not found"))?;
    approvers_for(c, &entry)
}

/// Old `_get_all_approver_ids`: the ids of the enabled policies that name this user as an approver.
pub fn all_approver_policy_ids(c: &Connection, user_id: i64) -> Result<Vec<i64>> {
    let mut q = c.prepare(
        "SELECT id, approver_user_ids FROM approval_policies WHERE enabled = 1 ORDER BY id ASC",
    )?;
    let rows = q.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut ids = Vec::new();
    for row in rows {
        let (id, approvers) = row?;
        if rules::parse_id_list(approvers.as_deref()).contains(&user_id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

#[derive(Debug, Clone)]
struct ApprovalRow {
    id: i64,
    time_entry_id: i64,
    status: ApprovalStatus,
    requested_by: i64,
    approved_by: Option<i64>,
    requested_at: Instant,
    approved_at: Option<Instant>,
    rejected_at: Option<Instant>,
    request_comment: Option<String>,
    approval_comment: Option<String>,
    rejection_reason: Option<String>,
    parent_approval_id: Option<i64>,
    approval_level: i64,
}

const APPROVAL_COLUMNS: &str = "id, time_entry_id, status, requested_by, approved_by, requested_at,
    approved_at, rejected_at, request_comment, approval_comment, rejection_reason,
    parent_approval_id, approval_level";

fn read_approval(row: &Row) -> twb_core::rusqlite::Result<ApprovalRow> {
    Ok(ApprovalRow {
        id: row.get(0)?,
        time_entry_id: row.get(1)?,
        status: row.get(2)?,
        requested_by: row.get(3)?,
        approved_by: row.get(4)?,
        requested_at: row.get(5)?,
        approved_at: row.get(6)?,
        rejected_at: row.get(7)?,
        request_comment: row.get(8)?,
        approval_comment: row.get(9)?,
        rejection_reason: row.get(10)?,
        parent_approval_id: row.get(11)?,
        approval_level: row.get(12)?,
    })
}

fn approval_or_error(c: &Connection, id: i64) -> Result<ApprovalRow> {
    c.query_row(
        &format!("SELECT {APPROVAL_COLUMNS} FROM time_entry_approvals WHERE id = ?1"),
        [id],
        read_approval,
    )
    .optional()?
    .ok_or_else(|| bad("not_found", "Approval not found"))
}

fn approval_log_value(row: &ApprovalRow) -> twb_core::serde_json::Value {
    twb_core::serde_json::json!({
        "id": row.id,
        "time_entry_id": row.time_entry_id,
        "status": row.status.as_str(),
        "requested_by": row.requested_by,
        "approved_by": row.approved_by,
        "approved_at": row.approved_at,
        "rejected_at": row.rejected_at,
        "request_comment": row.request_comment,
        "approval_comment": row.approval_comment,
        "rejection_reason": row.rejection_reason,
        "parent_approval_id": row.parent_approval_id,
        "approval_level": row.approval_level,
    })
}

fn username(c: &Connection, id: Option<i64>) -> Result<Option<String>> {
    let Some(id) = id else {
        return Ok(None);
    };
    Ok(
        c.query_row("SELECT username FROM users WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?,
    )
}

fn view_of(
    c: &Connection,
    row: &ApprovalRow,
    viewer: &User,
    entry: &EntryRow,
    approvers: &[i64],
) -> Result<ApprovalView> {
    Ok(ApprovalView {
        id: row.id,
        time_entry_id: row.time_entry_id,
        status: row.status,
        requested_by: row.requested_by,
        approved_by: row.approved_by,
        requested_at: row.requested_at,
        approved_at: row.approved_at,
        rejected_at: row.rejected_at,
        request_comment: row.request_comment.clone(),
        approval_comment: row.approval_comment.clone(),
        rejection_reason: row.rejection_reason.clone(),
        parent_approval_id: row.parent_approval_id,
        approval_level: row.approval_level,
        time_entry: entry.summary(),
        requester_username: username(c, Some(row.requested_by))?,
        approver_username: username(c, row.approved_by)?,
        can_approve: row.status == ApprovalStatus::Pending
            && (viewer.is_admin || approvers.contains(&viewer.id)),
    })
}

fn view_of_id(c: &Connection, row: &ApprovalRow, viewer: &User) -> Result<ApprovalView> {
    let entry = load_entry(c, row.time_entry_id)?
        .ok_or_else(|| bad("not_found", "Time entry not found"))?;
    let approvers = approvers_for(c, &entry)?;
    view_of(c, row, viewer, &entry, &approvers)
}

/// One approval, if this person may see it (requester, approver, or admin). Else "not found".
pub fn get_approval(c: &Connection, viewer: &User, approval_id: i64) -> Result<ApprovalView> {
    let row = c
        .query_row(
            &format!("SELECT {APPROVAL_COLUMNS} FROM time_entry_approvals WHERE id = ?1"),
            [approval_id],
            read_approval,
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Time entry approval not found"))?;
    let entry = load_entry(c, row.time_entry_id)?
        .ok_or_else(|| bad("not_found", "Time entry not found"))?;
    let approvers = approvers_for(c, &entry)?;
    let visible = row.requested_by == viewer.id
        || row.approved_by == Some(viewer.id)
        || approvers.contains(&viewer.id)
        || viewer.is_admin;
    if !visible {
        return Err(Error::not_found("Time entry approval not found"));
    }
    view_of(c, &row, viewer, &entry, &approvers)
}

/// Old `get_pending_approvals(approver_id)`: pending requests this person may approve.
/// An admin sees every pending request.
pub fn pending_for_approver(c: &Connection, viewer: &User) -> Result<Vec<ApprovalView>> {
    let mut q = c.prepare(&format!(
        "SELECT {APPROVAL_COLUMNS} FROM time_entry_approvals WHERE status = 'pending' ORDER BY requested_at DESC, id DESC"
    ))?;
    let rows = q
        .query_map([], read_approval)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut out = Vec::new();
    for row in rows {
        let entry = load_entry(c, row.time_entry_id)?
            .ok_or_else(|| bad("not_found", "Time entry not found"))?;
        let approvers = approvers_for(c, &entry)?;
        if viewer.is_admin || approvers.contains(&viewer.id) {
            out.push(view_of(c, &row, viewer, &entry, &approvers)?);
        }
    }
    Ok(out)
}

/// The pending requests of this person (old approvals page "My Requests").
pub fn pending_mine(c: &Connection, viewer: &User) -> Result<Vec<ApprovalView>> {
    let mut q = c.prepare(&format!(
        "SELECT {APPROVAL_COLUMNS} FROM time_entry_approvals
         WHERE requested_by = ?1 AND status = 'pending' ORDER BY requested_at DESC, id DESC"
    ))?;
    let rows = q
        .query_map([viewer.id], read_approval)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(view_of_id(c, &row, viewer)?);
    }
    Ok(out)
}

/// Old `request_approval`: asks for approval of a time entry, for one or more levels.
///
/// The approver list: the one given, else the first two of the timesheet policy in multi-level
/// mode, else the approval policy of the entry (see `approvers_for_time_entry`), else the admins.
pub fn request_approval(
    tx: &Tx,
    viewer: &User,
    time_entry_id: i64,
    comment: Option<String>,
    approver_ids: Option<Vec<i64>>,
) -> Result<ApprovalView> {
    let entry =
        load_entry(tx, time_entry_id)?.ok_or_else(|| bad("not_found", "Time entry not found"))?;
    // Only the owner, an admin or a person who may see all time entries may ask for this entry.
    if !viewer.is_admin && viewer.id != entry.user_id && !viewer.can("view_all_time_entries") {
        return Err(Error::not_found("Time entry not found"));
    }
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM time_entry_approvals WHERE time_entry_id = ?1 AND status = 'pending' LIMIT 1",
            [time_entry_id],
            |row| row.get(0),
        )
        .optional()?;
    if existing.is_some() {
        return Err(bad("already_pending", "Approval already pending"));
    }

    let mut approvers = approver_ids.unwrap_or_default();
    if approvers.is_empty()
        && let Some(policy) = find_default_policy(tx)?
        && policy.enable_multi_level_approval
        && policy.approver_user_ids.len() >= 2
    {
        approvers = policy.approver_user_ids[..2].to_vec();
    }
    if approvers.is_empty() {
        approvers = approvers_for(tx, &entry)?;
    }
    if approvers.is_empty() {
        return Err(bad(
            "no_approvers",
            "No approvers found for this time entry",
        ));
    }

    let now = tx.now();
    let comment = clean(comment);
    let mut parent: Option<i64> = None;
    let mut first_id = 0;
    for (index, _approver) in approvers.iter().enumerate() {
        tx.execute(
            "INSERT INTO time_entry_approvals (time_entry_id, status, requested_by, requested_at,
                 request_comment, parent_approval_id, approval_level, created_at, updated_at)
             VALUES (?1, 'pending', ?2, ?3, ?4, ?5, ?6, ?3, ?3)",
            params![
                time_entry_id,
                viewer.id,
                now,
                comment,
                parent,
                i64::try_from(index + 1).unwrap_or(i64::MAX)
            ],
        )?;
        let id = tx.last_insert_rowid();
        if index == 0 {
            first_id = id;
        }
        parent = Some(id);
    }
    let row = approval_or_error(tx, first_id)?;
    let view = view_of(tx, &row, viewer, &entry, &approvers)?;
    tx.log(
        Change::created(
            "time_entry_approval",
            first_id,
            format!("Time entry #{}", time_entry_id),
        )
        .after(&approval_log_value(&row)),
    )?;
    tx.event_for(
        "time_entry_approval.requested",
        twb_core::serde_json::json!({
            "id": first_id,
            "time_entry_id": time_entry_id,
            "user_id": viewer.id,
            "approver_ids": approvers,
        }),
        &Audience::new()
            .user(viewer.id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(view)
}

/// The result of one approval action.
#[derive(Debug, Clone)]
pub struct ApprovalOutcome {
    pub message: String,
    pub approval: ApprovalView,
}

/// Old `approve`: one level is approved; a pending next level waits for its approver.
pub fn approve(
    tx: &Tx,
    viewer: &User,
    approval_id: i64,
    comment: Option<String>,
) -> Result<ApprovalOutcome> {
    let row = approval_or_error(tx, approval_id)?;
    if row.status != ApprovalStatus::Pending {
        return Err(bad("invalid_status", "Approval is not pending"));
    }
    let entry = load_entry(tx, row.time_entry_id)?
        .ok_or_else(|| bad("not_found", "Time entry not found"))?;
    let approvers = approvers_for(tx, &entry)?;
    if !viewer.is_admin && !approvers.contains(&viewer.id) {
        return Err(bad("unauthorized", "Not authorized to approve"));
    }
    let now = tx.now();
    let comment = clean(comment);
    tx.execute(
        "UPDATE time_entry_approvals SET status = 'approved', approved_by = ?1, approved_at = ?2,
             approval_comment = ?3, updated_at = ?2 WHERE id = ?4",
        params![viewer.id, now, comment, approval_id],
    )?;
    let child: Option<i64> = tx
        .query_row(
            "SELECT id FROM time_entry_approvals WHERE parent_approval_id = ?1 AND status = 'pending'
             ORDER BY approval_level ASC, id ASC LIMIT 1",
            [approval_id],
            |row| row.get(0),
        )
        .optional()?;
    let after = approval_or_error(tx, approval_id)?;
    tx.log(
        Change::updated(
            "time_entry_approval",
            approval_id,
            format!("Time entry #{}", row.time_entry_id),
        )
        .before(&approval_log_value(&row))
        .after(&approval_log_value(&after)),
    )?;
    tx.event_for(
        "time_entry_approval.approved",
        twb_core::serde_json::json!({
            "id": approval_id,
            "time_entry_id": row.time_entry_id,
            "user_id": row.requested_by,
            "pending_next": child.is_some(),
            "next_id": child,
        }),
        &Audience::new()
            .user(row.requested_by)
            .or_can("view_all_time_entries"),
    )?;
    let message = if child.is_some() {
        "Approved, awaiting next level approval"
    } else {
        "Time entry approved"
    };
    let view = view_of(tx, &after, viewer, &entry, &approvers)?;
    Ok(ApprovalOutcome {
        message: message.to_owned(),
        approval: view,
    })
}

/// Old `reject`: rejects a pending approval and cancels the pending levels below it.
pub fn reject(tx: &Tx, viewer: &User, approval_id: i64, reason: &str) -> Result<ApprovalOutcome> {
    let row = approval_or_error(tx, approval_id)?;
    if row.status != ApprovalStatus::Pending {
        return Err(bad("invalid_status", "Approval is not pending"));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(bad("invalid_value", "Rejection reason required"));
    }
    let entry = load_entry(tx, row.time_entry_id)?
        .ok_or_else(|| bad("not_found", "Time entry not found"))?;
    let approvers = approvers_for(tx, &entry)?;
    if !viewer.is_admin && !approvers.contains(&viewer.id) {
        return Err(bad("unauthorized", "Not authorized to reject"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE time_entry_approvals SET status = 'rejected', approved_by = ?1, rejected_at = ?2,
             rejection_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![viewer.id, now, reason, approval_id],
    )?;
    tx.execute(
        "UPDATE time_entry_approvals SET status = 'cancelled', updated_at = ?1
         WHERE parent_approval_id = ?2 AND status = 'pending'",
        params![now, approval_id],
    )?;
    let after = approval_or_error(tx, approval_id)?;
    tx.log(
        Change::updated(
            "time_entry_approval",
            approval_id,
            format!("Time entry #{}", row.time_entry_id),
        )
        .before(&approval_log_value(&row))
        .after(&approval_log_value(&after)),
    )?;
    tx.event_for(
        "time_entry_approval.rejected",
        twb_core::serde_json::json!({
            "id": approval_id,
            "time_entry_id": row.time_entry_id,
            "user_id": row.requested_by,
        }),
        &Audience::new()
            .user(row.requested_by)
            .or_can("view_all_time_entries"),
    )?;
    let view = view_of(tx, &after, viewer, &entry, &approvers)?;
    Ok(ApprovalOutcome {
        message: "Time entry rejected".to_owned(),
        approval: view,
    })
}

/// Old `cancel_approval`: only the requester, and only while the request is pending.
pub fn cancel_approval(tx: &Tx, viewer: &User, approval_id: i64) -> Result<ApprovalOutcome> {
    let row = approval_or_error(tx, approval_id)?;
    if row.requested_by != viewer.id {
        return Err(bad("unauthorized", "Not authorized to cancel"));
    }
    if row.status != ApprovalStatus::Pending {
        return Err(bad("invalid_status", "Cannot cancel non-pending approval"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE time_entry_approvals SET status = 'cancelled', updated_at = ?1 WHERE id = ?2",
        params![now, approval_id],
    )?;
    tx.execute(
        "UPDATE time_entry_approvals SET status = 'cancelled', updated_at = ?1
         WHERE parent_approval_id = ?2 AND status = 'pending'",
        params![now, approval_id],
    )?;
    let after = approval_or_error(tx, approval_id)?;
    tx.log(
        Change::updated(
            "time_entry_approval",
            approval_id,
            format!("Time entry #{}", row.time_entry_id),
        )
        .before(&approval_log_value(&row))
        .after(&approval_log_value(&after)),
    )?;
    tx.event_for(
        "time_entry_approval.cancelled",
        twb_core::serde_json::json!({
            "id": approval_id,
            "time_entry_id": row.time_entry_id,
            "user_id": row.requested_by,
        }),
        &Audience::new()
            .user(row.requested_by)
            .or_can("view_all_time_entries"),
    )?;
    let view = view_of_id(tx, &after, viewer)?;
    Ok(ApprovalOutcome {
        message: "Approval cancelled".to_owned(),
        approval: view,
    })
}

/// Delete the approval requests of a time entry that is being deleted.
/// Safe to run twice: a missing entry deletes nothing.
pub fn delete_for_entry(tx: &Tx, time_entry_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM time_entry_approvals WHERE time_entry_id = ?1",
        [time_entry_id],
    )?;
    Ok(())
}

/// One line of a bulk approval reply.
#[derive(Debug, Clone, Serialize, TS)]
pub struct BulkItem {
    pub approval_id: i64,
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub approval: Option<ApprovalView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

/// Old `bulk_approve`: one result per id, the message counts the successes.
#[derive(Debug, Clone, Serialize, TS)]
pub struct BulkOutcome {
    pub success: bool,
    pub message: String,
    pub results: Vec<BulkItem>,
}

pub fn bulk_approve(
    tx: &Tx,
    viewer: &User,
    approval_ids: &[i64],
    comment: Option<String>,
) -> Result<BulkOutcome> {
    let mut results = Vec::with_capacity(approval_ids.len());
    let mut success_count = 0usize;
    for approval_id in approval_ids {
        match approve(tx, viewer, *approval_id, comment.clone()) {
            Ok(outcome) => {
                success_count += 1;
                results.push(BulkItem {
                    approval_id: *approval_id,
                    success: true,
                    message: outcome.message,
                    approval: Some(outcome.approval),
                    error: None,
                });
            }
            Err(e) => results.push(BulkItem {
                approval_id: *approval_id,
                success: false,
                message: e.message.clone(),
                approval: None,
                error: Some(e.code.to_owned()),
            }),
        }
    }
    Ok(BulkOutcome {
        success: true,
        message: format!("Approved {success_count} of {} entries", approval_ids.len()),
        results,
    })
}

// ---------------------------------------------------------------------------
// Time entries of a period (old TimeEntry.get_entries_for_period / get_total_hours_for_period)
// ---------------------------------------------------------------------------

/// One finished time entry of a period.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PeriodEntry {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub work_date: Date,
    pub start_time: Instant,
    pub duration_seconds: i64,
    pub billable: bool,
}

fn entry_filter(which: &EntryFilter, finished_only: bool) -> Where {
    let mut filter = Where::default();
    if finished_only {
        filter.and("t.end_time IS NOT NULL");
    }
    if let Some(start) = which.start_date {
        filter.bind("t.work_date >= ?", start.to_string());
    }
    if let Some(end) = which.end_date {
        filter.bind("t.work_date <= ?", end.to_string());
    }
    if let Some(user_id) = which.user_id {
        filter.bind("t.user_id = ?", user_id);
    }
    if let Some(project_id) = which.project_id {
        filter.bind("t.project_id = ?", project_id);
    }
    if let Some(client_id) = which.client_id {
        filter.bind("t.client_id = ?", client_id);
    }
    if which.billable_only {
        filter.and("t.billable = 1");
    }
    filter
}

/// The fields of the old period queries on time entries.
#[derive(Debug, Default, Clone, Copy)]
pub struct EntryFilter {
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub billable_only: bool,
}

/// The finished time entries of a period, newest start first.
pub fn entries_for_period(c: &Connection, which: &EntryFilter) -> Result<Vec<PeriodEntry>> {
    let filter = entry_filter(which, true);
    let mut q = c.prepare(&format!(
        "SELECT t.id, t.user_id, t.project_id, t.client_id, t.work_date, t.start_time,
                coalesce(t.duration_seconds, 0), t.billable
         FROM time_entries t WHERE {} ORDER BY t.start_time DESC, t.id DESC",
        filter.sql()
    ))?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(filter.values.iter()),
        |row| {
            Ok(PeriodEntry {
                id: row.get(0)?,
                user_id: row.get(1)?,
                project_id: row.get(2)?,
                client_id: row.get(3)?,
                work_date: row.get(4)?,
                start_time: row.get(5)?,
                duration_seconds: row.get(6)?,
                billable: row.get(7)?,
            })
        },
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

/// The total hours of a period, with two decimals.
pub fn total_hours_for_period(c: &Connection, which: &EntryFilter) -> Result<Dec4> {
    let filter = entry_filter(which, false);
    let seconds: i64 = c.query_row(
        &format!(
            "SELECT coalesce(sum(t.duration_seconds), 0) FROM time_entries t WHERE {}",
            filter.sql()
        ),
        twb_core::rusqlite::params_from_iter(filter.values.iter()),
        |row| row.get(0),
    )?;
    rules::hours(seconds)
}

// ---------------------------------------------------------------------------
// Client portal time approvals (`client_time_approvals`)
// ---------------------------------------------------------------------------

/// What `request_client_approval` made: the new row and the facts portal tells the client about.
pub struct RequestedClientApproval {
    pub id: i64,
    pub client_id: i64,
    pub project_name: Option<String>,
    pub time_entry_id: i64,
}

/// Asks the client to approve a time entry (old `ClientApprovalService.request_approval`).
/// The client portal logs, tells the live screens and sends the notice after this.
pub fn request_client_approval(
    tx: &Tx,
    time_entry_id: i64,
    requested_by: i64,
    comment: Option<&str>,
) -> Result<RequestedClientApproval> {
    let row: Option<(Option<i64>, Option<i64>, Option<String>)> = tx
        .query_row(
            "SELECT t.project_id, p.client_id, p.name FROM time_entries t
             LEFT JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
            [time_entry_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    let Some((project_id, Some(client_id), project_name)) = row else {
        return Err(Error::not_found("Time entry not found"));
    };
    let Some(project_id) = project_id else {
        return Err(Error::conflict("Project has no associated client").with("error", "no_client"));
    };
    let pending: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM client_time_approvals WHERE time_entry_id = ?1 AND status = 'pending')",
        [time_entry_id],
        |x| x.get(0),
    )?;
    if pending {
        return Err(Error::conflict("Approval already pending").with("error", "already_pending"));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO client_time_approvals (time_entry_id, project_id, client_id, status, requested_by,
             requested_at, request_comment, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'pending', ?4, ?5, ?6, ?5, ?5)",
        params![
            time_entry_id,
            project_id,
            client_id,
            requested_by,
            now,
            clean(comment.map(str::to_owned))
        ],
    )?;
    let id = tx.last_insert_rowid();
    Ok(RequestedClientApproval {
        id,
        client_id,
        project_name,
        time_entry_id,
    })
}

/// Marks a client time approval approved (old `ClientTimeApproval.approve`).
pub fn approve_client_approval(
    tx: &Tx,
    id: i64,
    contact_id: i64,
    comment: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE client_time_approvals SET status = 'approved', approved_by = ?1, approved_at = ?2,
             approval_comment = ?3, updated_at = ?2 WHERE id = ?4",
        params![contact_id, tx.now(), comment, id],
    )?;
    Ok(())
}

/// Marks a client time approval rejected (old `ClientTimeApproval.reject`).
pub fn reject_client_approval(tx: &Tx, id: i64, contact_id: i64, reason: &str) -> Result<()> {
    tx.execute(
        "UPDATE client_time_approvals SET status = 'rejected', approved_by = ?1, rejected_at = ?2,
             rejection_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![contact_id, tx.now(), reason, id],
    )?;
    Ok(())
}

/// Cancels a client time approval (old `ClientTimeApproval.cancel`).
pub fn cancel_client_approval(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE client_time_approvals SET status = 'cancelled', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    Ok(())
}
