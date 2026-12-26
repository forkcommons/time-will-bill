//! Reading and writing the tables of badges and leaderboards (`badges`, `user_badges`,
//! `leaderboards`, `leaderboard_entries`). The old program: app/models/gamification.py,
//! app/services/gamification_service.py, app/routes/gamification.py.

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::types::Value as SqlValue;
use twb_core::rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use twb_core::{App, Audience, Change, Dec4, Error, Event, Instant, Reader, Result, Tx};

use crate::rules;

// ---------------------------------------------------------------------------
// Types sent to the screens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Badge {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub badge_type: String,
    pub criteria: Value,
    pub points: i64,
    pub rarity: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserBadge {
    pub id: i64,
    pub user_id: i64,
    pub badge_id: i64,
    pub badge: Badge,
    pub earned_at: Instant,
    pub progress: i64,
    #[serde(rename = "metadata")]
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CatalogBadge {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub badge_type: String,
    pub criteria: Value,
    pub points: i64,
    pub rarity: String,
    pub is_active: bool,
    pub earned: bool,
    pub earned_at: Option<Instant>,
    pub progress: i64,
    pub current: Option<Dec4>,
    pub target: Option<Dec4>,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Leaderboard {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub leaderboard_type: String,
    pub period: String,
    pub scope: Option<String>,
    pub config: Option<Value>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct EntryUser {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LeaderboardEntry {
    pub id: i64,
    pub leaderboard_id: i64,
    pub user_id: i64,
    pub rank: i64,
    pub score: Dec4,
    pub period_start: Instant,
    pub period_end: Instant,
    pub user: Option<EntryUser>,
}

// ---------------------------------------------------------------------------
// Badges
// ---------------------------------------------------------------------------

fn parse_json(text: Option<String>) -> Value {
    text.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}))
}

fn read_badge(row: &Row) -> twb_core::rusqlite::Result<Badge> {
    let criteria: Option<String> = row.get(5)?;
    Ok(Badge {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        icon: row.get(3)?,
        badge_type: row.get(4)?,
        criteria: parse_json(criteria),
        points: row.get(6)?,
        rarity: row.get(7)?,
        is_active: row.get(8)?,
    })
}

const BADGE_COLUMNS: &str =
    "id, name, description, icon, badge_type, criteria, points, rarity, is_active";

pub fn badge_by_id(r: &Connection, id: i64) -> Result<Option<Badge>> {
    Ok(r.query_row(
        &format!("SELECT {BADGE_COLUMNS} FROM badges WHERE id = ?1"),
        [id],
        read_badge,
    )
    .optional()?)
}

/// Active badges in the order of the badge list: fewest points first.
pub fn active_badges(r: &Connection) -> Result<Vec<Badge>> {
    let mut q = r.prepare(&format!(
        "SELECT {BADGE_COLUMNS} FROM badges WHERE is_active = 1 ORDER BY points ASC, name ASC, id ASC"
    ))?;
    let rows = q.query_map([], read_badge)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Every badge, active or not, by name (the admin page).
pub fn all_badges(r: &Connection) -> Result<Vec<Badge>> {
    let mut q = r.prepare(&format!(
        "SELECT {BADGE_COLUMNS} FROM badges ORDER BY name ASC, id ASC"
    ))?;
    let rows = q.query_map([], read_badge)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------------------
// The criteria of a badge
// ---------------------------------------------------------------------------

fn number(criteria: &Value, key: &str) -> Dec4 {
    match criteria.get(key) {
        Some(Value::Number(n)) => Dec4::parse(&n.to_string()).unwrap_or(Dec4::ZERO),
        Some(Value::String(s)) => Dec4::parse(s.trim()).unwrap_or(Dec4::ZERO),
        _ => Dec4::ZERO,
    }
}

fn bound(criteria: &Value, key: &str) -> Option<String> {
    match criteria.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Some(Value::Number(n)) if n.as_i64() != Some(0) && n.as_f64() != Some(0.0) => {
            Some(n.to_string())
        }
        _ => None,
    }
}

/// `_get_total_hours`: billable entries that ended, in the days of the criteria.
fn total_hours(r: &Connection, user_id: i64, criteria: &Value) -> Result<Dec4> {
    let mut sql = String::from(
        "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND billable = 1 AND end_time IS NOT NULL",
    );
    let mut values: Vec<SqlValue> = vec![SqlValue::Integer(user_id)];
    if let Some(from) = bound(criteria, "date_from") {
        sql.push_str(" AND start_time >= ?");
        values.push(SqlValue::Text(from));
    }
    if let Some(to) = bound(criteria, "date_to") {
        sql.push_str(" AND start_time <= ?");
        values.push(SqlValue::Text(to));
    }
    let seconds: i64 = r.query_row(&sql, params_from_iter(values.iter()), |x| x.get(0))?;
    Dec4::hours_from_seconds(seconds)
}

/// `_get_completed_tasks`: done tasks of the person as an assignee.
fn completed_tasks(r: &Connection, user_id: i64, criteria: &Value) -> Result<i64> {
    let mut sql = String::from(
        "SELECT count(*) FROM tasks t JOIN task_assignees a ON a.task_id = t.id
         WHERE t.status = 'done' AND a.user_id = ?1",
    );
    let mut values: Vec<SqlValue> = vec![SqlValue::Integer(user_id)];
    if let Some(from) = bound(criteria, "date_from") {
        sql.push_str(" AND t.updated_at >= ?");
        values.push(SqlValue::Text(from));
    }
    if let Some(to) = bound(criteria, "date_to") {
        sql.push_str(" AND t.updated_at <= ?");
        values.push(SqlValue::Text(to));
    }
    Ok(r.query_row(&sql, params_from_iter(values.iter()), |x| x.get(0))?)
}

/// `_get_completed_projects`: archived projects the person has tracked time on.
fn completed_projects(r: &Connection, user_id: i64, criteria: &Value) -> Result<i64> {
    let mut sql = String::from(
        "SELECT count(DISTINCT p.id) FROM projects p JOIN time_entries t ON t.project_id = p.id
         WHERE p.status = 'archived' AND t.user_id = ?1",
    );
    let mut values: Vec<SqlValue> = vec![SqlValue::Integer(user_id)];
    if let Some(from) = bound(criteria, "date_from") {
        sql.push_str(" AND p.updated_at >= ?");
        values.push(SqlValue::Text(from));
    }
    if let Some(to) = bound(criteria, "date_to") {
        sql.push_str(" AND p.updated_at <= ?");
        values.push(SqlValue::Text(to));
    }
    Ok(r.query_row(&sql, params_from_iter(values.iter()), |x| x.get(0))?)
}

/// `_get_streak`: the days in a row up to today with a time entry; at most 365 days.
fn streak(r: &Connection, user_id: i64, today: twb_core::Date) -> Result<i64> {
    let mut days = 0;
    for back in 0..365 {
        let date = today.add_days(-back).to_string();
        let found: i64 = r.query_row(
            "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND date(start_time) = ?2",
            params![user_id, date],
            |x| x.get(0),
        )?;
        if found > 0 {
            days += 1;
        } else {
            break;
        }
    }
    Ok(days)
}

pub fn user_streak(r: &Connection, user_id: i64, today: twb_core::Date) -> Result<i64> {
    streak(r, user_id, today)
}

/// `_check_badge_criteria`.
fn criteria_met(
    r: &Connection,
    user_id: i64,
    badge: &Badge,
    event_type: &str,
    today: twb_core::Date,
) -> Result<bool> {
    let criteria = &badge.criteria;
    match criteria.get("type").and_then(Value::as_str).unwrap_or("") {
        "time_tracked" => {
            Ok(total_hours(r, user_id, criteria)? >= number(criteria, "target_hours"))
        }
        "tasks_completed" => Ok(Dec4::from_int(completed_tasks(r, user_id, criteria)?)?
            >= number(criteria, "target_count")),
        "streak" => {
            Ok(Dec4::from_int(streak(r, user_id, today)?)? >= number(criteria, "target_days"))
        }
        "projects_completed" => Ok(Dec4::from_int(completed_projects(r, user_id, criteria)?)?
            >= number(criteria, "target_count")),
        "milestone" => Ok(
            match criteria.get("milestone_type").and_then(Value::as_str) {
                Some("first_time_entry") => event_type == "time_entry_created",
                Some("first_task") => event_type == "task_completed",
                Some("first_project") => event_type == "project_created",
                Some("first_invoice") => event_type == "invoice_created",
                _ => false,
            },
        ),
        _ => Ok(false),
    }
}

fn progress_percent(current: Dec4, target: Dec4) -> Result<i64> {
    if target <= Dec4::ZERO {
        return Ok(if current > Dec4::ZERO { 100 } else { 0 });
    }
    let percent = current.percent_of(target, 0)?;
    Ok((percent.raw() / 10_000).clamp(0, 100))
}

struct Progress {
    progress: i64,
    current: Dec4,
    target: Dec4,
    unit: Option<String>,
}

/// `_progress_for_badge`.
fn progress_for(
    r: &Connection,
    user_id: i64,
    badge: &Badge,
    today: twb_core::Date,
) -> Result<Progress> {
    let criteria = &badge.criteria;
    let (current, target, unit): (Dec4, Dec4, Option<&str>) =
        match criteria.get("type").and_then(Value::as_str).unwrap_or("") {
            "time_tracked" => (
                total_hours(r, user_id, criteria)?,
                number(criteria, "target_hours"),
                Some("hours"),
            ),
            "tasks_completed" => (
                Dec4::from_int(completed_tasks(r, user_id, criteria)?)?,
                number(criteria, "target_count"),
                Some("tasks"),
            ),
            "streak" => (
                Dec4::from_int(streak(r, user_id, today)?)?,
                number(criteria, "target_days"),
                Some("days"),
            ),
            "projects_completed" => (
                Dec4::from_int(completed_projects(r, user_id, criteria)?)?,
                number(criteria, "target_count"),
                Some("projects"),
            ),
            "milestone" => (Dec4::ZERO, Dec4::from_int(1)?, None),
            _ => {
                return Ok(Progress {
                    progress: 0,
                    current: Dec4::ZERO,
                    target: Dec4::ZERO,
                    unit: None,
                });
            }
        };
    Ok(Progress {
        progress: progress_percent(current, target)?,
        current,
        target,
        unit: unit.map(str::to_owned),
    })
}

// ---------------------------------------------------------------------------
// Earned badges, catalog and points
// ---------------------------------------------------------------------------

const USER_BADGE_SELECT: &str = "SELECT ub.id, ub.user_id, ub.badge_id, ub.earned_at, ub.progress,
    ub.achievement_metadata, b.id, b.name, b.description, b.icon, b.badge_type, b.criteria,
    b.points, b.rarity, b.is_active
  FROM user_badges ub JOIN badges b ON b.id = ub.badge_id";

fn read_user_badge(row: &Row) -> twb_core::rusqlite::Result<UserBadge> {
    let meta: Option<String> = row.get(5)?;
    let criteria: Option<String> = row.get(11)?;
    Ok(UserBadge {
        id: row.get(0)?,
        user_id: row.get(1)?,
        badge_id: row.get(2)?,
        earned_at: row.get(3)?,
        progress: row.get(4)?,
        metadata: meta.and_then(|t| serde_json::from_str(&t).ok()),
        badge: Badge {
            id: row.get(6)?,
            name: row.get(7)?,
            description: row.get(8)?,
            icon: row.get(9)?,
            badge_type: row.get(10)?,
            criteria: parse_json(criteria),
            points: row.get(12)?,
            rarity: row.get(13)?,
            is_active: row.get(14)?,
        },
    })
}

/// `get_user_badges`: the badges the person earned, newest first.
pub fn user_badges(r: &Connection, user_id: i64) -> Result<Vec<UserBadge>> {
    let mut q = r.prepare(&format!(
        "{USER_BADGE_SELECT} WHERE ub.user_id = ?1 ORDER BY ub.earned_at DESC, ub.id DESC"
    ))?;
    let rows = q.query_map([user_id], read_user_badge)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// `get_user_points`: the points of all earned badges.
pub fn user_points(r: &Connection, user_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT coalesce(sum(b.points), 0) FROM user_badges ub JOIN badges b ON b.id = ub.badge_id
         WHERE ub.user_id = ?1",
        [user_id],
        |x| x.get(0),
    )?)
}

/// `get_badge_catalog`: active badges with earned state and live progress.
pub fn badge_catalog(
    r: &Connection,
    user_id: i64,
    today: twb_core::Date,
) -> Result<Vec<CatalogBadge>> {
    let earned: Vec<(i64, Instant)> = {
        let mut q = r.prepare(
            "SELECT badge_id, earned_at FROM user_badges WHERE user_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([user_id], |x| Ok((x.get(0)?, x.get(1)?)))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut catalog = Vec::new();
    for badge in active_badges(r)? {
        let earned_at = earned
            .iter()
            .find(|(badge_id, _)| *badge_id == badge.id)
            .map(|(_, at)| *at);
        let item = if let Some(at) = earned_at {
            CatalogBadge {
                id: badge.id,
                name: badge.name,
                description: badge.description,
                icon: badge.icon,
                badge_type: badge.badge_type,
                criteria: badge.criteria,
                points: badge.points,
                rarity: badge.rarity,
                is_active: badge.is_active,
                earned: true,
                earned_at: Some(at),
                progress: 100,
                current: None,
                target: None,
                unit: None,
            }
        } else {
            let progress = progress_for(r, user_id, &badge, today)?;
            CatalogBadge {
                id: badge.id,
                name: badge.name,
                description: badge.description,
                icon: badge.icon,
                badge_type: badge.badge_type,
                criteria: badge.criteria,
                points: badge.points,
                rarity: badge.rarity,
                is_active: badge.is_active,
                earned: false,
                earned_at: None,
                progress: progress.progress,
                current: Some(progress.current),
                target: Some(progress.target),
                unit: progress.unit,
            }
        };
        catalog.push(item);
    }
    Ok(catalog)
}

// ---------------------------------------------------------------------------
// Default badges and the weekly hours board
// ---------------------------------------------------------------------------

const DEFAULT_BADGES: [(&str, &str, &str, &str, &str, i64, &str); 8] = [
    (
        "First Entry",
        "Log your first time entry",
        "fa-play",
        "milestone",
        r#"{"type":"milestone","milestone_type":"first_time_entry"}"#,
        10,
        "common",
    ),
    (
        "10 Hours Tracked",
        "Track 10 billable hours",
        "fa-clock",
        "achievement",
        r#"{"type":"time_tracked","target_hours":10}"#,
        25,
        "common",
    ),
    (
        "100 Hours Tracked",
        "Track 100 billable hours",
        "fa-trophy",
        "achievement",
        r#"{"type":"time_tracked","target_hours":100}"#,
        100,
        "rare",
    ),
    (
        "7-Day Streak",
        "Log time 7 days in a row",
        "fa-fire",
        "streak",
        r#"{"type":"streak","target_days":7}"#,
        50,
        "rare",
    ),
    (
        "First Task",
        "Complete your first task",
        "fa-check",
        "milestone",
        r#"{"type":"milestone","milestone_type":"first_task"}"#,
        15,
        "common",
    ),
    (
        "First Invoice",
        "Create your first invoice",
        "fa-file-invoice",
        "milestone",
        r#"{"type":"milestone","milestone_type":"first_invoice"}"#,
        20,
        "common",
    ),
    (
        "Task Master",
        "Complete 25 tasks",
        "fa-tasks",
        "achievement",
        r#"{"type":"tasks_completed","target_count":25}"#,
        75,
        "epic",
    ),
    (
        "Project Closer",
        "Complete a project",
        "fa-flag-checkered",
        "achievement",
        r#"{"type":"projects_completed","target_count":1}"#,
        40,
        "rare",
    ),
];

pub fn defaults_needed(r: &Connection) -> Result<bool> {
    let badges: i64 = r.query_row("SELECT count(*) FROM badges", [], |x| x.get(0))?;
    let boards: i64 = r.query_row(
        "SELECT count(*) FROM leaderboards WHERE name = 'Weekly Hours'",
        [],
        |x| x.get(0),
    )?;
    Ok(badges == 0 || boards == 0)
}

/// `ensure_default_gamification_data`: the eight badges and the weekly hours board, once. Safe to
/// run twice.
pub fn ensure_defaults(tx: &Tx) -> Result<()> {
    let now = tx.now();
    let badges: i64 = tx.query_row("SELECT count(*) FROM badges", [], |x| x.get(0))?;
    if badges == 0 {
        for (name, description, icon, badge_type, criteria, points, rarity) in DEFAULT_BADGES {
            tx.execute(
                "INSERT INTO badges (name, description, icon, badge_type, criteria, points, rarity,
                     is_active, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8)",
                params![
                    name,
                    description,
                    icon,
                    badge_type,
                    criteria,
                    points,
                    rarity,
                    now
                ],
            )?;
            let id = tx.last_insert_rowid();
            tx.log(Change::created("badge", id, name))?;
        }
    }
    let boards: i64 = tx.query_row(
        "SELECT count(*) FROM leaderboards WHERE name = 'Weekly Hours'",
        [],
        |x| x.get(0),
    )?;
    if boards == 0 {
        tx.execute(
            "INSERT INTO leaderboards (name, description, leaderboard_type, period, scope, config,
                 is_active, created_at, updated_at)
             VALUES ('Weekly Hours', 'Hours tracked this week', 'time_tracked', 'weekly', 'global', NULL,
                 1, ?1, ?1)",
            [now],
        )?;
        let id = tx.last_insert_rowid();
        tx.log(Change::created("leaderboard", id, "Weekly Hours"))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Awarding badges on the events of the other areas
// ---------------------------------------------------------------------------

/// `check_and_award_badges`: award every active badge the person now meets. Safe to run twice.
pub fn award_badges(tx: &Tx, user_id: i64, event_type: &str) -> Result<Vec<Badge>> {
    let today = tx.today()?;
    let badges = active_badges(tx)?;
    let now = tx.now();
    let mut awarded = Vec::new();
    for badge in badges {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM user_badges WHERE user_id = ?1 AND badge_id = ?2",
                params![user_id, badge.id],
                |x| x.get(0),
            )
            .optional()?;
        if exists.is_some() {
            continue;
        }
        if criteria_met(tx, user_id, &badge, event_type, today)? {
            tx.execute(
                "INSERT INTO user_badges (user_id, badge_id, earned_at, progress, achievement_metadata)
                 VALUES (?1, ?2, ?3, 100, NULL)",
                params![user_id, badge.id, now],
            )?;
            let id = tx.last_insert_rowid();
            tx.log(
                Change::created("user_badge", id, &badge.name)
                    .after(&json!({"user_id": user_id, "badge_id": badge.id})),
            )?;
            tx.event_for(
                "badge.awarded",
                json!({
                    "id": id,
                    "user_id": user_id,
                    "badge_id": badge.id,
                    "name": badge.name,
                    "points": badge.points,
                }),
                &Audience::new().user(user_id),
            )?;
            awarded.push(badge);
        }
    }
    Ok(awarded)
}

/// Listener for the events that gave badges in the old program: a timer stop or a saved entry
/// (`time_entry_created`), a task done, a project made, an invoice made.
pub async fn on_event(app: App, event: Event) -> Result<()> {
    let event_type = match event.name.as_str() {
        "time_entry.stopped" => "time_entry_created",
        "time_entry.created" => {
            let entry_id = event
                .payload
                .get("entry_id")
                .or_else(|| event.payload.get("id"))
                .and_then(Value::as_i64);
            let Some(entry_id) = entry_id else {
                return Ok(());
            };
            let active: Option<bool> = app
                .read(move |r| {
                    Ok(r.query_row(
                        "SELECT end_time IS NULL FROM time_entries WHERE id = ?1",
                        [entry_id],
                        |x| x.get(0),
                    )
                    .optional()?)
                })
                .await?;
            if active.unwrap_or(true) {
                return Ok(());
            }
            "time_entry_created"
        }
        "task.completed" => "task_completed",
        "project.created" => "project_created",
        "invoice.created" => "invoice_created",
        _ => return Ok(()),
    };
    let user_id = event
        .payload
        .get("user_id")
        .and_then(Value::as_i64)
        .or(event.actor_id);
    let Some(user_id) = user_id else {
        return Ok(());
    };
    app.write(move |tx| award_badges(tx, user_id, event_type).map(|_| ()))
        .await
}

// ---------------------------------------------------------------------------
// Leaderboards and scores
// ---------------------------------------------------------------------------

fn read_board(row: &Row) -> twb_core::rusqlite::Result<Leaderboard> {
    let config: Option<String> = row.get(6)?;
    Ok(Leaderboard {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        leaderboard_type: row.get(3)?,
        period: row.get(4)?,
        scope: row.get(5)?,
        config: config.and_then(|t| serde_json::from_str(&t).ok()),
        is_active: row.get(7)?,
    })
}

const BOARD_COLUMNS: &str =
    "id, name, description, leaderboard_type, period, scope, config, is_active";

pub fn board_by_id(r: &Connection, id: i64) -> Result<Option<Leaderboard>> {
    Ok(r.query_row(
        &format!("SELECT {BOARD_COLUMNS} FROM leaderboards WHERE id = ?1"),
        [id],
        read_board,
    )
    .optional()?)
}

pub fn active_boards(r: &Connection) -> Result<Vec<Leaderboard>> {
    let mut q = r.prepare(&format!(
        "SELECT {BOARD_COLUMNS} FROM leaderboards WHERE is_active = 1 ORDER BY name ASC, id ASC"
    ))?;
    let rows = q.query_map([], read_board)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The first active board in the order of the old API (`filter_by(is_active=True).first()`).
pub fn first_active_board(r: &Connection) -> Result<Option<Leaderboard>> {
    Ok(r.query_row(
        &format!(
            "SELECT {BOARD_COLUMNS} FROM leaderboards WHERE is_active = 1 ORDER BY id ASC LIMIT 1"
        ),
        [],
        read_board,
    )
    .optional()?)
}

pub fn all_boards(r: &Connection) -> Result<Vec<Leaderboard>> {
    let mut q = r.prepare(&format!(
        "SELECT {BOARD_COLUMNS} FROM leaderboards ORDER BY name ASC, id ASC"
    ))?;
    let rows = q.query_map([], read_board)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn period_dates(r: &Reader, period: &str) -> Result<(Instant, Instant)> {
    let tz = r.office_zone()?;
    let today = r.today()?;
    rules::period_dates(today, tz, r.now(), period)
}

/// `_calculate_scores`: (user id, score) in the order of the ranking (highest first).
pub fn calculate_scores(
    r: &Reader,
    leaderboard_type: &str,
    start: Instant,
    end: Instant,
) -> Result<Vec<(i64, Dec4)>> {
    let mut scores: Vec<(i64, Dec4)> = Vec::new();
    match leaderboard_type {
        "time_tracked" => {
            let mut q = r.prepare(
                "SELECT user_id, coalesce(sum(duration_seconds), 0) FROM time_entries
                 WHERE start_time >= ?1 AND start_time <= ?2 AND end_time IS NOT NULL
                 GROUP BY user_id",
            )?;
            let rows = q.query_map(params![start, end], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (user_id, seconds) = row?;
                scores.push((user_id, Dec4::hours_from_seconds(seconds)?));
            }
        }
        "tasks_completed" => {
            let mut q = r.prepare(
                "SELECT a.user_id, count(t.id) FROM task_assignees a JOIN tasks t ON t.id = a.task_id
                 WHERE t.status = 'done' AND t.updated_at >= ?1 AND t.updated_at <= ?2
                 GROUP BY a.user_id",
            )?;
            let rows = q.query_map(params![start, end], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (user_id, count) = row?;
                scores.push((user_id, Dec4::from_int(count)?));
            }
        }
        "points" => {
            let mut q = r.prepare(
                "SELECT ub.user_id, coalesce(sum(b.points), 0) FROM user_badges ub
                 JOIN badges b ON b.id = ub.badge_id
                 WHERE ub.earned_at >= ?1 AND ub.earned_at <= ?2
                 GROUP BY ub.user_id",
            )?;
            let rows = q.query_map(params![start, end], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (user_id, points) = row?;
                scores.push((user_id, Dec4::from_int(points)?));
            }
        }
        "streak" => {
            let today = r.today()?;
            let mut q = r.prepare("SELECT id FROM users WHERE is_active = 1 ORDER BY id")?;
            let users: Vec<i64> = q
                .query_map([], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            for user_id in users {
                let days = streak(r, user_id, today)?;
                scores.push((user_id, Dec4::from_int(days)?));
            }
        }
        "projects_completed" => {
            let mut q = r.prepare(
                "SELECT t.user_id, count(DISTINCT p.id) FROM time_entries t
                 JOIN projects p ON p.id = t.project_id
                 WHERE p.status = 'archived' AND t.end_time IS NOT NULL
                   AND p.updated_at >= ?1 AND p.updated_at <= ?2
                 GROUP BY t.user_id",
            )?;
            let rows = q.query_map(params![start, end], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (user_id, count) = row?;
                scores.push((user_id, Dec4::from_int(count)?));
            }
        }
        _ => {}
    }
    scores.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(scores)
}

const ENTRY_SELECT: &str = "SELECT e.id, e.leaderboard_id, e.user_id, e.rank, e.score,
    e.period_start, e.period_end, u.id, u.username, u.full_name, u.avatar_filename
  FROM leaderboard_entries e LEFT JOIN users u ON u.id = e.user_id";

fn avatar_url(stored: Option<&str>) -> Option<String> {
    stored
        .filter(|s| !s.is_empty())
        .map(|s| format!("/api/v1/avatars/{}", s.rsplit('/').next().unwrap_or(s)))
}

fn read_entry(row: &Row) -> twb_core::rusqlite::Result<LeaderboardEntry> {
    let user_id: Option<i64> = row.get(7)?;
    let user = match user_id {
        Some(id) => {
            let username: String = row.get(8)?;
            let full_name: Option<String> = row.get(9)?;
            let display_name = full_name
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| username.clone());
            let avatar: Option<String> = row.get(10)?;
            Some(EntryUser {
                id,
                username,
                display_name,
                avatar_url: avatar_url(avatar.as_deref()),
            })
        }
        None => None,
    };
    Ok(LeaderboardEntry {
        id: row.get(0)?,
        leaderboard_id: row.get(1)?,
        user_id: row.get(2)?,
        rank: row.get(3)?,
        score: row.get(4)?,
        period_start: row.get(5)?,
        period_end: row.get(6)?,
        user,
    })
}

/// `calculate_leaderboard`: compute the scores of the board for its period and save the ranking.
pub fn calculate(tx: &Tx, leaderboard_id: i64) -> Result<Vec<LeaderboardEntry>> {
    let board = board_by_id(tx, leaderboard_id)?
        .ok_or_else(|| Error::not_found("Leaderboard not found"))?;
    let (start, end) = period_dates(tx, &board.period)?;
    let scores = calculate_scores(tx, &board.leaderboard_type, start, end)?;
    tx.execute(
        "DELETE FROM leaderboard_entries WHERE leaderboard_id = ?1 AND period_start = ?2",
        params![leaderboard_id, start],
    )?;
    let now = tx.now();
    for (index, (user_id, score)) in scores.iter().enumerate() {
        tx.execute(
            "INSERT INTO leaderboard_entries (leaderboard_id, user_id, rank, score, period_start,
                 period_end, entry_metadata, calculated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)",
            params![
                leaderboard_id,
                user_id,
                (index + 1) as i64,
                score,
                start,
                end,
                now
            ],
        )?;
    }
    entries_for(tx, leaderboard_id, start, 100)
}

fn entries_for(
    r: &Connection,
    leaderboard_id: i64,
    period_start: Instant,
    limit: i64,
) -> Result<Vec<LeaderboardEntry>> {
    let mut q = r.prepare(&format!(
        "{ENTRY_SELECT} WHERE e.leaderboard_id = ?1 AND e.period_start = ?2
         ORDER BY e.rank ASC, e.id ASC LIMIT ?3"
    ))?;
    let rows = q.query_map(params![leaderboard_id, period_start, limit], read_entry)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// `get_leaderboard`: the saved ranking of the board for its current period.
pub fn current_entries(
    r: &Reader,
    leaderboard_id: i64,
    limit: i64,
) -> Result<Vec<LeaderboardEntry>> {
    let Some(board) = board_by_id(r, leaderboard_id)? else {
        return Ok(Vec::new());
    };
    let (start, _end) = period_dates(r, &board.period)?;
    entries_for(r, leaderboard_id, start, limit)
}

/// `get_user_rank`: the entry of the person on the board for its current period, if any.
pub fn user_rank(
    r: &Reader,
    leaderboard_id: i64,
    user_id: i64,
) -> Result<Option<LeaderboardEntry>> {
    let Some(board) = board_by_id(r, leaderboard_id)? else {
        return Ok(None);
    };
    let (start, _end) = period_dates(r, &board.period)?;
    Ok(r.query_row(
        &format!(
            "{ENTRY_SELECT} WHERE e.leaderboard_id = ?1 AND e.user_id = ?2 AND e.period_start = ?3
             ORDER BY e.id LIMIT 1"
        ),
        params![leaderboard_id, user_id, start],
        read_entry,
    )
    .optional()?)
}

/// `recalculate_gamification_leaderboards`: the daily job of all active boards.
pub async fn job_recalculate(app: App) -> Result<()> {
    let ids: Vec<i64> = app
        .read(|r| {
            let mut q = r.prepare("SELECT id FROM leaderboards WHERE is_active = 1 ORDER BY id")?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await?;
    for id in ids {
        if app.stopping() {
            break;
        }
        app.write(move |tx| calculate(tx, id).map(|_| ())).await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The admin page: make badges and leaderboards, switch them on and off
// ---------------------------------------------------------------------------

pub struct NewBadge {
    pub name: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub badge_type: Option<String>,
    pub criteria_type: Option<String>,
    pub target: Option<i64>,
    pub milestone_type: Option<String>,
    pub points: Option<i64>,
    pub rarity: Option<String>,
}

fn clean(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// `_build_badge_criteria_from_form`.
pub fn build_criteria(
    criteria_type: Option<&str>,
    target: Option<i64>,
    milestone_type: Option<&str>,
) -> Value {
    let kind = clean(criteria_type).unwrap_or_else(|| "time_tracked".to_owned());
    let mut map = serde_json::Map::new();
    map.insert("type".to_owned(), Value::String(kind.clone()));
    match kind.as_str() {
        "time_tracked" => {
            map.insert("target_hours".to_owned(), Value::from(target.unwrap_or(10)));
        }
        "tasks_completed" | "projects_completed" => {
            map.insert("target_count".to_owned(), Value::from(target.unwrap_or(1)));
        }
        "streak" => {
            map.insert("target_days".to_owned(), Value::from(target.unwrap_or(7)));
        }
        "milestone" => {
            let milestone = clean(milestone_type).unwrap_or_else(|| "first_time_entry".to_owned());
            map.insert("milestone_type".to_owned(), Value::String(milestone));
        }
        _ => {}
    }
    Value::Object(map)
}

pub fn create_badge(tx: &Tx, input: NewBadge) -> Result<Option<Badge>> {
    let Some(name) = clean(input.name.as_deref()) else {
        return Ok(None);
    };
    let description = clean(input.description.as_deref());
    let icon = clean(input.icon.as_deref()).unwrap_or_else(|| "fa-medal".to_owned());
    let badge_type = clean(input.badge_type.as_deref()).unwrap_or_else(|| "achievement".to_owned());
    let rarity = clean(input.rarity.as_deref()).unwrap_or_else(|| "common".to_owned());
    let points = input.points.filter(|p| *p != 0).unwrap_or(10);
    let criteria = build_criteria(
        input.criteria_type.as_deref(),
        input.target,
        input.milestone_type.as_deref(),
    );
    let now = tx.now();
    tx.execute(
        "INSERT INTO badges (name, description, icon, badge_type, criteria, points, rarity, is_active,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8)",
        params![
            name,
            description,
            icon,
            badge_type,
            criteria.to_string(),
            points,
            rarity,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let badge = badge_by_id(tx, id)?.ok_or_else(|| Error::internal("badge vanished"))?;
    tx.log(Change::created("badge", id, &badge.name).after(&badge))?;
    Ok(Some(badge))
}

pub fn toggle_badge(tx: &Tx, id: i64) -> Result<Option<(String, bool)>> {
    let Some(old) = badge_by_id(tx, id)? else {
        return Ok(None);
    };
    let active = !old.is_active;
    tx.execute(
        "UPDATE badges SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![active, tx.now(), id],
    )?;
    let new = badge_by_id(tx, id)?.ok_or_else(|| Error::internal("badge vanished"))?;
    tx.log(
        Change::updated("badge", id, &new.name)
            .before(&old)
            .after(&new),
    )?;
    Ok(Some((new.name, active)))
}

pub struct NewLeaderboard {
    pub name: Option<String>,
    pub description: Option<String>,
    pub leaderboard_type: Option<String>,
    pub period: Option<String>,
}

pub fn create_leaderboard(tx: &Tx, input: NewLeaderboard) -> Result<Option<Leaderboard>> {
    let Some(name) = clean(input.name.as_deref()) else {
        return Ok(None);
    };
    let description = clean(input.description.as_deref());
    let leaderboard_type =
        clean(input.leaderboard_type.as_deref()).unwrap_or_else(|| "time_tracked".to_owned());
    let period = clean(input.period.as_deref()).unwrap_or_else(|| "weekly".to_owned());
    let now = tx.now();
    tx.execute(
        "INSERT INTO leaderboards (name, description, leaderboard_type, period, scope, config,
             is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'global', NULL, 1, ?5, ?5)",
        params![name, description, leaderboard_type, period, now],
    )?;
    let id = tx.last_insert_rowid();
    let board = board_by_id(tx, id)?.ok_or_else(|| Error::internal("leaderboard vanished"))?;
    tx.log(Change::created("leaderboard", id, &board.name).after(&board))?;
    Ok(Some(board))
}

pub fn toggle_leaderboard(tx: &Tx, id: i64) -> Result<Option<(String, bool)>> {
    let Some(old) = board_by_id(tx, id)? else {
        return Ok(None);
    };
    let active = !old.is_active;
    tx.execute(
        "UPDATE leaderboards SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![active, tx.now(), id],
    )?;
    let new = board_by_id(tx, id)?.ok_or_else(|| Error::internal("leaderboard vanished"))?;
    tx.log(
        Change::updated("leaderboard", id, &new.name)
            .before(&old)
            .after(&new),
    )?;
    Ok(Some((new.name, active)))
}

// ---------------------------------------------------------------------------
// One person's focus sessions for the "my data" export (old data_export.py)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ExportedFocusSession {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub time_entry_id: Option<i64>,
    pub started_at: Instant,
    pub ended_at: Option<Instant>,
    pub duration_minutes: Option<i64>,
    pub pomodoro_length: i64,
    pub cycles_completed: i64,
    pub interruptions: i64,
    pub notes: Option<String>,
    pub created_at: Instant,
}

fn read_exported_focus(row: &Row) -> twb_core::rusqlite::Result<ExportedFocusSession> {
    let started_at: Instant = row.get(5)?;
    let ended_at: Option<Instant> = row.get(6)?;
    Ok(ExportedFocusSession {
        id: row.get(0)?,
        user_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        time_entry_id: row.get(4)?,
        duration_minutes: ended_at.map(|end| end.seconds_since(started_at) / 60),
        started_at,
        ended_at,
        pomodoro_length: row.get(7)?,
        cycles_completed: row.get(8)?,
        interruptions: row.get(9)?,
        notes: row.get(10)?,
        created_at: row.get(11)?,
    })
}

/// `_export_user_focus_sessions` with `_focus_session_to_dict`: every focus session of a person.
pub fn export_of_user_focus_sessions(
    r: &Connection,
    user_id: i64,
) -> Result<Vec<ExportedFocusSession>> {
    let mut q = r.prepare(
        "SELECT id, user_id, project_id, task_id, time_entry_id, started_at, ended_at,
                pomodoro_length, cycles_completed, interruptions, notes, created_at
         FROM focus_sessions WHERE user_id = ?1 ORDER BY id",
    )?;
    let rows = q.query_map([user_id], read_exported_focus)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
