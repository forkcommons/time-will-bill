//! The doors. Old doors: /api/v1/weekly-goals (API key) and /api/goals (the old screens).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{
    Ctx, Date, Dec4, Error, Instant, Json, ListQuery, Path, Query, Reader, Result,
    list::MAX_PER_PAGE,
};

use crate::rules::{self, Status};
use crate::store::{self, Goal};

#[derive(Deserialize)]
pub struct Which {
    status: Option<String>,
    /// As the old `/api/goals?limit=`.
    limit: Option<u32>,
}

#[derive(Debug, Deserialize, TS)]
pub struct GoalInput {
    pub target_hours: Dec4,
    #[serde(default)]
    #[ts(optional)]
    pub week_start_date: Option<Date>,
    #[serde(default)]
    #[ts(optional)]
    pub notes: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub exclude_weekends: Option<bool>,
}

#[derive(Debug, Deserialize, TS)]
pub struct GoalChange {
    #[serde(default)]
    #[ts(optional)]
    pub target_hours: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<Status>,
    #[serde(default)]
    #[ts(optional)]
    pub exclude_weekends: Option<bool>,
    /// Not sent: stays. `null`: removed.
    #[serde(default, deserialize_with = "sent")]
    #[ts(optional)]
    pub notes: Option<Option<String>>,
}

fn sent<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Debug, Serialize, TS)]
pub struct DayHours {
    pub date: Date,
    pub hours: Dec4,
}

#[derive(Debug, Serialize, TS)]
pub struct GoalEntry {
    pub id: i64,
    pub work_date: Date,
    pub start_time: Instant,
    pub duration_seconds: i64,
    pub project_name: Option<String>,
    pub client_name: Option<String>,
    pub task_name: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct GoalDetail {
    pub weekly_goal: Goal,
    /// Every day of the week of the goal, also the days without hours.
    pub daily: Vec<DayHours>,
    pub time_entries: Vec<GoalEntry>,
}

#[derive(Debug, Serialize, TS)]
pub struct GoalStats {
    pub total_goals: i64,
    pub completed: i64,
    pub failed: i64,
    pub active: i64,
    pub cancelled: i64,
    pub completion_rate: Dec4,
    pub average_target_hours: Dec4,
    pub average_actual_hours: Dec4,
    /// Weeks in a row, newest first, with the goal reached.
    pub current_streak: i64,
}

/// A read that also brings the stored statuses up to date, as the old program did on every look.
async fn read_fresh<T: Send + 'static>(
    c: &Ctx,
    f: impl FnOnce(&Reader) -> Result<(T, Vec<Goal>)> + Send + 'static,
) -> Result<T> {
    let (value, stale) = c
        .read(move |r| {
            let (value, goals) = f(r)?;
            Ok((value, store::stale(r, &goals)?))
        })
        .await?;
    if !stale.is_empty() {
        c.write(move |tx| store::save_statuses(tx, &stale)).await?;
    }
    Ok(value)
}

pub async fn list(
    c: Ctx,
    Query(which): Query<Which>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let status = which
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Status::parse)
        .transpose()?;
    query.per_page = which.limit.or(query.per_page).or(Some(MAX_PER_PAGE));
    let reply = read_fresh(&c, move |r| {
        let page = store::page(r, &user, status, &query)?;
        let goals = page.items.clone();
        Ok((page.also_as("weekly_goals")?, goals))
    })
    .await?;
    Ok(Json(reply))
}

/// `{"weekly_goal": null}` when there is none this week.
pub async fn current(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let goal = read_fresh(&c, move |r| {
        let goal = store::current(r, &user)?;
        Ok((goal.clone(), goal.into_iter().collect()))
    })
    .await?;
    Ok(Json(json!({ "weekly_goal": goal })))
}

