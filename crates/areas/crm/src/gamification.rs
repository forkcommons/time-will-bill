//! The leaderboards of the gamification module (`leaderboards`, `leaderboard_entries`), as the old
//! `app/models/gamification.py` and `app/services/gamification_service.py` in the parts of this area.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::Value;
use twb_core::{App, Dec4, Error, Instant, Reader, Result, Tx};

use crate::rules;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Leaderboard {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub leaderboard_type: String,
    pub period: String,
    pub scope: Option<String>,
    #[ts(type = "unknown | null")]
    pub config: Option<Value>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LeaderboardUser {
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
    pub user: Option<LeaderboardUser>,
}

const BOARD_COLUMNS: &str =
    "id, name, description, leaderboard_type, period, scope, config, is_active";

fn board_from_row(x: &Row) -> twb_core::rusqlite::Result<Leaderboard> {
    let config: Option<String> = x.get(6)?;
    Ok(Leaderboard {
        id: x.get(0)?,
        name: x.get(1)?,
        description: x.get(2)?,
        leaderboard_type: x.get(3)?,
        period: x.get(4)?,
        scope: x.get(5)?,
        config: config.and_then(|text| serde_json::from_str(&text).ok()),
        is_active: x.get(7)?,
    })
}

pub fn find_board(r: &Reader, id: i64) -> Result<Option<Leaderboard>> {
    Ok(r.query_row(
        &format!("SELECT {BOARD_COLUMNS} FROM leaderboards WHERE id = ?1"),
        [id],
        board_from_row,
    )
    .optional()?)
}

pub fn first_active_board(r: &Reader) -> Result<Option<Leaderboard>> {
    Ok(r.query_row(
        &format!(
            "SELECT {BOARD_COLUMNS} FROM leaderboards WHERE is_active = 1 ORDER BY id LIMIT 1"
        ),
        [],
        board_from_row,
    )
    .optional()?)
}

/// Creates a leaderboard row (the leaderboard area's admin door calls this).
pub fn create_board(
    tx: &Tx,
    name: &str,
    description: Option<&str>,
    leaderboard_type: &str,
    period: &str,
) -> Result<Leaderboard> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO leaderboards (name, description, leaderboard_type, period, scope, config,
             is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'global', NULL, 1, ?5, ?5)",
        params![name, description, leaderboard_type, period, now],
    )?;
    let id = tx.last_insert_rowid();
    find_board(tx, id)?.ok_or_else(|| Error::internal("leaderboard vanished"))
}

/// Turns a leaderboard on or off (the leaderboard area's admin door calls this).
pub fn set_board_active(tx: &Tx, id: i64, active: bool) -> Result<Option<Leaderboard>> {
    if find_board(tx, id)?.is_none() {
        return Ok(None);
    }
    tx.execute(
        "UPDATE leaderboards SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![active, tx.now(), id],
    )?;
    find_board(tx, id)
}

/// The old `ensure_default_gamification_data` for the leaderboard it made: "Weekly Hours", when
/// there is none with that name. (The default badges belong to the leaderboard area.)
pub fn ensure_default_board(tx: &Tx) -> Result<()> {
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM leaderboards WHERE name = 'Weekly Hours'",
        [],
        |x| x.get(0),
    )?;
    if count > 0 {
        return Ok(());
    }
    let now = tx.now();
    let (name, description, period) = rules::DEFAULT_LEADERBOARD;
    tx.execute(
        "INSERT INTO leaderboards (name, description, leaderboard_type, period, scope, config, is_active, created_at, updated_at)
         VALUES (?1, ?2, 'time_tracked', ?3, 'global', NULL, 1, ?4, ?4)",
        params![name, description, period, now],
    )?;
    Ok(())
}

fn avatar_url(stored: Option<&str>) -> Option<String> {
    let name = stored?.trim();
    if name.is_empty() {
        return None;
    }
    Some(format!(
        "/api/v1/avatars/{}",
        name.rsplit('/').next().unwrap_or(name)
    ))
}

