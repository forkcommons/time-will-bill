//! Reading and writing `weekly_time_goals`, the only table this area writes.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, list,
};

use crate::rules::{self, Status};

/// A goal with the numbers that follow from the hours worked.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Goal {
    pub id: i64,
    pub user_id: i64,
    pub target_hours: Dec4,
    pub actual_hours: Dec4,
    pub week_start_date: Date,
    pub week_end_date: Date,
    pub exclude_weekends: bool,
    pub week_label: String,
    pub status: Status,
    pub notes: Option<String>,
    pub progress_percentage: Dec4,
    pub remaining_hours: Dec4,
    pub is_completed: bool,
    pub is_overdue: bool,
    pub days_remaining: i64,
    pub average_hours_per_day: Dec4,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COLUMNS: &str = "id, user_id, target_hours, week_start_date, week_end_date, exclude_weekends, status, notes, created_at, updated_at";

/// Seconds of the finished hours of a person between two days.
fn seconds_worked(
    r: &Reader,
    user_id: i64,
    from: Date,
    to: Date,
    exclude_weekends: bool,
) -> Result<i64> {
    let mut q = r.prepare_cached(
        "SELECT work_date, coalesce(sum(duration_seconds), 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3 GROUP BY work_date",
    )?;
    let mut total = 0;
    for row in q.query_map(params![user_id, from, to], |x| {
        Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
    })? {
        let (date, seconds) = row?;
        if !(exclude_weekends && date.is_weekend()) {
            total += seconds;
        }
    }
    Ok(total)
}

/// The stored row, filled with the hours and the status of today. The status is not saved here.
fn read_goal(r: &Reader, row: &Row, today: Date) -> twb_core::rusqlite::Result<Goal> {
    let (user_id, start, end): (i64, Date, Date) = (row.get(1)?, row.get(3)?, row.get(4)?);
    let exclude_weekends: bool = row.get(5)?;
    let target: Dec4 = row.get(2)?;
    let worked = || -> Result<Goal> {
        let actual = rules::hours(seconds_worked(r, user_id, start, end, exclude_weekends)?)?;
        let days = rules::days_remaining(today, end, exclude_weekends);
        let p = rules::progress(actual, target, days)?;
        Ok(Goal {
            id: row.get(0)?,
            user_id,
            target_hours: target,
            actual_hours: actual,
            week_start_date: start,
            week_end_date: end,
            exclude_weekends,
            week_label: rules::week_label(start, end, exclude_weekends),
            status: rules::next_status(row.get(6)?, p.completed, today, end),
            notes: row.get(7)?,
            progress_percentage: p.percentage,
            remaining_hours: p.remaining,
            is_completed: p.completed,
            is_overdue: today > end && !p.completed,
            days_remaining: days,
            average_hours_per_day: p.per_day,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
        })
    };
    worked().map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Goal>> {
    let today = r.today()?;
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM weekly_time_goals WHERE id = ?1"),
        [id],
        |row| read_goal(r, row, today),
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Goal> {
    find(r, id)?.ok_or_else(|| Error::not_found("Weekly goal not found"))
}

/// One page of the goals of the person, newest week first unless `?sort=` says else.
pub fn page(
    r: &Reader,
    user: &User,
    status: Option<Status>,
    query: &ListQuery,
) -> Result<Page<Goal>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: "weekly_time_goals",
        sort: &[
            ("week_start_date", "week_start_date"),
            ("target_hours", "target_hours"),
            ("status", "status"),
        ],
        default_sort: "-week_start_date",
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    filter.bind("user_id = ?", user.id);
    if let Some(status) = status {
        filter.bind("status = ?", status.as_str().to_owned());
    }
    let today = r.today()?;
    list(r, user, &SPEC, query, filter, |row| {
        read_goal(r, row, today)
    })
}

/// The goals of a person, newest week first; all of them without a `limit`.
pub fn of_user(r: &Reader, user_id: i64, limit: Option<i64>) -> Result<Vec<Goal>> {
    let today = r.today()?;
    let mut q = r.prepare(&format!(
        "SELECT {COLUMNS} FROM weekly_time_goals WHERE user_id = ?1 ORDER BY week_start_date DESC, id DESC LIMIT ?2"
    ))?;
    let rows = q.query_map(params![user_id, limit.unwrap_or(-1)], |row| {
        read_goal(r, row, today)
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn id_of_week(r: &Reader, user_id: i64, start: Date) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT id FROM weekly_time_goals WHERE user_id = ?1 AND week_start_date = ?2 AND status <> 'cancelled' ORDER BY id LIMIT 1",
        params![user_id, start],
        |x| x.get(0),
    )
    .optional()?)
}

/// The first day of the week of today, as this person counts weeks.
pub fn current_week_start(r: &Reader, user: &User) -> Result<Date> {
    Ok(r.today()?.week_start(user.week_start_day))
}

/// The goal of this week, if there is one that is not cancelled.
pub fn current(r: &Reader, user: &User) -> Result<Option<Goal>> {
    match id_of_week(r, user.id, current_week_start(r, user)?)? {
        Some(id) => find(r, id),
        None => Ok(None),
    }
}

pub struct NewGoal {
    pub target_hours: Dec4,
    /// `None`: this week.
    pub week_start_date: Option<Date>,
    pub notes: Option<String>,
    pub exclude_weekends: bool,
}

fn positive(target: Dec4) -> Result<Dec4> {
    if target > Dec4::ZERO {
        Ok(target)
    } else {
        Err(Error::field(
            "target_hours",
            "Please enter a valid target hours (greater than 0)",
        ))
    }
}

fn clean(notes: Option<String>) -> Option<String> {
    notes.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty())
}