pub fn statistics(goals: &[Goal]) -> Result<GoalStats> {
    let count = |s: Status| goals.iter().filter(|g| g.status == s).count() as i64;
    let (completed, failed) = (count(Status::Completed), count(Status::Failed));
    let total = goals.len() as i64;
    let average = |values: Vec<Dec4>| -> Result<Dec4> {
        if total == 0 {
            return Ok(Dec4::ZERO);
        }
        Dec4::sum(values)?.div_to(Dec4::from_int(total)?, 2)
    };
    let completion_rate = if completed + failed == 0 {
        Dec4::ZERO
    } else {
        Dec4::from_int(completed)?.percent_of(Dec4::from_int(completed + failed)?, 1)?
    };
    let mut current_streak = 0;
    for goal in goals {
        match goal.status {
            Status::Completed => current_streak += 1,
            Status::Failed | Status::Cancelled => break,
            Status::Active => {}
        }
    }
    Ok(GoalStats {
        total_goals: total,
        completed,
        failed,
        active: count(Status::Active),
        cancelled: count(Status::Cancelled),
        completion_rate,
        average_target_hours: average(goals.iter().map(|g| g.target_hours).collect())?,
        average_actual_hours: average(goals.iter().map(|g| g.actual_hours).collect())?,
        current_streak,
    })
}

#[derive(Deserialize)]
pub struct Weeks {
    /// Only the newest so many goals (the old overview page used 12).
    weeks: Option<u32>,
}

pub async fn stats(c: Ctx, Query(q): Query<Weeks>) -> Result<Json<GoalStats>> {
    let user = c.user()?;
    let stats = read_fresh(&c, move |r| {
        let goals = store::of_user(r, user.id, q.weeks.map(i64::from))?;
        Ok((statistics(&goals)?, goals))
    })
    .await?;
    Ok(Json(stats))
}

/// The hours of the week of a goal: per day and one by one.
fn week_of(r: &Reader, goal: &Goal) -> Result<(Vec<DayHours>, Vec<GoalEntry>)> {
    let counted = |d: Date| !(goal.exclude_weekends && d.is_weekend());
    let mut q = r.prepare(
        "SELECT t.id, t.work_date, t.start_time, coalesce(t.duration_seconds, 0), p.name, t.notes, c.name, k.name
         FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
             LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id) LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.work_date BETWEEN ?2 AND ?3 ORDER BY t.start_time DESC",
    )?;
    let entries: Vec<GoalEntry> = q
        .query_map(
            twb_core::rusqlite::params![goal.user_id, goal.week_start_date, goal.week_end_date],
            |x| {
                Ok(GoalEntry {
                    id: x.get(0)?,
                    work_date: x.get(1)?,
                    start_time: x.get(2)?,
                    duration_seconds: x.get(3)?,
                    project_name: x.get(4)?,
                    notes: x.get(5)?,
                    client_name: x.get(6)?,
                    task_name: x.get(7)?,
                })
            },
        )?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let days = goal.week_end_date.days_since(goal.week_start_date);
    let daily = (0..=days)
        .map(|i| goal.week_start_date.add_days(i))
        .filter(|d| counted(*d))
        .map(|date| {
            let seconds = entries
                .iter()
                .filter(|e| e.work_date == date)
                .map(|e| e.duration_seconds)
                .sum();
            Ok(DayHours {
                date,
                hours: rules::hours(seconds)?,
            })
        })
        .collect::<Result<_>>()?;
    Ok((daily, entries))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<GoalDetail>> {
    let user = c.user()?;
    let detail = read_fresh(&c, move |r| {
        let goal = store::get(r, id)?;
        // Admins may look at the goals of others, as the old API.
        if goal.user_id != user.id && !user.is_admin {
            return Err(Error::not_found("Weekly goal not found"));
        }
        let (daily, time_entries) = week_of(r, &goal)?;
        Ok((
            GoalDetail {
                weekly_goal: goal.clone(),
                daily,
                time_entries,
            },
            vec![goal],
        ))
    })
    .await?;
    Ok(Json(detail))
}

pub async fn create(c: Ctx, Json(input): Json<GoalInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let goal = c
        .write(move |tx| {
            store::create(
                tx,
                &user,
                store::NewGoal {
                    target_hours: input.target_hours,
                    week_start_date: input.week_start_date,
                    notes: input.notes,
                    exclude_weekends: input.exclude_weekends.unwrap_or(false),
                },
            )
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "weekly_goal": goal }))))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<GoalChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = store::Edit {
        target_hours: input.target_hours,
        status: input.status,
        exclude_weekends: input.exclude_weekends,
        notes: input.notes,
    };
    let goal = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({ "weekly_goal": goal })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