/// The scores of one board in a period, per person (`_calculate_scores`).
pub fn calculate_scores(
    r: &Reader,
    board: &Leaderboard,
    start: Instant,
    end: Instant,
) -> Result<Vec<(i64, Dec4)>> {
    let mut scores: Vec<(i64, Dec4)> = Vec::new();
    match board.leaderboard_type.as_str() {
        "time_tracked" => {
            let mut q = r.prepare(
                "SELECT user_id, coalesce(sum(duration_seconds), 0) FROM time_entries
                 WHERE start_time >= ?1 AND start_time <= ?2 AND end_time IS NOT NULL GROUP BY user_id",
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
                "SELECT ta.user_id, count(t.id) FROM task_assignees ta JOIN tasks t ON t.id = ta.task_id
                 WHERE t.status = 'done' AND t.updated_at >= ?1 AND t.updated_at <= ?2 GROUP BY ta.user_id",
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
                 WHERE ub.earned_at >= ?1 AND ub.earned_at <= ?2 GROUP BY ub.user_id",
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
            let oldest = today.add_days(-364);
            let users: Vec<i64> = {
                let mut q = r.prepare("SELECT id FROM users WHERE is_active = 1 ORDER BY id")?;
                let rows = q.query_map([], |x| x.get::<_, i64>(0))?;
                rows.collect::<twb_core::rusqlite::Result<_>>()?
            };
            let mut days_q = r.prepare(
                "SELECT DISTINCT work_date FROM time_entries
                 WHERE user_id = ?1 AND work_date >= ?2 AND work_date <= ?3",
            )?;
            for user_id in users {
                let days: Vec<twb_core::Date> = days_q
                    .query_map(params![user_id, oldest, today], |x| x.get(0))?
                    .collect::<twb_core::rusqlite::Result<_>>()?;
                let streak = rules::streak_of(&days, today);
                scores.push((user_id, Dec4::from_int(streak)?));
            }
        }
        "projects_completed" => {
            let mut q = r.prepare(
                "SELECT te.user_id, count(DISTINCT p.id) FROM time_entries te
                 JOIN projects p ON p.id = te.project_id
                 WHERE p.status = 'archived' AND te.end_time IS NOT NULL
                   AND p.updated_at >= ?1 AND p.updated_at <= ?2 GROUP BY te.user_id",
            )?;
            let rows = q.query_map(params![start, end], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (user_id, count) = row?;
                scores.push((user_id, Dec4::from_int(count)?));
            }
        }
        // As the old `_calculate_scores`: an unknown board type has no scores.
        _ => {}
    }
    Ok(scores)
}

/// Calculates and saves the entries of one board for its current period (`calculate_leaderboard`).
pub fn calculate_leaderboard(tx: &Tx, board_id: i64) -> Result<Vec<LeaderboardEntry>> {
    let board =
        find_board(tx, board_id)?.ok_or_else(|| Error::not_found("Leaderboard not found"))?;
    let now = tx.now();
    let today = tx.today()?;
    let tz = tx.office_zone()?;
    let period = rules::period_dates(&board.period, now, today, tz)?;
    let mut scores = calculate_scores(tx, &board, period.start, period.end)?;
    // Higher score first; the same score keeps the lower user id first.
    scores.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    tx.execute(
        "DELETE FROM leaderboard_entries WHERE leaderboard_id = ?1 AND period_start = ?2",
        params![board_id, period.start],
    )?;
    for (index, (user_id, exact)) in scores.iter().enumerate() {
        let rank = (index as i64) + 1;
        let stored = exact.round_to(2)?;
        tx.execute(
            "INSERT INTO leaderboard_entries (leaderboard_id, user_id, rank, score, period_start, period_end, entry_metadata, calculated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)",
            params![board_id, user_id, rank, stored, period.start, period.end, now],
        )?;
    }
    get_leaderboard(tx, &board, 100)
}

/// The saved entries of the current period of a board (`get_leaderboard`).
pub fn get_leaderboard(
    r: &Reader,
    board: &Leaderboard,
    limit: i64,
) -> Result<Vec<LeaderboardEntry>> {
    let now = r.now();
    let today = r.today()?;
    let tz = r.office_zone()?;
    let period = rules::period_dates(&board.period, now, today, tz)?;
    let mut q = r.prepare(
        "SELECT e.id, e.leaderboard_id, e.user_id, e.rank, e.score, e.period_start, e.period_end,
                u.id, u.username, coalesce(nullif(trim(u.full_name), ''), u.username), u.avatar_filename
         FROM leaderboard_entries e JOIN users u ON u.id = e.user_id
         WHERE e.leaderboard_id = ?1 AND e.period_start = ?2
         ORDER BY e.rank ASC, e.id ASC LIMIT ?3",
    )?;
    let rows = q.query_map(params![board.id, period.start, limit], |x| {
        let stored_avatar: Option<String> = x.get(10)?;
        Ok(LeaderboardEntry {
            id: x.get(0)?,
            leaderboard_id: x.get(1)?,
            user_id: x.get(2)?,
            rank: x.get(3)?,
            score: x.get(4)?,
            period_start: x.get(5)?,
            period_end: x.get(6)?,
            user: Some(LeaderboardUser {
                id: x.get(7)?,
                username: x.get(8)?,
                display_name: x.get(9)?,
                avatar_url: avatar_url(stored_avatar.as_deref()),
            }),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The daily job `recalculate_gamification_leaderboards`: every active board, one by one.
pub async fn recalculate_job(app: App) -> Result<()> {
    let ids: Vec<i64> = app
        .read(|r| {
            let mut q = r.prepare("SELECT id FROM leaderboards WHERE is_active = 1 ORDER BY id")?;
            let rows = q.query_map([], |x| x.get::<_, i64>(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await?;
    for id in ids {
        if app.stopping() {
            break;
        }
        // One bad board must not stop the boards after it (old job caught each board).
        if let Err(error) = app
            .write(move |tx| {
                calculate_leaderboard(tx, id)?;
                Ok(())
            })
            .await
        {
            tracing::warn!("leaderboard {id} was not recalculated: {error}");
        }
    }
    Ok(())
}
