//! Smart in-app notices: the candidates for one person at one moment, with their dismissals
//! (app/services/notification_service.py).

use chrono::{NaiveDateTime, Timelike};
use rusqlite::OptionalExtension;
use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::{App, Date, Dec4, Instant, Reader, Result, Tx, User};

pub const KIND_NO_TRACKING: &str = "no_tracking_today";
pub const KIND_LONG_TIMER: &str = "timer_running_long";
pub const KIND_DAILY_SUMMARY: &str = "daily_summary";
pub const KIND_BREAK_REMINDER: &str = "break_reminder";
pub const KIND_END_OF_DAY: &str = "end_of_day_reminder";
pub const KIND_MISSED_CLOCK_IN: &str = "missed_clock_in";
pub const KIND_FORGOTTEN_CLOCK_OUT: &str = "forgotten_clock_out";

const KINDS: &[&str] = &[
    KIND_NO_TRACKING,
    KIND_LONG_TIMER,
    KIND_DAILY_SUMMARY,
    KIND_BREAK_REMINDER,
    KIND_END_OF_DAY,
    KIND_MISSED_CLOCK_IN,
    KIND_FORGOTTEN_CLOCK_OUT,
];

fn priority(kind: &str) -> i32 {
    match kind {
        KIND_LONG_TIMER | KIND_MISSED_CLOCK_IN | KIND_FORGOTTEN_CLOCK_OUT => 0,
        KIND_BREAK_REMINDER | KIND_NO_TRACKING => 1,
        KIND_DAILY_SUMMARY => 2,
        KIND_END_OF_DAY => 3,
        _ => 99,
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct NoticeAction {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Notice {
    pub kind: String,
    pub title: String,
    pub message: String,
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub r#type: String,
    pub priority: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub action: Option<NoticeAction>,
}

#[derive(Debug, Serialize, TS)]
pub struct NoticeMeta {
    pub max_per_day: i64,
    pub scheduler_slot_minutes: i64,
    pub long_timer_hours: Dec4,
    pub local_date: String,
    pub enabled: bool,
    pub no_tracking_after: String,
    pub summary_at: String,
    pub end_of_day_at: String,
    pub missed_clock_in_at: String,
    pub browser_push: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct Notifications {
    pub notifications: Vec<Notice>,
    pub meta: NoticeMeta,
}

/// "16:00" or "9:05" as hour and minute. `None` for anything else.
pub fn parse_hhmm(raw: Option<&str>) -> Option<(u32, u32)> {
    let text = raw?.trim();
    let (h, m) = text.split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hour: u32 = h.parse().ok()?;
    let minute: u32 = m.parse().ok()?;
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

fn hhmm(hour: u32, minute: u32) -> String {
    format!("{hour:02}:{minute:02}")
}

/// Fires during `target_hour` while the minute is less than `slot_minutes`.
pub fn in_hour_slot(local_now: NaiveDateTime, target_hour: u32, slot_minutes: u32) -> bool {
    local_now.hour() == target_hour && local_now.minute() < slot_minutes
}

/// Fires once in the window `[target_time, target_time + slot_minutes)`.
pub fn in_time_slot_after(
    local_now: NaiveDateTime,
    target_hour: u32,
    target_minute: u32,
    slot_minutes: u32,
) -> bool {
    let now = local_now.hour() * 3600 + local_now.minute() * 60 + local_now.second();
    let target = target_hour * 3600 + target_minute * 60;
    now >= target && now < target + slot_minutes * 60
}

struct Prefs {
    is_active: bool,
    enabled: bool,
    no_tracking: bool,
    long_timer: bool,
    daily_summary: bool,
    browser: bool,
    no_tracking_after: Option<String>,
    summary_at: Option<String>,
    break_reminder: bool,
    break_interval: i64,
    end_of_day: bool,
    end_of_day_time: Option<String>,
    missed_clock_in: bool,
    missed_clock_in_at: Option<String>,
}

fn prefs(r: &Reader, user_id: i64) -> Result<Prefs> {
    Ok(r.query_row(
        "SELECT is_active, smart_notifications_enabled, smart_notify_no_tracking, smart_notify_long_timer,
                smart_notify_daily_summary, smart_notify_browser, smart_notify_no_tracking_after,
                smart_notify_summary_at, smart_notify_break_reminder, smart_notify_break_interval_minutes,
                smart_notify_end_of_day, smart_notify_end_of_day_time, smart_notify_missed_clock_in,
                smart_notify_missed_clock_in_at
         FROM users WHERE id = ?1",
        [user_id],
        |row| {
            Ok(Prefs {
                is_active: row.get(0)?,
                enabled: row.get(1)?,
                no_tracking: row.get(2)?,
                long_timer: row.get(3)?,
                daily_summary: row.get(4)?,
                browser: row.get(5)?,
                no_tracking_after: row.get(6)?,
                summary_at: row.get(7)?,
                break_reminder: row.get(8)?,
                break_interval: row.get(9)?,
                end_of_day: row.get(10)?,
                end_of_day_time: row.get(11)?,
                missed_clock_in: row.get(12)?,
                missed_clock_in_at: row.get(13)?,
            })
        },
    )?)
}

/// Office setting when the settings area declared it, else the value the old program used.
fn setting_text(r: &Reader, key: &str, default: &str) -> String {
    if r.registry().settings.contains_key(key) {
        r.setting::<String>(key)
            .unwrap_or_else(|_| default.to_owned())
    } else {
        default.to_owned()
    }
}

fn setting_int(r: &Reader, key: &str, default: i64) -> i64 {
    if r.registry().settings.contains_key(key) {
        r.setting::<i64>(key).unwrap_or(default)
    } else {
        default
    }
}

fn setting_hours(r: &Reader, key: &str, default: &str) -> Dec4 {
    if r.registry().settings.contains_key(key) {
        r.setting::<Dec4>(key)
            .unwrap_or_else(|_| Dec4::parse(default).unwrap_or(Dec4::ZERO))
    } else {
        Dec4::parse(default).unwrap_or(Dec4::ZERO)
    }
}

fn dismissed_kinds(r: &Reader, user_id: i64, local_date: &Date) -> Result<Vec<String>> {
    let mut q = r.prepare(
        "SELECT kind FROM user_smart_notification_dismissals WHERE user_id = ?1 AND local_date = ?2",
    )?;
    let rows = q.query_map(params![user_id, local_date], |row| row.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Completed entries of the local day: seconds, count, and how many different projects.
fn completed_today(
    r: &Reader,
    user_id: i64,
    start: Instant,
    end: Instant,
) -> Result<(i64, i64, i64)> {
    let (seconds, entries, projects): (i64, i64, i64) = r.query_row(
        "SELECT coalesce(sum(duration_seconds), 0), count(*), count(DISTINCT project_id)
         FROM time_entries
         WHERE user_id = ?1 AND start_time >= ?2 AND start_time < ?3 AND end_time IS NOT NULL",
        params![user_id, start, end],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok((seconds, entries, projects))
}

struct ActiveTimer {
    id: i64,
    start_time: Instant,
}

fn active_timer(r: &Reader, user_id: i64) -> Result<Option<ActiveTimer>> {
    Ok(r.query_row(
        "SELECT id, start_time FROM time_entries WHERE user_id = ?1 AND end_time IS NULL ORDER BY id LIMIT 1",
        [user_id],
        |row| {
            Ok(ActiveTimer {
                id: row.get(0)?,
                start_time: row.get(1)?,
            })
        },
    )
    .optional()?)
}

/// A weekday that is not a company holiday and not an approved day off.
fn is_expected_work_day(r: &Reader, user_id: i64, day: Date) -> Result<bool> {
    if day.weekday_from_monday() >= 5 {
        return Ok(false);
    }
    let holiday: bool = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM company_holidays WHERE enabled = 1 AND start_date <= ?1 AND end_date >= ?1)",
        [day],
        |row| row.get(0),
    )?;
    if holiday {
        return Ok(false);
    }
    let off: bool = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM time_off_requests WHERE user_id = ?1 AND status = 'approved' AND start_date <= ?2 AND end_date >= ?2)",
        params![user_id, day],
        |row| row.get(0),
    )?;
    Ok(!off)
}

fn has_workday_started_today(r: &Reader, user_id: i64, day: Date) -> Result<bool> {
    let active: bool = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM attendance_work_periods WHERE user_id = ?1 AND end_time IS NULL)",
        [user_id],
        |row| row.get(0),
    )?;
    if active {
        return Ok(true);
    }
    let day_id: Option<i64> = r
        .query_row(
            "SELECT id FROM daily_attendance_records WHERE user_id = ?1 AND work_date = ?2 LIMIT 1",
            params![user_id, day],
            |row| row.get(0),
        )
        .optional()?;
    let Some(day_id) = day_id else {
        return Ok(false);
    };
    let periods: i64 = r.query_row(
        "SELECT count(*) FROM attendance_work_periods WHERE attendance_day_id = ?1",
        [day_id],
        |row| row.get(0),
    )?;
    Ok(periods > 0)
}

fn has_unconfirmed_auto_closed_workday(r: &Reader, user_id: i64, now: Instant) -> Result<bool> {
    let cutoff = now.add_seconds(-7 * 86_400);
    let found: bool = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM workday_sessions
         WHERE user_id = ?1 AND auto_closed = 1 AND auto_close_confirmed_at IS NULL AND start_time >= ?2)",
        params![user_id, cutoff],
        |row| row.get(0),
    )?;
    Ok(found)
}

