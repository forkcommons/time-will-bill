//! Overtime statistics from time entries, and the `recurring_blocks` table with the entries it makes.

use std::collections::BTreeMap;

use chrono::NaiveTime;
use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::rules::{self, Mode, OvertimeSettings, PeriodOvertime};

// ---------------------------------------------------------------------------
// Overtime settings (columns of `users` + the factors of this area)
// ---------------------------------------------------------------------------

pub fn settings_for(r: &Reader, user: &User) -> Result<OvertimeSettings> {
    let (daily, weekly, mode, weekends): (Dec4, Option<Dec4>, String, bool) = r.query_row(
        "SELECT standard_hours_per_day, standard_hours_per_week, overtime_calculation_mode,
                overtime_include_weekends
         FROM users WHERE id = ?1",
        [user.id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
    )?;
    Ok(OvertimeSettings {
        mode: Mode::parse(&mode),
        standard_hours_per_day: daily,
        standard_hours_per_week: weekly,
        include_weekends: weekends,
        normal_factor: r.person_setting::<Dec4>(user.id, "normal_factor")?,
        overtime_factor: r.person_setting::<Dec4>(user.id, "overtime_factor")?,
        double_time_factor: r.person_setting::<Dec4>(user.id, "double_time_factor")?,
        double_time_after_hours: r.person_setting::<Dec4>(user.id, "double_time_after_hours")?,
    })
}

/// Finished hours of each day that has entries, oldest first: date, hours, number of entries.
fn daily_rows(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<Vec<(Date, Dec4, i64)>> {
    let mut q = r.prepare(
        "SELECT work_date, coalesce(sum(coalesce(duration_seconds, 0)), 0), count(*)
         FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date >= ?2 AND work_date <= ?3
         GROUP BY work_date ORDER BY work_date",
    )?;
    let rows = q
        .query_map(params![user_id, start, end], |x| {
            Ok((
                x.get::<_, Date>(0)?,
                x.get::<_, i64>(1)?,
                x.get::<_, i64>(2)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (date, seconds, count) in rows {
        out.push((date, rules::hours(seconds)?, count));
    }
    Ok(out)
}

fn days_only(rows: &[(Date, Dec4, i64)]) -> Vec<(Date, Dec4)> {
    rows.iter().map(|(d, h, _)| (*d, *h)).collect()
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DailyRow {
    pub date: Date,
    pub date_str: String,
    pub weekday: String,
    pub total_hours: Dec4,
    pub regular_hours: Dec4,
    pub overtime_hours: Dec4,
    pub double_time_hours: Dec4,
    pub undertime_hours: Dec4,
    pub is_overtime: bool,
    pub is_undertime: bool,
    pub entries_count: i64,
}

/// The old `get_daily_breakdown`, with the double time level.
pub fn daily_breakdown(
    r: &Reader,
    user: &User,
    start: Date,
    end: Date,
    include_weekends: Option<bool>,
) -> Result<Vec<DailyRow>> {
    let mut s = settings_for(r, user)?;
    if let Some(include) = include_weekends {
        s.include_weekends = include;
    }
    let rows = daily_rows(r, user.id, start, end)?;
    let mut out = Vec::new();
    for (date, hours, count) in rows {
        let (regular, overtime, double, undertime, is_overtime) = if s.mode == Mode::Weekly {
            (Dec4::ZERO, Dec4::ZERO, Dec4::ZERO, Dec4::ZERO, false)
        } else {
            let parts = rules::split_day(hours, date.is_weekend(), &s)?;
            (
                parts.regular,
                parts.overtime,
                parts.double,
                parts.undertime,
                parts.overtime > Dec4::ZERO || parts.double > Dec4::ZERO,
            )
        };
        out.push(DailyRow {
            date,
            date_str: date.to_string(),
            weekday: rules::weekday_name(date),
            total_hours: hours.round_to(2)?,
            regular_hours: regular,
            overtime_hours: overtime,
            double_time_hours: double,
            undertime_hours: undertime,
            is_overtime,
            is_undertime: undertime > Dec4::ZERO,
            entries_count: count,
        });
    }
    Ok(out)
}

/// The old `calculate_period_overtime`.
pub fn calculate_period_overtime(
    r: &Reader,
    user: &User,
    start: Date,
    end: Date,
    include_weekends: Option<bool>,
) -> Result<PeriodOvertime> {
    let s = settings_for(r, user)?;
    let rows = daily_rows(r, user.id, start, end)?;
    rules::period_overtime(
        &days_only(&rows),
        start,
        end,
        user.week_start_day,
        &s,
        include_weekends,
    )
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WeeklyRow {
    pub week_start: Date,
    pub week_end: Date,
    pub week_label: String,
    pub regular_hours: Dec4,
    pub overtime_hours: Dec4,
    pub double_time_hours: Dec4,
    pub total_hours: Dec4,
    pub days_worked: i64,
}

/// The old `get_weekly_overtime_summary`.
pub fn weekly_summary(r: &Reader, user: &User, weeks: i64) -> Result<Vec<WeeklyRow>> {
    let end = r.today()?;
    let start = end.add_days(-weeks * 7);
    let s = settings_for(r, user)?;
    let rows = daily_rows(r, user.id, start, end)?;
    let mut weeks_map: BTreeMap<Date, Vec<(Date, Dec4)>> = BTreeMap::new();
    for (date, hours, _) in rows {
        if hours <= Dec4::ZERO {
            continue;
        }
        let week = rules::week_start(date, user.week_start_day);
        weeks_map.entry(week).or_default().push((date, hours));
    }
    let daily_s = OvertimeSettings {
        include_weekends: true,
        ..s.clone()
    };
    let standard_weekly = s.weekly_standard()?;
    let mut out = Vec::new();
    for (week_start, days) in weeks_map {
        let week_total = Dec4::sum(days.iter().map(|(_, h)| *h))?;
        let (regular, overtime, double) = if s.mode == Mode::Weekly {
            let mut double = Dec4::ZERO;
            let double_cap = s.double_after();
            for (_, h) in &days {
                let h = *h;
                double = double.add(h.sub(h.min(double_cap))?.max(Dec4::ZERO))?;
            }
            let non_double = week_total.sub(double)?.max(Dec4::ZERO);
            let regular = non_double.min(standard_weekly);
            let overtime = non_double.sub(regular)?.max(Dec4::ZERO);
            (regular, overtime, double)
        } else {
            let mut regular = Dec4::ZERO;
            let mut overtime = Dec4::ZERO;
            let mut double = Dec4::ZERO;
            for (date, h) in &days {
                let parts = rules::split_day(*h, date.is_weekend(), &daily_s)?;
                regular = regular.add(parts.regular)?;
                overtime = overtime.add(parts.overtime)?;
                double = double.add(parts.double)?;
            }
            (regular, overtime, double)
        };
        let week_end = week_start.add_days(6);
        out.push(WeeklyRow {
            week_start,
            week_end,
            week_label: rules::week_label(week_start, week_end),
            regular_hours: regular.round_to(2)?,
            overtime_hours: overtime.round_to(2)?,
            double_time_hours: double.round_to(2)?,
            total_hours: regular.add(overtime)?.add(double)?.round_to(2)?,
            days_worked: days.len() as i64,
        });
    }
    Ok(out)
}

/// The old `get_overtime_ytd`: January 1 through today.
pub fn overtime_ytd(r: &Reader, user: &User) -> Result<PeriodOvertime> {
    let today = r.today()?;
    let start = Date::new(today.year(), 1, 1)?;
    calculate_period_overtime(r, user, start, today, None)
}

/// The old `get_overtime_last_12_months`: today minus 365 days through today.
pub fn overtime_last_12_months(r: &Reader, user: &User) -> Result<PeriodOvertime> {
    let today = r.today()?;
    let start = today.add_days(-365);
    calculate_period_overtime(r, user, start, today, None)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct StatPeriod {
    pub start_date: Date,
    pub end_date: Date,
    pub days_in_period: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DaysStatistics {
    pub days_worked: i64,
    pub days_with_overtime: i64,
    pub percentage_overtime_days: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Averages {
    pub avg_hours_per_day: Dec4,
    pub avg_overtime_per_overtime_day: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MaxOvertime {
    pub date: Option<String>,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OvertimeStatistics {
    pub period: StatPeriod,
    pub hours: PeriodOvertime,
    pub days_statistics: DaysStatistics,
    pub averages: Averages,
    pub max_overtime: MaxOvertime,
}

/// The old `get_overtime_statistics`.
pub fn overtime_statistics(
    r: &Reader,
    user: &User,
    start: Date,
    end: Date,
) -> Result<OvertimeStatistics> {
    let period_data = calculate_period_overtime(r, user, start, end, None)?;
    let breakdown = daily_breakdown(r, user, start, end, None)?;
    let days_worked = breakdown.len() as i64;
    let days_with_overtime = breakdown.iter().filter(|d| d.is_overtime).count() as i64;
    let avg_hours_per_day = if days_worked > 0 {
        period_data
            .total_hours
            .div_to(Dec4::from_int(days_worked)?, 2)?
    } else {
        Dec4::ZERO
    };
    let avg_overtime_per_overtime_day = if days_with_overtime > 0 {
        period_data
            .overtime_hours
            .div_to(Dec4::from_int(days_with_overtime)?, 2)?
    } else {
        Dec4::ZERO
    };
    let percentage = if days_worked > 0 {
        Dec4::from_int(days_with_overtime)?.percent_of(Dec4::from_int(days_worked)?, 1)?
    } else {
        Dec4::ZERO
    };
    let mut max: Option<&DailyRow> = None;
    for day in breakdown.iter().filter(|d| d.is_overtime) {
        if max.is_none_or(|m| day.overtime_hours > m.overtime_hours) {
            max = Some(day);
        }
    }
    Ok(OvertimeStatistics {
        period: StatPeriod {
            start_date: start,
            end_date: end,
            days_in_period: end.days_since(start) + 1,
        },
        hours: period_data,
        days_statistics: DaysStatistics {
            days_worked,
            days_with_overtime,
            percentage_overtime_days: percentage,
        },
        averages: Averages {
            avg_hours_per_day,
            avg_overtime_per_overtime_day,
        },
        max_overtime: MaxOvertime {
            date: max.map(|d| d.date_str.clone()),
            hours: max.map(|d| d.overtime_hours).unwrap_or(Dec4::ZERO),
        },
    })
}

/// The ids of every active person (old `User.query.filter_by(is_active=True)`).
pub fn active_user_ids(r: &Reader) -> Result<Vec<i64>> {
    let mut q = r.prepare("SELECT id FROM users WHERE is_active = 1 ORDER BY id")?;
    let rows = q.query_map([], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------------------
// Recurring blocks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecurringBlock {
    pub id: i64,
    pub user_id: i64,
    pub project_id: i64,
    pub task_id: Option<i64>,
    pub name: String,
    pub recurrence: String,
    pub weekdays: Option<String>,
    pub start_time_local: String,
    pub end_time_local: String,
    pub starts_on: Option<Date>,
    pub ends_on: Option<Date>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
    pub last_generated_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub project_name: Option<String>,
}

const BLOCK_SELECT: &str = "SELECT b.id, b.user_id, b.project_id, b.task_id, b.name, b.recurrence,
    b.weekdays, b.start_time_local, b.end_time_local, b.starts_on, b.ends_on, b.is_active,
    b.notes, b.tags, b.billable, b.last_generated_at, b.created_at, b.updated_at, p.name
    FROM recurring_blocks b LEFT JOIN projects p ON p.id = b.project_id";

fn read_block(row: &Row) -> twb_core::rusqlite::Result<RecurringBlock> {
    Ok(RecurringBlock {
        id: row.get(0)?,
        user_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        name: row.get(4)?,
        recurrence: row.get(5)?,
        weekdays: row.get(6)?,
        start_time_local: row.get(7)?,
        end_time_local: row.get(8)?,
        starts_on: row.get(9)?,
        ends_on: row.get(10)?,
        is_active: row.get(11)?,
        notes: row.get(12)?,
        tags: row.get(13)?,
        billable: row.get(14)?,
        last_generated_at: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
        project_name: row.get(18)?,
    })
}

pub fn find_block(r: &Reader, id: i64) -> Result<Option<RecurringBlock>> {
    Ok(
        r.query_row(&format!("{BLOCK_SELECT} WHERE b.id = ?1"), [id], read_block)
            .optional()?,
    )
}

pub fn get_block(r: &Reader, id: i64) -> Result<RecurringBlock> {
    find_block(r, id)?.ok_or_else(|| Error::not_found("Recurring block not found"))
}

/// The blocks of one person, newest first (the old GET list).
pub fn list_blocks(r: &Reader, user_id: i64) -> Result<Vec<RecurringBlock>> {
    let mut q = r.prepare(&format!(
        "{BLOCK_SELECT} WHERE b.user_id = ?1 ORDER BY b.created_at DESC, b.id DESC"
    ))?;
    let rows = q.query_map([user_id], read_block)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn check_refs(tx: &Tx, user: &User, project_id: i64, task_id: Option<i64>) -> Result<()> {
    if !twb_projects::may_track(tx, user.id, project_id)? {
        return Err(Error::not_found("Project not found"));
    }
    if let Some(task_id) = task_id {
        let found: Option<i64> = tx
            .query_row(
                "SELECT project_id FROM tasks WHERE id = ?1",
                [task_id],
                |x| x.get(0),
            )
            .optional()?;
        match found {
            Some(pid) if pid == project_id => {}
            _ => return Err(Error::field("task_id", "Choose a task of the project.")),
        }
    }
    Ok(())
}

fn parse_dates(
    starts_on: Option<String>,
    ends_on: Option<String>,
) -> Result<(Option<Date>, Option<Date>)> {
    let bad = || Error::invalid("Invalid starts_on/ends_on date format");
    let start = match starts_on
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(text) => Some(Date::parse(&text).map_err(|_| bad())?),
    };
    let end = match ends_on
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(text) => Some(Date::parse(&text).map_err(|_| bad())?),
    };
    Ok((start, end))
}

pub struct NewBlock {
    pub name: Option<String>,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub recurrence: Option<String>,
    pub weekdays: Option<String>,
    pub start_time_local: Option<String>,
    pub end_time_local: Option<String>,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
}

/// The old POST `/api/recurring-blocks`.
pub fn create_block(tx: &Tx, user: &User, new: NewBlock) -> Result<RecurringBlock> {
    let name = new.name.map(|s| s.trim().to_owned()).unwrap_or_default();
    let start_time = new
        .start_time_local
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let end_time = new
        .end_time_local
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let Some(project_id) = new.project_id.filter(|id| *id > 0) else {
        return Err(Error::invalid(
            "name, project_id, start_time_local, end_time_local are required",
        ));
    };
    if name.is_empty() || start_time.is_empty() || end_time.is_empty() {
        return Err(Error::invalid(
            "name, project_id, start_time_local, end_time_local are required",
        ));
    }
    check_refs(tx, user, project_id, new.task_id)?;
    let (starts_on, ends_on) = parse_dates(new.starts_on, new.ends_on)?;
    let now = tx.now();
    let recurrence = new
        .recurrence
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "weekly".to_owned());
    tx.execute(
        "INSERT INTO recurring_blocks (user_id, project_id, task_id, name, recurrence, weekdays,
             start_time_local, end_time_local, starts_on, ends_on, is_active, notes, tags, billable,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
        params![
            user.id,
            project_id,
            new.task_id,
            name,
            recurrence,
            new.weekdays
                .map(|s| s.trim().to_owned())
                .unwrap_or_default(),
            start_time,
            end_time,
            starts_on,
            ends_on,
            new.is_active,
            clean(new.notes),
            clean(new.tags),
            new.billable,
            now
        ],
    )?;
    let block = get_block(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("recurring_block", block.id, &block.name).after(&block))?;
    tx.event_for(
        "recurring_block.created",
        serde_json::json!({"id": block.id, "user_id": block.user_id}),
        &Audience::new()
            .user(block.user_id)
            .or_can("edit_all_time_entries"),
    )?;
    Ok(block)
}

/// What a change of a block sets. `None`: stays. `Some(None)` for the optional fields: removed.
#[derive(Default)]
pub struct EditBlock {
    pub name: Option<String>,
    pub project_id: Option<i64>,
    pub task_id: Option<Option<i64>>,
    pub recurrence: Option<String>,
    pub weekdays: Option<String>,
    pub start_time_local: Option<String>,
    pub end_time_local: Option<String>,
    pub starts_on: Option<Option<String>>,
    pub ends_on: Option<Option<String>>,
    pub is_active: Option<bool>,
    pub notes: Option<Option<String>>,
    pub tags: Option<Option<String>>,
    pub billable: Option<bool>,
}

/// The old PUT `/api/recurring-blocks/{id}`.
pub fn update_block(tx: &Tx, user: &User, id: i64, edit: EditBlock) -> Result<RecurringBlock> {
    let old = get_block(tx, id)?;
    let before = old.clone();
    if old.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Recurring block not found"));
    }
    let name = match edit.name {
        Some(n) => {
            let n = n.trim().to_owned();
            if n.is_empty() {
                return Err(Error::field("name", "The name is required."));
            }
            n
        }
        None => old.name.clone(),
    };
    let project_id = edit.project_id.unwrap_or(old.project_id);
    let task_id = edit.task_id.unwrap_or(old.task_id);
    check_refs(tx, user, project_id, task_id)?;
    let starts_on = match edit.starts_on {
        None => old.starts_on,
        Some(None) => None,
        Some(Some(text)) => parse_dates(Some(text), None)?.0,
    };
    let ends_on = match edit.ends_on {
        None => old.ends_on,
        Some(None) => None,
        Some(Some(text)) => parse_dates(None, Some(text))?.1,
    };
    let recurrence = edit
        .recurrence
        .map(|s| s.trim().to_owned())
        .unwrap_or(old.recurrence);
    let weekdays = edit
        .weekdays
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| old.weekdays.clone().unwrap_or_default());
    let start_time = edit
        .start_time_local
        .map(|s| s.trim().to_owned())
        .unwrap_or(old.start_time_local);
    let end_time = edit
        .end_time_local
        .map(|s| s.trim().to_owned())
        .unwrap_or(old.end_time_local);
    let notes = match edit.notes {
        Some(n) => clean(n),
        None => old.notes.clone(),
    };
    let tags = match edit.tags {
        Some(t) => clean(t),
        None => old.tags.clone(),
    };
    let is_active = edit.is_active.unwrap_or(old.is_active);
    let billable = edit.billable.unwrap_or(old.billable);
    let now = tx.now();
    tx.execute(
        "UPDATE recurring_blocks SET project_id = ?1, task_id = ?2, name = ?3, recurrence = ?4,
             weekdays = ?5, start_time_local = ?6, end_time_local = ?7, starts_on = ?8, ends_on = ?9,
             is_active = ?10, notes = ?11, tags = ?12, billable = ?13, updated_at = ?14 WHERE id = ?15",
        params![
            project_id,
            task_id,
            name,
            recurrence,
            weekdays,
            start_time,
            end_time,
            starts_on,
            ends_on,
            is_active,
            notes,
            tags,
            billable,
            now,
            id
        ],
    )?;
    let block = get_block(tx, id)?;
    tx.log(
        Change::updated("recurring_block", id, &block.name)
            .before(&before)
            .after(&block),
    )?;
    tx.event_for(
        "recurring_block.updated",
        serde_json::json!({"id": id, "user_id": block.user_id}),
        &Audience::new()
            .user(block.user_id)
            .or_can("edit_all_time_entries"),
    )?;
    Ok(block)
}

/// The old DELETE `/api/recurring-blocks/{id}`.
pub fn delete_block(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = get_block(tx, id)?;
    if old.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Recurring block not found"));
    }
    tx.execute("DELETE FROM recurring_blocks WHERE id = ?1", [id])?;
    tx.log(Change::deleted("recurring_block", id, &old.name).before(&old))?;
    tx.event_for(
        "recurring_block.deleted",
        serde_json::json!({"id": id, "user_id": old.user_id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("edit_all_time_entries"),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Making the time entries of a block (old `generate-recurring` command)
// ---------------------------------------------------------------------------

/// Expands one active block into finished time entries from `today` to `end` (both counted).
/// Safe to run twice: an entry with the same person, project, start and end is not made again.
fn generate_block(tx: &Tx, block_id: i64, today: Date, end: Date) -> Result<usize> {
    let Some(block) = find_block(tx, block_id)? else {
        return Ok(0);
    };
    if !block.is_active {
        return Ok(0);
    }
    let start_date = match block.starts_on {
        Some(d) if d > today => d,
        _ => today,
    };
    let stop_date = match block.ends_on {
        Some(d) if d < end => d,
        _ => end,
    };
    if stop_date < start_date {
        return Ok(0);
    }
    let Some((sh, sm)) = rules::time_minutes(&block.start_time_local) else {
        return Ok(0);
    };
    let Some((eh, em)) = rules::time_minutes(&block.end_time_local) else {
        return Ok(0);
    };
    let (Some(start_time), Some(end_time)) = (
        NaiveTime::from_hms_opt(sh, sm, 0),
        NaiveTime::from_hms_opt(eh, em, 0),
    ) else {
        return Ok(0);
    };
    if end_time <= start_time {
        return Ok(0);
    }
    let weekdays = rules::weekday_numbers(block.weekdays.as_deref());
    let tz = tx.office_zone()?;
    let now = tx.now();
    let mut created = 0usize;
    let mut cur = start_date;
    while cur <= stop_date {
        if !weekdays.is_empty() && !weekdays.contains(&cur.weekday_from_monday()) {
            cur = cur.add_days(1);
            continue;
        }
        if twb_approvals::is_locked(tx, block.user_id, cur)?.is_some() {
            cur = cur.add_days(1);
            continue;
        }
        let start = Instant::from_local(cur, start_time, tz)?;
        let finish = Instant::from_local(cur, end_time, tz)?;
        if finish <= start {
            cur = cur.add_days(1);
            continue;
        }
        let exists: i64 = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM time_entries
             WHERE user_id = ?1 AND project_id = ?2 AND start_time = ?3 AND end_time = ?4)",
            params![block.user_id, block.project_id, start, finish],
            |x| x.get(0),
        )?;
        if exists == 0 {
            let seconds = finish.seconds_since(start);
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                     duration_seconds, notes, tags, source, billable, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'manual', ?10, ?11, ?11)",
                params![
                    block.user_id,
                    block.project_id,
                    block.task_id,
                    cur,
                    start,
                    finish,
                    seconds,
                    block.notes,
                    block.tags,
                    block.billable,
                    now
                ],
            )?;
            let entry_id = tx.last_insert_rowid();
            // The time area owns time_entries; while it is not built, the price and cost are saved here.
            twb_prices::snapshot::pin_new(tx, entry_id)?;
            tx.log(Change::created("time_entry", entry_id, &block.name).after(
                &serde_json::json!({
                    "user_id": block.user_id,
                    "project_id": block.project_id,
                    "work_date": cur.to_string(),
                    "duration_seconds": seconds,
                }),
            ))?;
            created += 1;
        }
        cur = cur.add_days(1);
    }
    if created > 0 {
        tx.execute(
            "UPDATE recurring_blocks SET last_generated_at = ?1 WHERE id = ?2",
            params![now, block.id],
        )?;
    }
    Ok(created)
}

fn block_ids(tx: &Tx, only_user: Option<i64>) -> Result<Vec<i64>> {
    let mut out = Vec::new();
    match only_user {
        Some(user_id) => {
            let mut q = tx.prepare(
                "SELECT id FROM recurring_blocks WHERE is_active = 1 AND user_id = ?1 ORDER BY id",
            )?;
            for row in q.query_map([user_id], |x| x.get::<_, i64>(0))? {
                out.push(row?);
            }
        }
        None => {
            let mut q =
                tx.prepare("SELECT id FROM recurring_blocks WHERE is_active = 1 ORDER BY id")?;
            for row in q.query_map([], |x| x.get::<_, i64>(0))? {
                out.push(row?);
            }
        }
    }
    Ok(out)
}

/// Makes the entries of the active blocks in the next `days` days from today.
pub fn generate(tx: &Tx, only_user: Option<i64>, days: i64) -> Result<usize> {
    let today = tx.today()?;
    let end = today.add_days(days.max(0));
    let mut total = 0;
    for id in block_ids(tx, only_user)? {
        total += generate_block(tx, id, today, end)?;
    }
    Ok(total)
}

/// The daily job: makes the entries of the next 7 days for every active block.
pub async fn generate_daily(app: twb_core::App) -> Result<()> {
    let ids: Vec<i64> = app
        .read(|r| {
            let mut q =
                r.prepare("SELECT id FROM recurring_blocks WHERE is_active = 1 ORDER BY id")?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    for id in ids {
        if app.stopping() {
            break;
        }
        app.write(move |tx| {
            let today = tx.today()?;
            generate_block(tx, id, today, today.add_days(7)).map(|_| ())
        })
        .await?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChoiceOption {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskChoice {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub project_name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RecurringChoices {
    pub projects: Vec<ChoiceOption>,
    pub tasks: Vec<TaskChoice>,
}

/// The projects this person may track time on, and the tasks of those projects (for the block form).
pub fn choices(r: &Reader, user: &User) -> Result<RecurringChoices> {
    let mut q =
        r.prepare("SELECT id, name FROM projects WHERE status = 'active' ORDER BY name, id")?;
    let rows = q
        .query_map([], |x| {
            Ok(ChoiceOption {
                id: x.get(0)?,
                name: x.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut projects = Vec::new();
    for project in rows {
        if twb_projects::may_track(r, user.id, project.id)? {
            projects.push(project);
        }
    }
    let mut tasks = Vec::new();
    for project in &projects {
        let mut q = r.prepare(
            "SELECT id, project_id, name FROM tasks WHERE project_id = ?1 AND status <> 'cancelled' ORDER BY name, id",
        )?;
        let rows = q.query_map([project.id], |x| {
            Ok(TaskChoice {
                id: x.get(0)?,
                project_id: x.get(1)?,
                name: x.get(2)?,
                project_name: project.name.clone(),
            })
        })?;
        for row in rows {
            tasks.push(row?);
        }
    }
    Ok(RecurringChoices { projects, tasks })
}
