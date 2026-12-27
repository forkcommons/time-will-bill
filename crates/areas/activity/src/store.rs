//! Reading and writing `activities`, `audit_logs`, `task_activities` and `pending_activities`.
//! The changes themselves are written by `tx.log` in core; this file reads them for the API.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, Row, params_from_iter};
use twb_core::{Change, Error, Instant, Reader, Result, Tx, User};

/// One row of the activity feed, as old `Activity.to_dict`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ActivityEntry {
    pub id: i64,
    pub user_id: i64,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: i64,
    pub entity_name: Option<String>,
    pub description: Option<String>,
    #[ts(type = "unknown | null")]
    pub extra_data: Option<Value>,
    /// The same value as `extra_data`, kept for the old screens.
    #[ts(type = "unknown | null")]
    pub metadata: Option<Value>,
    pub created_at: Instant,
}

/// One row of the audit log, as old `AuditLog.to_dict`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AuditLogEntry {
    pub id: i64,
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub entity_type: String,
    pub entity_id: i64,
    pub entity_name: Option<String>,
    pub action: String,
    pub field_name: Option<String>,
    #[ts(type = "unknown | null")]
    pub old_value: Option<Value>,
    #[ts(type = "unknown | null")]
    pub new_value: Option<Value>,
    pub change_description: Option<String>,
    pub reason: Option<String>,
    #[ts(type = "unknown | null")]
    pub entity_metadata: Option<Value>,
    #[ts(type = "unknown | null")]
    pub full_old_state: Option<Value>,
    #[ts(type = "unknown | null")]
    pub full_new_state: Option<Value>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub request_path: Option<String>,
    pub created_at: Instant,
}

/// Filters shared by the activity list and the feed.
#[derive(Debug, Clone, Default)]
pub struct ActivityFilter {
    /// Set for a person who may only see their own rows.
    pub only_user: Option<i64>,
    pub user_id: Option<i64>,
    pub entity_type: Option<String>,
    pub action: Option<String>,
    pub start: Option<Instant>,
    pub end: Option<Instant>,
}

#[derive(Debug, Default)]
struct Where {
    clauses: Vec<String>,
    values: Vec<Sql>,
}

impl Where {
    fn push(&mut self, clause: &str, value: Sql) {
        self.clauses.push(clause.to_owned());
        self.values.push(value);
    }

    fn sql(&self) -> String {
        if self.clauses.is_empty() {
            "1=1".to_owned()
        } else {
            self.clauses.join(" AND ")
        }
    }
}