fn has_overnight_open_workday(
    r: &Reader,
    user_id: i64,
    today: Date,
    tz: twb_core::Tz,
) -> Result<bool> {
    let session: Option<Instant> = r
        .query_row(
            "SELECT start_time FROM workday_sessions WHERE user_id = ?1 AND end_time IS NULL LIMIT 1",
            [user_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(start) = session
        && start.date_in(tz) < today
    {
        return Ok(true);
    }
    let period: Option<Instant> = r
        .query_row(
            "SELECT start_time FROM attendance_work_periods WHERE user_id = ?1 AND end_time IS NULL LIMIT 1",
            [user_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(period.is_some_and(|start| start.date_in(tz) < today))
}

fn bucket_marker_exists(r: &Reader, user_id: i64, bucket_key: &str) -> Result<bool> {
    let found: bool = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM user_smart_notification_dismissals
         WHERE user_id = ?1 AND kind = ?2 AND local_date = ?3)",
        params![user_id, KIND_BREAK_REMINDER, bucket_key],
        |row| row.get(0),
    )?;
    Ok(found)
}

fn record_bucket_marker(tx: &Tx, user_id: i64, bucket_key: &str) -> Result<bool> {
    let added = tx.execute(
        "INSERT OR IGNORE INTO user_smart_notification_dismissals (user_id, local_date, kind, dismissed_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![user_id, bucket_key, KIND_BREAK_REMINDER, tx.now()],
    )?;
    Ok(added == 1)
}

/// Records that this person said "dismiss" for a kind on a local day.
pub fn dismiss(tx: &Tx, user_id: i64, kind: &str, local_date: &str) -> Result<bool> {
    if !KINDS.contains(&kind) || local_date.len() != 10 {
        return Ok(false);
    }
    tx.execute(
        "INSERT OR IGNORE INTO user_smart_notification_dismissals (user_id, local_date, kind, dismissed_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![user_id, local_date, kind, tx.now()],
    )?;
    Ok(true)
}

/// Hours with one decimal for a message, from whole seconds (ties to even, as the old formatting).
fn one_decimal(seconds: i64) -> String {
    let secs = seconds.max(0);
    let whole = secs / 360;
    let rest = secs % 360;
    let tenths = match (rest * 2).cmp(&360) {
        std::cmp::Ordering::Greater => whole + 1,
        std::cmp::Ordering::Less => whole,
        std::cmp::Ordering::Equal if whole % 2 == 0 => whole,
        std::cmp::Ordering::Equal => whole + 1,
    };
    format!("{}.{}", tenths / 10, tenths % 10)
}

fn notice(
    kind: &str,
    title: &str,
    message: String,
    tone: &str,
    priority: &str,
    action: Option<(&str, &str)>,
) -> Notice {
    Notice {
        kind: kind.to_owned(),
        title: title.to_owned(),
        message,
        r#type: tone.to_owned(),
        priority: priority.to_owned(),
        action: action.map(|(label, url)| NoticeAction {
            label: label.to_owned(),
            url: url.to_owned(),
        }),
    }
}

/// The notices for this person now. Records a break marker when a break notice fires (once per bucket).
pub fn build_for_user(tx: &Tx, user: &User, now: Instant) -> Result<Notifications> {
    let max_per = setting_int(tx, "smart_notify_max_per_day", 2);
    let slot_minutes =
        setting_int(tx, "smart_notify_scheduler_slot_minutes", 30).clamp(0, 1440) as u32;
    let long_threshold = setting_hours(tx, "smart_notify_long_timer_hours", "4.0");
    let default_nudge = setting_text(tx, "smart_notify_no_tracking_after", "16:00");
    let default_summary = setting_text(tx, "smart_notify_summary_at", "18:00");
    let default_end_of_day = setting_text(tx, "smart_notify_end_of_day_at", "17:00");
    let default_missed_clock_in = setting_text(tx, "smart_notify_missed_clock_in_at", "09:30");

    let p = prefs(tx, user.id)?;
    let tz = tx.zone_of(user)?;
    let local_now = now.local(tz);
    let today = Date::from_chrono(local_now.date());
    let start = Instant::from_local(today, chrono::NaiveTime::MIN, tz)?;
    let end = Instant::from_local(today.add_days(1), chrono::NaiveTime::MIN, tz)?;

    let nudge_text = p
        .no_tracking_after
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_nudge.clone());
    let summary_text = p
        .summary_at
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_summary.clone());
    let end_text = p
        .end_of_day_time
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_end_of_day.clone());
    let missed_text = p
        .missed_clock_in_at
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_missed_clock_in.clone());

    let nudge_t = parse_hhmm(Some(&nudge_text))
        .or_else(|| parse_hhmm(Some(&default_nudge)))
        .unwrap_or((16, 0));
    let summary_t = parse_hhmm(Some(&summary_text))
        .or_else(|| parse_hhmm(Some(&default_summary)))
        .unwrap_or((18, 0));
    let end_t = parse_hhmm(Some(&end_text))
        .or_else(|| parse_hhmm(Some(&default_end_of_day)))
        .unwrap_or((17, 0));
    let missed_t = parse_hhmm(Some(&missed_text))
        .or_else(|| parse_hhmm(Some(&default_missed_clock_in)))
        .unwrap_or((9, 30));

    let meta = NoticeMeta {
        max_per_day: max_per,
        scheduler_slot_minutes: i64::from(slot_minutes),
        long_timer_hours: long_threshold,
        local_date: today.to_string(),
        enabled: p.is_active && p.enabled,
        no_tracking_after: hhmm(nudge_t.0, nudge_t.1),
        summary_at: hhmm(summary_t.0, summary_t.1),
        end_of_day_at: hhmm(end_t.0, end_t.1),
        missed_clock_in_at: hhmm(missed_t.0, missed_t.1),
        browser_push: p.browser,
    };
    if !p.is_active || !p.enabled {
        return Ok(Notifications {
            notifications: Vec::new(),
            meta,
        });
    }

    let dismissed = dismissed_kinds(tx, user.id, &today)?;
    let is_dismissed = |kind: &str| dismissed.iter().any(|k| k == kind);
    let active = active_timer(tx, user.id)?;
    let (seconds_today, entry_count, _projects) = completed_today(tx, user.id, start, end)?;
    let mut candidates: Vec<Notice> = Vec::new();

    // Long-running active timer.
    if p.long_timer
        && !is_dismissed(KIND_LONG_TIMER)
        && let Some(timer) = active.as_ref()
    {
        let elapsed = now.seconds_since(timer.start_time).max(0);
        if i128::from(elapsed) * 10_000 >= i128::from(long_threshold.raw()) * 3_600 {
            let hours = elapsed / 3600;
            let minutes = (elapsed % 3600) / 60;
            let message = if hours != 0 || minutes != 0 {
                format!("Your timer has been running for about {hours}h {minutes}m — still active?")
            } else {
                format!("Your timer has been running for {long_threshold}h or more — still active?")
            };
            candidates.push(notice(
                KIND_LONG_TIMER,
                "Timer still running",
                message,
                "warning",
                "high",
                None,
            ));
        }
    }

    // No tracking today.
    if p.no_tracking
        && !is_dismissed(KIND_NO_TRACKING)
        && in_hour_slot(local_now, nudge_t.0, slot_minutes)
        && entry_count == 0
        && active.is_none()
    {
        candidates.push(notice(
            KIND_NO_TRACKING,
            "No time logged yet",
            "You have not tracked anything today. Start a timer or add an entry.".to_owned(),
            "info",
            "normal",
            None,
        ));
    }

    // Daily summary.
    if p.daily_summary
        && !is_dismissed(KIND_DAILY_SUMMARY)
        && in_hour_slot(local_now, summary_t.0, slot_minutes)
    {
        candidates.push(notice(
            KIND_DAILY_SUMMARY,
            "Daily summary",
            format!(
                "Today you logged {}h in completed entries.",
                one_decimal(seconds_today)
            ),
            "success",
            "normal",
            None,
        ));
    }

    // Break reminder: once per interval bucket while a timer runs.
    if p.break_reminder
        && !is_dismissed(KIND_BREAK_REMINDER)
        && let Some(timer) = active.as_ref()
    {
        let interval = p.break_interval.clamp(15, 240);
        let elapsed = now.seconds_since(timer.start_time).max(0);
        if elapsed >= interval * 60 {
            let elapsed_minutes = elapsed / 60;
            let bucket = elapsed_minutes / interval;
            let bucket_key = format!("break_{}_{bucket}", timer.id);
            if !bucket_marker_exists(tx, user.id, &bucket_key)?
                && record_bucket_marker(tx, user.id, &bucket_key)?
            {
                let hours = elapsed_minutes / 60;
                let minutes = elapsed_minutes - hours * 60;
                candidates.push(notice(
                    KIND_BREAK_REMINDER,
                    "Time for a break",
                    format!(
                        "You've been tracking for {hours}h {minutes}m. Consider taking a short break."
                    ),
                    "info",
                    "normal",
                    Some(("Pause timer", "/timer/pause")),
                ));
            }
        }
    }

    // Forgotten overnight clock-out.
    if !is_dismissed(KIND_FORGOTTEN_CLOCK_OUT)
        && (has_overnight_open_workday(tx, user.id, today, tz)?
            || has_unconfirmed_auto_closed_workday(tx, user.id, now)?)
    {
        candidates.push(notice(
            KIND_FORGOTTEN_CLOCK_OUT,
            "Forgot to end workday?",
            "You still have an open workday from yesterday. Confirm when you left so today's hours are correct.".to_owned(),
            "warning",
            "high",
            Some(("Correct leave time", "/")),
        ));
    }

    // Missed workday clock-in.
    if p.missed_clock_in
        && !is_dismissed(KIND_MISSED_CLOCK_IN)
        && is_expected_work_day(tx, user.id, today)?
        && !has_workday_started_today(tx, user.id, today)?
        && in_time_slot_after(local_now, missed_t.0, missed_t.1, slot_minutes)
    {
        candidates.push(notice(
            KIND_MISSED_CLOCK_IN,
            "Workday not started",
            "You have not started your workday yet. Press Start Workday when you begin working."
                .to_owned(),
            "warning",
            "high",
            Some(("Start workday", "/")),
        ));
    }

    // End-of-day reminder.
    if p.end_of_day
        && !is_dismissed(KIND_END_OF_DAY)
        && in_hour_slot(local_now, end_t.0, slot_minutes)
    {
        candidates.push(notice(
            KIND_END_OF_DAY,
            "End of day",
            format!(
                "It's nearly end of day. You've logged {}h today.",
                one_decimal(seconds_today)
            ),
            "info",
            "normal",
            Some(("View today's entries", "/time-entries")),
        ));
    }

    candidates.sort_by_key(|n| priority(&n.kind));
    let keep = usize::try_from(max_per.max(0)).unwrap_or(0);
    candidates.truncate(keep);
    Ok(Notifications {
        notifications: candidates,
        meta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u32, minute: u32, second: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 3, 4)
            .unwrap()
            .and_hms_opt(hour, minute, second)
            .unwrap()
    }

    #[test]
    fn slots_and_times_are_read_as_before() {
        assert_eq!(parse_hhmm(Some("16:00")), Some((16, 0)));
        assert_eq!(parse_hhmm(Some(" 9:05 ")), Some((9, 5)));
        assert_eq!(parse_hhmm(Some("24:00")), None);
        assert_eq!(parse_hhmm(Some("16:60")), None);
        assert_eq!(parse_hhmm(Some("1600")), None);
        assert_eq!(parse_hhmm(None), None);
        assert!(in_hour_slot(at(16, 29, 59), 16, 30));
        assert!(!in_hour_slot(at(16, 30, 0), 16, 30));
        assert!(!in_hour_slot(at(15, 59, 0), 16, 30));
        assert!(in_time_slot_after(at(9, 30, 0), 9, 30, 30));
        assert!(in_time_slot_after(at(9, 59, 59), 9, 30, 30));
        assert!(!in_time_slot_after(at(10, 0, 0), 9, 30, 30));
        assert!(!in_time_slot_after(at(9, 29, 59), 9, 30, 30));
    }
}