pub fn create(tx: &Tx, user: &User, new: NewGoal) -> Result<Goal> {
    let target = positive(new.target_hours)?;
    let start = match new.week_start_date {
        Some(date) => date,
        None => current_week_start(tx, user)?,
    };
    if let Some(id) = id_of_week(tx, user.id, start)? {
        let text = "A goal already exists for this week. Please edit the existing goal instead.";
        return Err(Error {
            code: "goal_exists",
            ..Error::conflict(text)
        }
        .with("goal_id", id));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO weekly_time_goals (user_id, target_hours, week_start_date, week_end_date, exclude_weekends,
             status, notes, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?7, ?7)",
        params![user.id, target, start, rules::week_end(start, new.exclude_weekends), new.exclude_weekends, clean(new.notes), now],
    )?;
    let goal = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("weekly_goal", goal.id, &goal.week_label).after(&goal))?;
    tx.event_for(
        "weekly_goal.created",
        twb_core::serde_json::json!({"id": goal.id, "user_id": user.id}),
        &Audience::new().user(goal.user_id),
    )?;
    Ok(goal)
}

/// The goal of this week; made with `default_target` when there is none.
pub fn get_or_create_current_week(tx: &Tx, user: &User, default_target: Dec4) -> Result<Goal> {
    match current(tx, user)? {
        Some(goal) => Ok(goal),
        None => create(
            tx,
            user,
            NewGoal {
                target_hours: default_target,
                week_start_date: None,
                notes: None,
                exclude_weekends: false,
            },
        ),
    }
}

/// A field that is `None` stays as it is. The week does not change.
#[derive(Default)]
pub struct Edit {
    pub target_hours: Option<Dec4>,
    pub status: Option<Status>,
    pub exclude_weekends: Option<bool>,
    /// `Some(None)` removes the notes.
    pub notes: Option<Option<String>>,
}

/// The goal of `user`, else "not found": only the own goals can be changed.
fn own(r: &Reader, user: &User, id: i64) -> Result<Goal> {
    let goal = get(r, id)?;
    if goal.user_id != user.id {
        return Err(Error::not_found("Weekly goal not found"));
    }
    Ok(goal)
}

pub fn update(tx: &Tx, user: &User, id: i64, edit: Edit) -> Result<Goal> {
    let old = own(tx, user, id)?;
    let target = positive(edit.target_hours.unwrap_or(old.target_hours))?;
    let exclude = edit.exclude_weekends.unwrap_or(old.exclude_weekends);
    let end = if exclude == old.exclude_weekends {
        old.week_end_date
    } else {
        rules::week_end(old.week_start_date, exclude)
    };
    let notes = match edit.notes {
        Some(n) => clean(n),
        None => old.notes.clone(),
    };
    tx.execute(
        "UPDATE weekly_time_goals SET target_hours = ?1, status = ?2, exclude_weekends = ?3, week_end_date = ?4,
             notes = ?5, updated_at = ?6 WHERE id = ?7",
        params![target, edit.status.unwrap_or(old.status), exclude, end, notes, tx.now(), id],
    )?;
    let goal = get(tx, id)?;
    tx.log(
        Change::updated("weekly_goal", id, &goal.week_label)
            .before(&old)
            .after(&goal),
    )?;
    tx.event_for(
        "weekly_goal.updated",
        twb_core::serde_json::json!({"id": id, "user_id": user.id}),
        &Audience::new().user(goal.user_id),
    )?;
    Ok(goal)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = own(tx, user, id)?;
    tx.execute("DELETE FROM weekly_time_goals WHERE id = ?1", [id])?;
    tx.log(Change::deleted("weekly_goal", id, &old.week_label).before(&old))?;
    tx.event_for(
        "weekly_goal.deleted",
        twb_core::serde_json::json!({"id": id, "user_id": user.id}),
        &Audience::new().user(old.user_id),
    )
}

/// Saves the statuses of goals just read that differ from the stored ones.
pub fn save_statuses(tx: &Tx, goals: &[(i64, Status)]) -> Result<()> {
    let mut q = tx.prepare_cached(
        "UPDATE weekly_time_goals SET status = ?1, updated_at = ?2 WHERE id = ?3 AND status <> ?1",
    )?;
    for (id, status) in goals {
        q.execute(params![status, tx.now(), id])?;
    }
    Ok(())
}

/// Whether a stored status is behind what `goals` say.
pub fn stale(r: &Reader, goals: &[Goal]) -> Result<Vec<(i64, Status)>> {
    let mut q = r.prepare_cached("SELECT status FROM weekly_time_goals WHERE id = ?1")?;
    let mut out = Vec::new();
    for g in goals {
        if q.query_row([g.id], |x| x.get::<_, Status>(0))? != g.status {
            out.push((g.id, g.status));
        }
    }
    Ok(out)
}

/// One goal in the "all my data" export.
#[derive(Debug, Serialize)]
pub struct ExportedGoal {
    pub id: i64,
    pub user_id: i64,
    pub week_start: Date,
    pub target_hours: Dec4,
    pub created_at: Instant,
}

pub fn export_of_user(r: &Reader, user_id: i64) -> Result<Vec<ExportedGoal>> {
    let mut q = r.prepare(
        "SELECT id, user_id, week_start_date, target_hours, created_at FROM weekly_time_goals WHERE user_id = ?1 ORDER BY week_start_date",
    )?;
    let rows = q.query_map([user_id], |x| {
        Ok(ExportedGoal {
            id: x.get(0)?,
            user_id: x.get(1)?,
            week_start: x.get(2)?,
            target_hours: x.get(3)?,
            created_at: x.get(4)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