/// JSON text to a value; text that is not JSON stays a string (old `_decode_value`).
pub fn decode_value(text: Option<String>) -> Option<Value> {
    let text = text?;
    Some(serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

fn activities_where(filter: &ActivityFilter) -> Where {
    let mut w = Where::default();
    if let Some(id) = filter.only_user {
        w.push("a.user_id = ?", Sql::Integer(id));
    } else if let Some(id) = filter.user_id {
        w.push("a.user_id = ?", Sql::Integer(id));
    }
    if let Some(t) = filter.entity_type.as_deref() {
        w.push("a.entity_type = ?", Sql::Text(t.to_owned()));
    }
    if let Some(a) = filter.action.as_deref() {
        w.push("a.action = ?", Sql::Text(a.to_owned()));
    }
    if let Some(start) = filter.start {
        w.push("a.created_at >= ?", Sql::Text(start.to_string()));
    }
    if let Some(end) = filter.end {
        w.push("a.created_at <= ?", Sql::Text(end.to_string()));
    }
    w
}

const ACTIVITY_SELECT: &str = "SELECT a.id, a.user_id, u.username,
        coalesce(nullif(trim(u.full_name), ''), u.username),
        a.action, a.entity_type, a.entity_id, a.entity_name, a.description,
        a.extra_data, a.created_at
    FROM activities a LEFT JOIN users u ON u.id = a.user_id";

fn read_activity(row: &Row) -> twb_core::rusqlite::Result<ActivityEntry> {
    let extra: Option<String> = row.get(9)?;
    let extra_data = decode_value(extra);
    Ok(ActivityEntry {
        id: row.get(0)?,
        user_id: row.get(1)?,
        username: row.get(2)?,
        display_name: row.get(3)?,
        action: row.get(4)?,
        entity_type: row.get(5)?,
        entity_id: row.get(6)?,
        entity_name: row.get(7)?,
        description: row.get(8)?,
        metadata: extra_data.clone(),
        extra_data,
        created_at: row.get(10)?,
    })
}

/// One page of activities, newest first, with the full count of rows that fit.
pub fn page(
    r: &Reader,
    filter: &ActivityFilter,
    page: u32,
    per_page: u32,
) -> Result<(Vec<ActivityEntry>, i64)> {
    let w = activities_where(filter);
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM activities a WHERE {}", w.sql()),
        params_from_iter(w.values.iter()),
        |x| x.get(0),
    )?;
    let offset = i64::from(page.saturating_sub(1)) * i64::from(per_page);
    let sql = format!(
        "{ACTIVITY_SELECT} WHERE {} ORDER BY a.created_at DESC, a.id DESC LIMIT ? OFFSET ?",
        w.sql()
    );
    let mut values = w.values;
    values.push(Sql::Integer(i64::from(per_page)));
    values.push(Sql::Integer(offset));
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(values.iter()), read_activity)?;
    Ok((rows.collect::<twb_core::rusqlite::Result<_>>()?, total))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserActivity {
    pub username: String,
    pub display_name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ActivityStats {
    pub total_activities: i64,
    pub entity_counts: BTreeMap<String, i64>,
    pub action_counts: BTreeMap<String, i64>,
    pub user_activity: Vec<UserActivity>,
    pub period_days: i64,
}

/// Counts since `since`; `only_user` limits all counts to one person and leaves `user_activity` empty.
pub fn stats(
    r: &Reader,
    only_user: Option<i64>,
    since: Instant,
    days: i64,
) -> Result<ActivityStats> {
    let filter = ActivityFilter {
        only_user,
        ..ActivityFilter::default()
    };
    let mut w = activities_where(&filter);
    w.push("a.created_at >= ?", Sql::Text(since.to_string()));
    let sql = w.sql();

    let total_activities: i64 = r.query_row(
        &format!("SELECT count(*) FROM activities a WHERE {sql}"),
        params_from_iter(w.values.iter()),
        |x| x.get(0),
    )?;

    let mut entity_counts = BTreeMap::new();
    {
        let mut q = r.prepare(&format!(
            "SELECT a.entity_type, count(*) FROM activities a WHERE {sql} GROUP BY a.entity_type"
        ))?;
        let rows = q.query_map(params_from_iter(w.values.iter()), |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (key, count) = row?;
            entity_counts.insert(key, count);
        }
    }

    let mut action_counts = BTreeMap::new();
    {
        let mut q = r.prepare(&format!(
            "SELECT a.action, count(*) FROM activities a WHERE {sql} GROUP BY a.action"
        ))?;
        let rows = q.query_map(params_from_iter(w.values.iter()), |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (key, count) = row?;
            action_counts.insert(key, count);
        }
    }

    let mut user_activity = Vec::new();
    if only_user.is_none() {
        let mut q = r.prepare(
            "SELECT u.username, coalesce(nullif(trim(u.full_name), ''), u.username), count(*)
             FROM activities a JOIN users u ON u.id = a.user_id
             WHERE a.created_at >= ? GROUP BY u.id, u.username, u.full_name
             ORDER BY count(*) DESC, u.username ASC LIMIT 10",
        )?;
        let rows = q.query_map([since], |x| {
            Ok(UserActivity {
                username: x.get(0)?,
                display_name: x.get(1)?,
                count: x.get(2)?,
            })
        })?;
        user_activity = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    }

    Ok(ActivityStats {
        total_activities,
        entity_counts,
        action_counts,
        user_activity,
        period_days: days,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimelineEntry {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub action: String,
    pub description: String,
    pub created_at: Instant,
}

/// The activities of the last days for the dashboard timeline, newest first.
pub fn timeline(
    r: &Reader,
    only_user: Option<i64>,
    since: Instant,
    limit: i64,
) -> Result<Vec<TimelineEntry>> {
    let filter = ActivityFilter {
        only_user,
        ..ActivityFilter::default()
    };
    let mut w = activities_where(&filter);
    w.push("a.created_at >= ?", Sql::Text(since.to_string()));
    w.values.push(Sql::Integer(limit));
    let sql = format!(
        "SELECT a.id, coalesce(a.entity_type, 'default'), coalesce(a.action, 'unknown'),
                coalesce(a.description, 'Activity'), a.created_at
         FROM activities a WHERE {} ORDER BY a.created_at DESC, a.id DESC LIMIT ?",
        w.sql()
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(w.values.iter()), |x| {
        Ok(TimelineEntry {
            id: x.get(0)?,
            kind: x.get(1)?,
            action: x.get(2)?,
            description: x.get(3)?,
            created_at: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The entity types and actions that appear in the activity feed, for the filters.
pub fn distinct_types_and_actions(r: &Reader) -> Result<(Vec<String>, Vec<String>)> {
    let entities = r
        .prepare("SELECT DISTINCT entity_type FROM activities WHERE entity_type IS NOT NULL AND entity_type <> '' ORDER BY entity_type")?
        .query_map([], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<Vec<String>>>()?;
    let actions = r
        .prepare("SELECT DISTINCT action FROM activities WHERE action IS NOT NULL AND action <> '' ORDER BY action")?
        .query_map([], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<Vec<String>>>()?;
    Ok((entities, actions))
}

/// One activity in the "all my data" export of the old program (`_activity_to_dict`).
#[derive(Debug, Clone, Serialize)]
pub struct ActivityExport {
    pub id: i64,
    pub user_id: i64,
    pub action: String,
    pub details: Option<String>,
    pub created_at: Instant,
}

/// The activities of one person for the export area.
pub fn export_of_user(r: &Reader, user_id: i64) -> Result<Vec<ActivityExport>> {
    let mut q = r.prepare(
        "SELECT id, user_id, action, description, created_at FROM activities WHERE user_id = ?1 ORDER BY created_at, id",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(ActivityExport {
            id: x.get(0)?,
            user_id: x.get(1)?,
            action: x.get(2)?,
            details: x.get(3)?,
            created_at: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Filters of the audit log.
#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub entity_type: Option<String>,
    pub entity_id: Option<i64>,
    pub user_id: Option<i64>,
    pub action: Option<String>,
    pub since: Option<Instant>,
}

fn audit_where(filter: &AuditFilter) -> Where {
    let mut w = Where::default();
    if let Some(t) = filter.entity_type.as_deref() {
        w.push("l.entity_type = ?", Sql::Text(t.to_owned()));
    }
    if let Some(id) = filter.entity_id {
        w.push("l.entity_id = ?", Sql::Integer(id));
    }
    if let Some(id) = filter.user_id {
        w.push("l.user_id = ?", Sql::Integer(id));
    }
    if let Some(a) = filter.action.as_deref() {
        w.push("l.action = ?", Sql::Text(a.to_owned()));
    }
    if let Some(since) = filter.since {
        w.push("l.created_at >= ?", Sql::Text(since.to_string()));
    }
    w
}

const AUDIT_COLUMNS: &str = "l.id, l.user_id, u.username,
        coalesce(nullif(trim(u.full_name), ''), u.username),
        l.entity_type, l.entity_id, l.entity_name, l.action, l.field_name,
        l.old_value, l.new_value, l.change_description, l.reason, l.entity_metadata,
        l.full_old_state, l.full_new_state, l.ip_address, l.user_agent, l.request_path, l.created_at";

fn decoded(r: &Reader, text: Option<String>, user: &User) -> Option<Value> {
    let mut value = decode_value(text)?;
    r.hide_money(&mut value, user);
    Some(value)
}

fn read_audit(r: &Reader, row: &Row, user: &User) -> twb_core::rusqlite::Result<AuditLogEntry> {
    let old_value = decoded(r, row.get::<_, Option<String>>(9)?, user);
    let new_value = decoded(r, row.get::<_, Option<String>>(10)?, user);
    let entity_metadata = decoded(r, row.get::<_, Option<String>>(13)?, user);
    let full_old_state = decoded(r, row.get::<_, Option<String>>(14)?, user);
    let full_new_state = decoded(r, row.get::<_, Option<String>>(15)?, user);
    Ok(AuditLogEntry {
        id: row.get(0)?,
        user_id: row.get(1)?,
        username: row.get(2)?,
        display_name: row.get(3)?,
        entity_type: row.get(4)?,
        entity_id: row.get(5)?,
        entity_name: row.get(6)?,
        action: row.get(7)?,
        field_name: row.get(8)?,
        old_value,
        new_value,
        change_description: row.get(11)?,
        reason: row.get(12)?,
        entity_metadata,
        full_old_state,
        full_new_state,
        ip_address: row.get(16)?,
        user_agent: row.get(17)?,
        request_path: row.get(18)?,
        created_at: row.get(19)?,
    })
}

/// One page of audit logs, newest first, with the full count of rows that fit.
pub fn audit_page(
    r: &Reader,
    user: &User,
    filter: &AuditFilter,
    page: u32,
    per_page: u32,
) -> Result<(Vec<AuditLogEntry>, i64)> {
    let w = audit_where(filter);
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM audit_logs l WHERE {}", w.sql()),
        params_from_iter(w.values.iter()),
        |x| x.get(0),
    )?;
    let offset = i64::from(page.saturating_sub(1)) * i64::from(per_page);
    let sql = format!(
        "SELECT {AUDIT_COLUMNS} FROM audit_logs l LEFT JOIN users u ON u.id = l.user_id
         WHERE {} ORDER BY l.created_at DESC, l.id DESC LIMIT ? OFFSET ?",
        w.sql()
    );
    let mut values = w.values;
    values.push(Sql::Integer(i64::from(per_page)));
    values.push(Sql::Integer(offset));
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(values.iter()), |row| {
        read_audit(r, row, user)
    })?;
    Ok((rows.collect::<twb_core::rusqlite::Result<_>>()?, total))
}

pub fn audit_get(r: &Reader, user: &User, id: i64) -> Result<AuditLogEntry> {
    let sql = format!(
        "SELECT {AUDIT_COLUMNS} FROM audit_logs l LEFT JOIN users u ON u.id = l.user_id WHERE l.id = ?1"
    );
    r.query_row(&sql, [id], |row| read_audit(r, row, user))
        .optional()?
        .ok_or_else(|| Error::not_found("Audit log entry not found"))
}

/// The number of logs and the newest five.
pub fn audit_status(r: &Reader, user: &User) -> Result<(i64, Vec<AuditLogEntry>)> {
    let total: i64 = r.query_row("SELECT count(*) FROM audit_logs", [], |x| x.get(0))?;
    let sql = format!(
        "SELECT {AUDIT_COLUMNS} FROM audit_logs l LEFT JOIN users u ON u.id = l.user_id
         ORDER BY l.created_at DESC, l.id DESC LIMIT 5"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map([], |row| read_audit(r, row, user))?;
    Ok((total, rows.collect::<twb_core::rusqlite::Result<_>>()?))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AuditUserChoice {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

/// The values that the filters of the audit log page offer.
pub struct AuditChoices {
    pub entity_types: Vec<String>,
    pub users: Vec<AuditUserChoice>,
    pub entity_ids: Vec<i64>,
}

pub fn audit_choices(r: &Reader) -> Result<AuditChoices> {
    let entity_types = r
        .prepare("SELECT DISTINCT entity_type FROM audit_logs WHERE entity_type IS NOT NULL AND entity_type <> '' ORDER BY entity_type")?
        .query_map([], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<Vec<String>>>()?;
    let users = r
        .prepare(
            "SELECT DISTINCT u.id, u.username, coalesce(nullif(trim(u.full_name), ''), u.username)
             FROM users u JOIN audit_logs l ON l.user_id = u.id ORDER BY u.username",
        )?
        .query_map([], |x| {
            Ok(AuditUserChoice {
                id: x.get(0)?,
                username: x.get(1)?,
                display_name: x.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<AuditUserChoice>>>()?;
    let entity_ids = r
        .prepare("SELECT DISTINCT entity_id FROM audit_logs ORDER BY entity_id DESC LIMIT 500")?
        .query_map([], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<Vec<i64>>>()?;
    Ok(AuditChoices {
        entity_types,
        users,
        entity_ids,
    })
}

// ---------------------------------------------------------------------------- pending activities

/// One activity from ActivityWatch that waits for review, as the old `PendingActivity.to_dict`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PendingActivity {
    pub id: i64,
    pub user_id: i64,
    pub aw_bucket: Option<String>,
    pub app_name: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub started_at: Instant,
    pub duration_seconds: i64,
    pub matched_rule_id: Option<i64>,
    pub suggested_project_id: Option<i64>,
    pub suggested_task_id: Option<i64>,
    pub suggested_billable: bool,
    pub external_uid: Option<String>,
    pub status: String,
    pub notes: Option<String>,
    pub created_at: Instant,
}

/// A new row for the review queue. With `external_uid` set, the same person gets one row only.
#[derive(Debug, Clone)]
pub struct NewPendingActivity {
    pub user_id: i64,
    pub aw_bucket: Option<String>,
    pub app_name: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub started_at: Instant,
    pub duration_seconds: i64,
    pub matched_rule_id: Option<i64>,
    pub suggested_project_id: Option<i64>,
    pub suggested_task_id: Option<i64>,
    pub suggested_billable: bool,
    pub external_uid: Option<String>,
    pub notes: Option<String>,
}

const PENDING_COLUMNS: &str = "id, user_id, aw_bucket, app_name, title, url, started_at, duration_seconds,
    matched_rule_id, suggested_project_id, suggested_task_id, suggested_billable, external_uid, status,
    notes, created_at";

fn pending_from_row(x: &Row) -> twb_core::rusqlite::Result<PendingActivity> {
    Ok(PendingActivity {
        id: x.get(0)?,
        user_id: x.get(1)?,
        aw_bucket: x.get(2)?,
        app_name: x.get(3)?,
        title: x.get(4)?,
        url: x.get(5)?,
        started_at: x.get(6)?,
        duration_seconds: x.get(7)?,
        matched_rule_id: x.get(8)?,
        suggested_project_id: x.get(9)?,
        suggested_task_id: x.get(10)?,
        suggested_billable: x.get(11)?,
        external_uid: x.get(12)?,
        status: x.get(13)?,
        notes: x.get(14)?,
        created_at: x.get(15)?,
    })
}

/// The waiting activities of one person, newest first, at most 200.
pub fn pending_inbox(r: &Reader, user_id: i64) -> Result<Vec<PendingActivity>> {
    let mut q = r.prepare(&format!(
        "SELECT {PENDING_COLUMNS} FROM pending_activities
         WHERE user_id = ?1 AND status = 'pending' ORDER BY started_at DESC, id DESC LIMIT 200"
    ))?;
    let rows = q.query_map([user_id], pending_from_row)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// One row of the review queue, by id.
pub fn find_pending(r: &Reader, id: i64) -> Result<Option<PendingActivity>> {
    Ok(r.query_row(
        &format!("SELECT {PENDING_COLUMNS} FROM pending_activities WHERE id = ?1"),
        [id],
        pending_from_row,
    )
    .optional()?)
}

/// Adds a row to the review queue. Returns false when the same person already has a row with this
/// `external_uid`.
pub fn queue_pending(tx: &Tx, new: NewPendingActivity) -> Result<bool> {
    if let Some(uid) = new.external_uid.as_deref() {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM pending_activities WHERE user_id = ?1 AND external_uid = ?2",
                twb_core::rusqlite::params![new.user_id, uid],
                |x| x.get(0),
            )
            .optional()?;
        if existing.is_some() {
            return Ok(false);
        }
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO pending_activities (user_id, aw_bucket, app_name, title, url, started_at,
             duration_seconds, matched_rule_id, suggested_project_id, suggested_task_id,
             suggested_billable, external_uid, status, notes, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'pending', ?13, ?14)",
        twb_core::rusqlite::params![
            new.user_id,
            new.aw_bucket,
            new.app_name,
            new.title,
            new.url,
            new.started_at,
            new.duration_seconds,
            new.matched_rule_id,
            new.suggested_project_id,
            new.suggested_task_id,
            new.suggested_billable,
            new.external_uid,
            new.notes,
            now
        ],
    )?;
    Ok(true)
}

/// Clears the rule of every waiting row that points at this rule, before the rule is deleted.
pub fn clear_pending_rule(tx: &Tx, rule_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE pending_activities SET matched_rule_id = NULL WHERE matched_rule_id = ?1",
        [rule_id],
    )?;
    Ok(())
}

/// Marks one waiting row approved or discarded, with a log entry. Only the owner or an admin may.
pub fn set_pending_status(tx: &Tx, user: &User, id: i64, status: &str) -> Result<PendingActivity> {
    if !matches!(status, "approved" | "discarded") {
        return Err(Error::internal("unknown pending activity status"));
    }
    let item = find_pending(tx, id)?.ok_or_else(|| Error::not_found("Activity not found"))?;
    if item.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Activity not found"));
    }
    if item.status != "pending" {
        return Err(Error::conflict(
            "This activity is no longer waiting for review.",
        ));
    }
    tx.execute(
        "UPDATE pending_activities SET status = ?2 WHERE id = ?1",
        twb_core::rusqlite::params![id, status],
    )?;
    let updated = find_pending(tx, id)?.ok_or_else(|| Error::internal("activity vanished"))?;
    tx.log(
        Change::updated(
            "pending_activity",
            id,
            item.app_name
                .clone()
                .unwrap_or_else(|| "Activity".to_owned()),
        )
        .before(&item)
        .after(&updated),
    )?;
    Ok(updated)
}