/// Sends the smart notices of the people who asked for them as browser push messages
/// (old `send_smart_reminder_push_notifications`, every 15 minutes). Safe to run twice.
pub async fn send_reminder_push(app: App) -> Result<()> {
    let ids: Vec<i64> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id FROM users
                 WHERE is_active = 1 AND portal_only = 0 AND smart_notifications_enabled = 1
                   AND (smart_notify_break_reminder = 1 OR smart_notify_end_of_day = 1
                        OR smart_notify_no_tracking = 1 OR smart_notify_missed_clock_in = 1)
                 ORDER BY id",
            )?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<i64>>>()?)
        })
        .await?;
    for id in ids {
        if app.stopping() {
            break;
        }
        let now = app.read(|r| Ok(r.now())).await?;
        let Some(user) = app.read(move |r| User::load(r, id)).await? else {
            continue;
        };
        let notifications = app.write(move |tx| build_for_user(tx, &user, now)).await?;
        for note in notifications.notifications {
            if note.r#type != "info" && note.r#type != "warning" {
                continue;
            }
            let payload = serde_json::json!({
                "kind": note.kind,
                "title": note.title,
                "message": note.message,
                "type": note.r#type,
                "action": note.action.map(|a| serde_json::json!({"url": a.url, "label": a.label})),
            });
            if let Err(error) = twb_core::push::send_to_user(&app, id, &payload).await {
                tracing::warn!("reminder push for user {id} failed: {error}");
            }
        }
    }
    Ok(())
}
