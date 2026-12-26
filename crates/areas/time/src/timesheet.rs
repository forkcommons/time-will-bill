//! The timesheet: a day view with week tabs and a week grid, placement of hours on a day, and copying.

use std::collections::BTreeMap;

use chrono::NaiveTime;
use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::rules;
use crate::store::{self, Entry, NewEntry};

#[derive(Debug, Clone, Serialize, TS)]
pub struct DayTab {
    pub day: Date,
    pub seconds: i64,
    pub total: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DescriptionRule {
    pub required: bool,
    pub require_task: bool,
    pub min_length: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectOption {
    pub id: i64,
    pub name: String,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub billable: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimesheetDay {
    pub day: Date,
    pub today: Date,
    pub is_today: bool,
    pub is_future: bool,
    pub tabs: Vec<DayTab>,
    pub entries: Vec<Entry>,
    pub running_id: Option<i64>,
    pub day_seconds: i64,
    pub day_total: String,
    pub week_seconds: i64,
    pub week_total: String,
    pub overwork_level: Option<String>,
    pub rule: DescriptionRule,
    pub projects: Vec<ProjectOption>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WeekRow {
    pub key: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub project: Option<String>,
    pub client: Option<String>,
    pub task: Option<String>,
    pub editable: bool,
    pub running: bool,
    pub cells: Vec<Vec<Entry>>,
    pub seconds: i64,
    pub total: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimesheetWeek {
    pub monday: Date,
    pub today: Date,
    pub days: Vec<Date>,
    pub rows: Vec<WeekRow>,
    pub day_seconds: Vec<i64>,
    pub day_totals: Vec<String>,
    pub week_seconds: i64,
    pub week_total: String,
    pub running_id: Option<i64>,
    pub rule: DescriptionRule,
    pub projects: Vec<ProjectOption>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Copied {
    pub created: i64,
    pub skipped: i64,
    pub entries: Vec<Entry>,
    pub message: String,
}

fn midnight(r: &Reader, owner_id: i64, day: Date) -> Result<Instant> {
    let tz = store::zone_of(r, owner_id)?;
    Instant::from_local(
        day,
        NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default(),
        tz,
    )
}

/// Seconds of an entry as the timesheet counts them.
pub fn entry_seconds(entry: &Entry) -> i64 {
    entry.seconds
}

/// True if [start, end) overlaps another entry of the person (a running timer counts up to now).
pub fn clashes(
    r: &Reader,
    user_id: i64,
    start: Instant,
    end: Instant,
    exclude_entry_id: Option<i64>,
) -> Result<bool> {
    let now = r.now();
    let mut q = r.prepare(
        "SELECT start_time, end_time FROM time_entries WHERE user_id = ?1 AND start_time < ?2 AND id IS NOT ?3",
    )?;
    let rows = q.query_map(params![user_id, end, exclude_entry_id], |x| {
        Ok((x.get::<_, Instant>(0)?, x.get::<_, Option<Instant>>(1)?))
    })?;
    for row in rows {
        let (s, e) = row?;
        let e = e.unwrap_or_else(|| if now > s { now } else { s });
        if e > start {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Pick start/end for hours logged on a day without a start time: right after the day's last entry
/// (09:00 on an empty day), else the latest free gap of the day that fits.
pub fn place_duration_entry(
    r: &Reader,
    owner_id: i64,
    day: Date,
    duration_seconds: i64,
    exclude_entry_id: Option<i64>,
) -> Result<(Instant, Instant)> {
    if duration_seconds <= 0 {
        return Err(store::bad("invalid_duration", "Duration must be positive"));
    }
    if duration_seconds > 86_400 {
        return Err(store::bad(
            "invalid_duration",
            "Duration is longer than a day",
        ));
    }
    let day_start = midnight(r, owner_id, day)?;
    let next_day = midnight(r, owner_id, day.add_days(1))?;
    let now = r.now();
    let mut q = r.prepare(
        "SELECT start_time, end_time FROM time_entries
         WHERE user_id = ?1 AND start_time < ?2 AND (end_time IS NULL OR end_time > ?3) AND id IS NOT ?4",
    )?;
    let rows = q.query_map(
        params![owner_id, next_day, day_start, exclude_entry_id],
        |x| Ok((x.get::<_, Instant>(0)?, x.get::<_, Option<Instant>>(1)?)),
    )?;
    let mut busy: Vec<(Instant, Instant)> = Vec::new();
    for row in rows {
        let (s, e) = row?;
        let end = match e {
            Some(e) => e,
            None => {
                if now > s {
                    now
                } else {
                    s
                }
            }
        };
        let s = if s < day_start { day_start } else { s };
        let end = if end > next_day { next_day } else { end };
        if end > s {
            busy.push((s, end));
        }
    }
    busy.sort();
    let no_clash = |start: Instant, end: Instant| -> bool {
        busy.iter().all(|(bs, be)| !(*bs < end && *be > start))
    };
    let tz = store::zone_of(r, owner_id)?;
    let nine = Instant::from_local(
        day,
        NaiveTime::from_hms_opt(9, 0, 0).unwrap_or_default(),
        tz,
    )?;
    let max_end = busy
        .iter()
        .filter(|(bs, _)| *bs >= day_start)
        .map(|(_, be)| *be)
        .max();
    let mut start = nine;
    if let Some(end) = max_end
        && end > start
    {
        start = end;
    }
    let end = start.add_seconds(duration_seconds);
    if end <= next_day && no_clash(start, end) {
        return Ok((start, end));
    }
    let mut gaps: Vec<(Instant, Instant)> = Vec::new();
    let mut cursor = day_start;
    for (bs, be) in &busy {
        if *bs > cursor {
            gaps.push((cursor, *bs));
        }
        if *be > cursor {
            cursor = *be;
        }
    }
    if cursor < next_day {
        gaps.push((cursor, next_day));
    }
    for (gs, ge) in gaps.into_iter().rev() {
        if ge.seconds_since(gs) >= duration_seconds {
            let start = ge.add_seconds(-duration_seconds);
            return Ok((start, ge));
        }
    }
    let logged: i64 = busy
        .iter()
        .map(|(s, e)| e.seconds_since(*s))
        .sum::<i64>()
        .max(0);
    let hours = Dec4::hours_from_seconds(logged)
        .map(|d| d.format(2).unwrap_or_else(|_| "0.00".to_owned()))
        .unwrap_or_else(|_| "0.00".to_owned());
    Err(store::bad(
        "no_room_in_day",
        format!("No room left on {day}: {hours}h already logged that day."),
    ))
}

/// The active projects this person may log time on, grouped by client as the old dialog did.
pub fn log_projects(r: &Reader, user: &User) -> Result<Vec<ProjectOption>> {
    let allowed = user.time_project_ids(r)?;
    let mut q = r.prepare(
        "SELECT p.id, p.name, p.client_id, c.name, p.billable
         FROM projects p LEFT JOIN clients c ON c.id = p.client_id
         WHERE p.status = 'active' ORDER BY p.name COLLATE NOCASE",
    )?;
    let rows: Vec<ProjectOption> = q
        .query_map([], |x| {
            Ok(ProjectOption {
                id: x.get(0)?,
                name: x.get(1)?,
                client_id: x.get(2)?,
                client_name: x.get(3)?,
                billable: x.get(4)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out: Vec<ProjectOption> = rows
        .into_iter()
        .filter(|p| allowed.as_ref().is_none_or(|ids| ids.contains(&p.id)))
        .collect();
    out.sort_by(|a, b| {
        let ac = a.client_name.as_deref().unwrap_or("").to_lowercase();
        let bc = b.client_name.as_deref().unwrap_or("").to_lowercase();
        ac.cmp(&bc)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

pub fn description_rule(r: &Reader) -> Result<DescriptionRule> {
    let req = rules::requirements(r)?;
    Ok(DescriptionRule {
        required: req.require_description,
        require_task: req.require_task,
        min_length: req.min_length,
    })
}

fn overwork_level(r: &Reader, user_id: i64, day_seconds: i64) -> Result<Option<String>> {
    let norm: i64 = r
        .query_row(
            "SELECT coalesce(standard_hours_per_day, 80000) FROM users WHERE id = ?1",
            [user_id],
            |x| x.get(0),
        )
        .unwrap_or(80_000);
    let norm_seconds = ((norm.max(0) as i128 * 3600) / 10_000) as i64;
    if day_seconds > 12 * 3600 {
        Ok(Some("long_day".to_owned()))
    } else if day_seconds > norm_seconds {
        Ok(Some("overtime".to_owned()))
    } else {
        Ok(None)
    }
}

fn week_entries(r: &Reader, user_id: i64, monday: Date) -> Result<Vec<Entry>> {
    let start = midnight(r, user_id, monday)?;
    let end = midnight(r, user_id, monday.add_days(7))?;
    let now = r.now();
    let mut q = r.prepare(&format!(
        "{} WHERE t.user_id = ?1 AND t.start_time >= ?2 AND t.start_time < ?3 ORDER BY t.start_time, t.id",
        store::SELECT
    ))?;
    // SELECT includes FROM; the WHERE follows it.
    let rows = q.query_map(params![user_id, start, end], |x| {
        // reuse the row reader through a helper
        crate::store::read_entry_for_sql(x, now)
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The week around `day`: tab totals, the day's entries in order, and the running timer.
pub fn day_view(r: &Reader, user: &User, day: Date) -> Result<TimesheetDay> {
    let monday = rules::week_start(day);
    let entries = week_entries(r, user.id, monday)?;
    let today = r.today_for(user)?;
    let mut seconds: BTreeMap<Date, i64> = BTreeMap::new();
    for i in 0..7 {
        seconds.insert(monday.add_days(i), 0);
    }
    let mut day_entries = Vec::new();
    let mut running_id = None;
    for e in entries {
        let secs = entry_seconds(&e);
        *seconds.entry(e.work_date).or_insert(0) += secs;
        if e.work_date == day {
            day_entries.push(e.clone());
        }
        if e.is_active {
            running_id = Some(e.id);
        }
    }
    let tabs: Vec<DayTab> = (0..7)
        .map(|i| {
            let d = monday.add_days(i);
            let s = seconds.get(&d).copied().unwrap_or(0);
            DayTab {
                day: d,
                seconds: s,
                total: rules::fmt_hm(s),
            }
        })
        .collect();
    let week_seconds: i64 = tabs.iter().map(|t| t.seconds).sum();
    let day_seconds: i64 = day_entries.iter().map(entry_seconds).sum();
    let overwork_level = overwork_level(r, user.id, day_seconds)?;
    Ok(TimesheetDay {
        day,
        today,
        is_today: day == today,
        is_future: day > today,
        tabs,
        entries: day_entries,
        running_id,
        day_seconds,
        day_total: rules::fmt_hm(day_seconds),
        week_seconds,
        week_total: rules::fmt_hm(week_seconds),
        overwork_level,
        rule: description_rule(r)?,
        projects: log_projects(r, user)?,
    })
}

/// The week of `day` as a grid: one row per project and task, entries counted on the day they start.
pub fn week_view(r: &Reader, user: &User, day: Date) -> Result<TimesheetWeek> {
    let monday = rules::week_start(day);
    let today = r.today_for(user)?;
    let entries = week_entries(r, user.id, monday)?;
    let mut rows: BTreeMap<(i64, i64, i64), WeekRow> = BTreeMap::new();
    let mut day_seconds = vec![0i64; 7];
    let mut running_id = None;
    for e in entries {
        let key = (
            e.project_id.unwrap_or(0),
            e.task_id.unwrap_or(0),
            if e.project_id.is_none() {
                e.client_id.unwrap_or(0)
            } else {
                0
            },
        );
        let row = rows.entry(key).or_insert_with(|| WeekRow {
            key: if e.project_id.is_none() {
                format!("client-{}", e.client_id.unwrap_or(0))
            } else {
                format!("{}:{}", e.project_id.unwrap_or(0), e.task_id.unwrap_or(0))
            },
            project_id: e.project_id,
            task_id: e.task_id,
            project: e.project.clone(),
            client: e.client.clone(),
            task: e.task.clone(),
            editable: e.project_id.is_some(),
            running: false,
            cells: vec![Vec::new(); 7],
            seconds: 0,
            total: String::new(),
        });
        let index = e.work_date.days_since(monday);
        if (0..7).contains(&index) {
            let i = index as usize;
            let secs = entry_seconds(&e);
            row.seconds += secs;
            day_seconds[i] += secs;
            if e.is_active {
                row.running = true;
                running_id = Some(e.id);
            }
            row.cells[i].push(e);
        }
    }
    let mut list: Vec<WeekRow> = rows.into_values().collect();
    for row in &mut list {
        row.total = rules::fmt_hm(row.seconds);
    }
    list.sort_by(|a, b| {
        let ap = a
            .project
            .as_deref()
            .or(a.client.as_deref())
            .unwrap_or("")
            .to_lowercase();
        let bp = b
            .project
            .as_deref()
            .or(b.client.as_deref())
            .unwrap_or("")
            .to_lowercase();
        ap.cmp(&bp).then_with(|| {
            a.task
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .cmp(&b.task.as_deref().unwrap_or("").to_lowercase())
        })
    });
    let week_seconds: i64 = day_seconds.iter().sum();
    Ok(TimesheetWeek {
        monday,
        today,
        days: (0..7).map(|i| monday.add_days(i)).collect(),
        rows: list,
        day_totals: day_seconds.iter().map(|s| rules::fmt_hm(*s)).collect(),
        day_seconds,
        week_seconds,
        week_total: rules::fmt_hm(week_seconds),
        running_id,
        rule: description_rule(r)?,
        projects: log_projects(r, user)?,
    })
}

/// Move a local wall-clock time by whole days in the person's zone (keeps the time of day).
fn shift_local(r: &Reader, owner_id: i64, instant: Instant, days: i64) -> Result<Instant> {
    let tz = store::zone_of(r, owner_id)?;
    let local = instant.local(tz);
    let day = Date::from_chrono(local.date()).add_days(days);
    Instant::from_local(day, local.time(), tz)
}

fn copy_entries(
    tx: &Tx,
    actor: &User,
    source: &[Entry],
    days: i64,
) -> Result<(i64, i64, Vec<Entry>, Option<Error>)> {
    let mut created = 0;
    let mut skipped = 0;
    let mut out = Vec::new();
    let mut last_error = None;
    for e in source {
        if e.is_active {
            skipped += 1;
            continue;
        }
        let start = shift_local(tx, e.user_id, e.start_time, days)?;
        let end = shift_local(tx, e.user_id, e.end_time.unwrap_or(e.start_time), days)?;
        let mut new = NewEntry::new(start);
        new.user_id = Some(actor.id);
        new.project_id = e.project_id;
        new.client_id = e.client_id;
        new.task_id = e.task_id;
        new.end_time = Some(end);
        new.break_seconds = e.break_seconds;
        new.notes = e.notes.clone();
        new.tags = e.tags.clone();
        new.source = "manual".to_owned();
        new.billable = Some(e.billable);
        match store::save_entry(tx, actor, new) {
            Ok(saved) => {
                created += 1;
                out.push(saved);
            }
            Err(err) => {
                skipped += 1;
                last_error = Some(err);
            }
        }
    }
    Ok((created, skipped, out, last_error))
}

/// Copy the previous day's (or the same weekday last week's) entries onto `day`, or the whole last
/// week onto the week of `day`. Plan line 12.
pub fn copy_entries_to(
    tx: &Tx,
    actor: &User,
    day: Date,
    week: bool,
    source: &str,
) -> Result<Copied> {
    let source = source.trim().to_ascii_lowercase();
    if week {
        if source == "yesterday" {
            return Err(store::bad(
                "invalid_source",
                "The week view copies last week. Choose last_week.",
            ));
        }
        let monday = rules::week_start(day);
        let source_monday = monday.add_days(-7);
        let entries = week_entries(tx, actor.id, source_monday)?;
        if entries.is_empty() {
            return Err(store::bad(
                "nothing_to_copy",
                "There are no entries in last week to copy.",
            ));
        }
        let (created, skipped, list, err) = copy_entries(tx, actor, &entries, 7)?;
        if created == 0 {
            let message = err
                .map(|e| e.message)
                .unwrap_or_else(|| "No entries were copied.".to_owned());
            return Err(store::bad("nothing_copied", message));
        }
        return Ok(Copied {
            created,
            skipped,
            entries: list,
            message: format!("Copied {created} entries from last week."),
        });
    }
    let source_day = match source.as_str() {
        "last_week" => day.add_days(-7),
        _ => day.add_days(-1),
    };
    let days = day.days_since(source_day);
    let entries: Vec<Entry> = week_entries(tx, actor.id, rules::week_start(source_day))?
        .into_iter()
        .filter(|e| e.work_date == source_day && !e.is_active)
        .collect();
    if entries.is_empty() {
        return Err(store::bad(
            "nothing_to_copy",
            if source == "last_week" {
                "There are no entries on the same day last week to copy."
            } else {
                "There are no entries from yesterday to copy."
            },
        ));
    }
    let (created, skipped, list, err) = copy_entries(tx, actor, &entries, days)?;
    if created == 0 {
        let message = err
            .map(|e| e.message)
            .unwrap_or_else(|| "No entries were copied.".to_owned());
        return Err(store::bad("nothing_copied", message));
    }
    Ok(Copied {
        created,
        skipped,
        entries: list,
        message: if source == "last_week" {
            format!("Copied {created} entries from the same day last week.")
        } else {
            format!("Copied {created} entries from yesterday.")
        },
    })
}

/// Entries of one project / task row in the week starting `monday`.
pub fn week_row_entries(
    r: &Reader,
    user_id: i64,
    monday: Date,
    project_id: i64,
    task_id: Option<i64>,
) -> Result<Vec<Entry>> {
    Ok(week_entries(r, user_id, monday)?
        .into_iter()
        .filter(|e| {
            e.project_id == Some(project_id)
                && if task_id.is_some() {
                    e.task_id == task_id
                } else {
                    e.task_id.is_none()
                }
        })
        .collect())
}

pub fn delete_week_row(
    tx: &Tx,
    actor: &User,
    day: Date,
    project_id: i64,
    task_id: Option<i64>,
) -> Result<i64> {
    let monday = rules::week_start(day);
    let entries = week_row_entries(tx, actor.id, monday, project_id, task_id)?;
    if entries.iter().any(|e| e.is_active) {
        return Err(store::bad(
            "timer_running",
            "Stop the timer in this row first",
        ));
    }
    let mut deleted = 0;
    for e in entries {
        store::delete_entry(tx, actor, e.id, None)?;
        deleted += 1;
    }
    Ok(deleted)
}
