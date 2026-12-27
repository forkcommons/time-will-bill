//! The rules of the time area, as the old program had them (app/utils/time_rounding.py,
//! app/services/timesheet_service.py, app/utils/time_entry_validation.py, app/utils/billable.py).

use chrono::{Duration as ChronoDuration, NaiveDateTime, Timelike};
use twb_core::{Date, Error, Instant, Reader, Result, User};

/// The rounding that holds for one person: the office policy, or their own when it is not enforced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rounding {
    pub enabled: bool,
    pub minutes: i64,
    /// "nearest", "up", "down" or "boundary".
    pub method: Method,
    pub minimum_minutes: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Nearest,
    Up,
    Down,
    Boundary,
}

impl Method {
    pub fn parse(text: &str) -> Method {
        match text.trim().to_ascii_lowercase().as_str() {
            "up" => Method::Up,
            "down" => Method::Down,
            "boundary" => Method::Boundary,
            _ => Method::Nearest,
        }
    }
}

/// The office policy. `minutes <= 1` is exact time.
pub fn global_policy(r: &Reader) -> Result<Rounding> {
    let minutes: i64 = r.setting("rounding_minutes")?;
    let method: String = r.setting("rounding_method")?;
    let minimum: i64 = r.setting("rounding_minimum_minutes")?;
    let enforced: bool = r.setting("rounding_enforce_global")?;
    let _ = enforced;
    Ok(Rounding {
        enabled: true,
        minutes,
        method: Method::parse(&method),
        minimum_minutes: minimum,
    })
}

/// The rounding of one person, from the columns of `users` and the office policy.
pub fn rounding_for(r: &Reader, user_id: i64) -> Result<Rounding> {
    let global = global_policy(r)?;
    let enforced: bool = r.setting("rounding_enforce_global")?;
    if enforced {
        return Ok(Rounding {
            enabled: global.enabled,
            minutes: global.minutes,
            method: global.method,
            minimum_minutes: global.minimum_minutes,
        });
    }
    let row = r.query_row(
        "SELECT time_rounding_enabled, time_rounding_minutes, time_rounding_method,
                    time_rounding_minimum_minutes FROM users WHERE id = ?1",
        [user_id],
        |x| {
            Ok((
                x.get::<_, Option<bool>>(0)?.unwrap_or(true),
                x.get::<_, Option<i64>>(1)?.unwrap_or(1),
                x.get::<_, Option<String>>(2)?
                    .unwrap_or_else(|| "nearest".to_owned()),
                x.get::<_, Option<i64>>(3)?.unwrap_or(0),
            ))
        },
    );
    let (enabled, mut minutes, method_text, mut minimum) = match row {
        Ok(v) => v,
        Err(twb_core::rusqlite::Error::QueryReturnedNoRows) => (true, 1, "nearest".to_owned(), 0),
        Err(e) => return Err(e.into()),
    };
    let mut method = Method::parse(&method_text);
    if enabled && minutes <= 1 {
        minutes = global.minutes;
    }
    if method == Method::Nearest {
        method = global.method;
    }
    if minimum == 0 {
        minimum = global.minimum_minutes;
    }
    Ok(Rounding {
        enabled,
        minutes,
        method,
        minimum_minutes: minimum,
    })
}

/// Round a duration in seconds. `boundary` behaves as `nearest` here; see [`round_entry_boundaries`].
pub fn round_time_duration(duration_seconds: i64, rounding_minutes: i64, method: Method) -> i64 {
    if rounding_minutes <= 1 {
        return duration_seconds;
    }
    let seconds = duration_seconds.max(0);
    let interval = rounding_minutes.saturating_mul(60);
    if interval <= 0 {
        return seconds;
    }
    let minutes = match method {
        Method::Up => (seconds as u64).div_ceil(interval as u64) as i64,
        Method::Down => seconds / interval,
        Method::Nearest | Method::Boundary => (seconds + interval / 2) / interval,
    };
    minutes * interval
}

/// Raise a duration to at least `minimum_minutes` (0 or less = no floor).
pub fn apply_minimum_duration(duration_seconds: i64, minimum_minutes: i64) -> i64 {
    if minimum_minutes <= 0 {
        return duration_seconds;
    }
    duration_seconds.max(minimum_minutes * 60)
}

pub fn apply_user_rounding(duration_seconds: i64, rounding: &Rounding) -> i64 {
    if !rounding.enabled {
        return apply_minimum_duration(duration_seconds, rounding.minimum_minutes);
    }
    let rounded = if rounding.method == Method::Boundary {
        duration_seconds
    } else {
        round_time_duration(duration_seconds, rounding.minutes, rounding.method)
    };
    apply_minimum_duration(rounded, rounding.minimum_minutes)
}

/// Start rounded DOWN and end rounded UP to the interval, on the wall clock (as the old program).
pub fn round_entry_boundaries(
    start: NaiveDateTime,
    end: NaiveDateTime,
    rounding_minutes: i64,
) -> (NaiveDateTime, NaiveDateTime) {
    if rounding_minutes <= 1 {
        return (start, end);
    }
    let interval = rounding_minutes;
    let floor_start = {
        let total = start.hour() as i64 * 60 + start.minute() as i64;
        let floored = (total / interval) * interval;
        start
            .date()
            .and_hms_opt((floored / 60) as u32, (floored % 60) as u32, 0)
            .unwrap_or(start)
    };
    let ceil_end = {
        let on_boundary = end.second() == 0
            && end.nanosecond() == 0
            && ((end.hour() as i64 * 60 + end.minute() as i64) % interval == 0);
        if on_boundary {
            end.date()
                .and_hms_opt(end.hour(), end.minute(), 0)
                .unwrap_or(end)
        } else {
            let mut total = end.hour() as i64 * 60 + end.minute() as i64;
            if end.second() > 0 || end.nanosecond() > 0 {
                total += 1;
            }
            let ceiled = (total as u64).div_ceil(interval as u64) as i64 * interval;
            let day_start = end
                .date()
                .and_hms_opt(0, 0, 0)
                .unwrap_or_else(|| end.date().and_hms_opt(0, 0, 0).unwrap_or(end));
            day_start + ChronoDuration::minutes(ceiled)
        }
    };
    let mut rounded_end = ceil_end;
    if rounded_end <= floor_start {
        rounded_end = floor_start + ChronoDuration::minutes(interval);
    }
    (floor_start, rounded_end)
}

pub fn get_calendar_snap_minutes(rounding: &Rounding) -> i64 {
    let minutes = rounding.minutes;
    if !rounding.enabled || minutes <= 1 || ![5, 10, 15, 30, 60].contains(&minutes) {
        15
    } else {
        minutes
    }
}

pub fn format_rounding_interval(minutes: i64) -> String {
    if minutes <= 1 {
        "No rounding (exact time)".to_owned()
    } else if minutes == 60 {
        "1 hour".to_owned()
    } else if minutes >= 60 {
        let hours = minutes / 60;
        format!("{hours} hour{}", if hours > 1 { "s" } else { "" })
    } else {
        format!("{minutes} minute{}", if minutes > 1 { "s" } else { "" })
    }
}

pub fn available_rounding_intervals() -> Vec<(i64, &'static str)> {
    vec![
        (1, "No rounding / use system default"),
        (5, "5 minutes"),
        (10, "10 minutes"),
        (15, "15 minutes"),
        (30, "30 minutes"),
        (60, "1 hour"),
    ]
}

pub fn available_rounding_methods() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "nearest",
            "Round to nearest",
            "Round the total duration to the nearest interval",
        ),
        (
            "up",
            "Always round up",
            "Always round the total duration up to the next interval",
        ),
        (
            "down",
            "Always round down",
            "Always round the total duration down to the previous interval",
        ),
        (
            "boundary",
            "Round start/end to boundaries",
            "Round start time down and end time up to interval markers (e.g. 09:46–09:54 → 09:45–09:55)",
        ),
    ]
}

pub fn available_minimum_durations() -> Vec<(i64, &'static str)> {
    vec![
        (0, "No minimum"),
        (5, "5 minutes"),
        (10, "10 minutes"),
        (15, "15 minutes"),
        (30, "30 minutes"),
        (60, "1 hour"),
    ]
}

/// The end credited after idleness: last activity + idle window, capped at now.
pub fn idle_credited_stop_time(
    last_active: Option<Instant>,
    start: Instant,
    now: Instant,
    idle_minutes: i64,
) -> Instant {
    let minutes = idle_minutes.clamp(1, 480);
    let base = last_active.unwrap_or(start);
    let stop = base.add_seconds(minutes * 60);
    if stop > now { now } else { stop }
}

// ---- timesheet hours ----

const MAX_SECONDS: i64 = 24 * 3600;

fn digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        None
    } else {
        text.parse().ok()
    }
}

/// Seconds from what people type: "1:30", "1.5", "1,5", "90m", "2h", "1h 30m".
/// None if empty or wrong. Zero and anything longer than a day are wrong too.
pub fn parse_hours(raw: &str) -> Option<i64> {
    let text = raw.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    let seconds = parse_hours_seconds(&text)?;
    if seconds <= 0 || seconds > MAX_SECONDS {
        return None;
    }
    Some(seconds)
}

fn parse_hours_seconds(text: &str) -> Option<i64> {
    // H:MM
    if let Some((h, m)) = text.split_once(':')
        && !m.contains(':')
        && h.len() <= 2
        && m.len() == 2
        && m.bytes().all(|b| b.is_ascii_digit())
        && let Some(mm) = digits(m)
        && mm <= 59
        && let Some(hh) = digits(h)
    {
        return Some(hh as i64 * 3600 + mm as i64 * 60);
    }
    // 1h 30m / 2h 30 / 1h
    if let Some(pos) = text.find('h') {
        let hour_part = text[..pos].trim();
        let rest = text[pos + 1..].trim();
        if !hour_part.is_empty()
            && hour_part.len() <= 2
            && hour_part.bytes().all(|b| b.is_ascii_digit())
        {
            let hours: i64 = hour_part.parse().ok()?;
            if rest.is_empty() {
                return Some(hours * 3600);
            }
            let minutes_text = rest.strip_suffix('m').map(str::trim).unwrap_or(rest);
            if !minutes_text.is_empty()
                && minutes_text.len() <= 2
                && minutes_text.bytes().all(|b| b.is_ascii_digit())
            {
                let minutes: i64 = minutes_text.parse().ok()?;
                return Some(hours * 3600 + minutes * 60);
            }
            return None;
        }
    }
    // 90m
    if let Some(number) = text.strip_suffix('m') {
        let number = number.trim();
        if !number.is_empty() && number.len() <= 4 && number.bytes().all(|b| b.is_ascii_digit()) {
            let minutes: i64 = number.parse().ok()?;
            return Some(minutes * 60);
        }
        return None;
    }
    // 1.5 / 1,5 / 1.5h / 2h
    let number = text.strip_suffix('h').map(str::trim).unwrap_or(text);
    let normalized = number.replace(',', ".");
    let (whole, fraction) = normalized.split_once('.').unwrap_or((&normalized, ""));
    if whole.is_empty()
        || whole.len() > 2
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || (normalized.contains('.') && fraction.is_empty())
    {
        return None;
    }
    let whole_v: i64 = whole.parse().ok()?;
    if fraction.is_empty() {
        return Some(whole_v * 3600);
    }
    // Decimal hours rounded half-up to the second.
    let scale = 10i64.checked_pow(fraction.len() as u32)?;
    let frac_v: i64 = fraction.parse().ok()?;
    let seconds = (whole_v * scale + frac_v) * 3600;
    Some((seconds + scale / 2) / scale)
}

/// "1:05", the way Harvest shows hours.
pub fn fmt_hm(seconds: i64) -> String {
    let minutes = (seconds.max(0) + 30) / 60;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// The first day of the week of a day (Monday first, as the old timesheet).
pub fn week_start(day: Date) -> Date {
    day.week_start(1)
}

/// The duration a person types in the manual form or in the break box.
/// Accepts HH:MM ("1:30"), compact HMM/HHMM ("0100" = 1h, "130" = 1h30),
/// decimal hours with unit or separator ("1h", "1.5", "1,5"), and plain minutes ("45").
pub fn parse_duration_to_seconds(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((h, m)) = s.split_once(':')
        && !m.contains(':')
        && !h.is_empty()
        && h.len() <= 3
        && h.bytes().all(|b| b.is_ascii_digit())
        && m.len() == 2
        && m.bytes().all(|b| b.is_ascii_digit())
    {
        let minutes: i64 = m.parse().ok()?;
        if minutes > 59 {
            return None;
        }
        let hours: i64 = h.parse().ok()?;
        return Some(hours * 3600 + minutes * 60);
    }
    if (s.len() == 3 || s.len() == 4) && s.bytes().all(|b| b.is_ascii_digit()) {
        let (hours, minutes) = if s.len() == 3 {
            (&s[..1], &s[1..])
        } else {
            (&s[..2], &s[2..])
        };
        let minutes: i64 = minutes.parse().ok()?;
        if minutes >= 60 {
            return None;
        }
        let hours: i64 = hours.parse().ok()?;
        return Some(hours * 3600 + minutes * 60);
    }
    let lower = s.to_ascii_lowercase();
    let strip_h = |text: &str| -> Option<(i64, i64)> {
        // hours with up to 2 decimals, optional h
        let number = text.strip_suffix('h').map(str::trim).unwrap_or(text);
        let normalized = number.replace(',', ".");
        let (whole, fraction) = normalized.split_once('.').unwrap_or((&normalized, ""));
        if whole.is_empty()
            || whole.len() > 3
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || !fraction.bytes().all(|b| b.is_ascii_digit())
            || (normalized.contains('.') && fraction.is_empty())
            || fraction.len() > 2
        {
            return None;
        }
        Some((whole.len() as i64, fraction.len() as i64))
    };
    if lower.ends_with('h') && strip_h(&lower).is_some() {
        let number = lower.strip_suffix('h').unwrap_or("").trim();
        let normalized = number.replace(',', ".");
        let (whole, fraction) = normalized.split_once('.').unwrap_or((&normalized, ""));
        let whole_v: i64 = whole.parse().ok()?;
        let scale = 10i64.pow(fraction.len() as u32);
        let frac_v: i64 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().ok()?
        };
        let seconds = (whole_v * scale + frac_v) * 3600;
        return Some((seconds + scale / 2) / scale);
    }
    // decimal hours with a separator only
    {
        let normalized = lower.replace(',', ".");
        if let Some((whole, fraction)) = normalized.split_once('.')
            && whole.len() <= 2
            && !whole.is_empty()
            && whole.bytes().all(|b| b.is_ascii_digit())
            && !fraction.is_empty()
            && fraction.len() <= 2
            && fraction.bytes().all(|b| b.is_ascii_digit())
        {
            let whole_v: i64 = whole.parse().ok()?;
            let scale = 10i64.pow(fraction.len() as u32);
            let frac_v: i64 = fraction.parse().ok()?;
            let seconds = (whole_v * scale + frac_v) * 3600;
            return Some((seconds + scale / 2) / scale);
        }
    }
    if s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit()) {
        let minutes: i64 = s.parse().ok()?;
        return Some(minutes * 60);
    }
    None
}

/// The billable flag of a new hour: a non-billable client always locks it off; otherwise what the
/// person asked; otherwise the task, then the project, then the client. (Plan line 6.)
pub fn resolve_default_billable(
    client_billable: Option<bool>,
    project_billable: Option<bool>,
    task_billable: Option<bool>,
    requested: Option<bool>,
) -> bool {
    if client_billable == Some(false) {
        return false;
    }
    if let Some(r) = requested {
        return r;
    }
    if let Some(t) = task_billable {
        return t;
    }
    if let Some(p) = project_billable {
        return p;
    }
    if let Some(c) = client_billable {
        return c;
    }
    true
}

/// The admin settings on what an hour needs.
#[derive(Debug, Clone, Copy)]
pub struct Requirements {
    pub require_task: bool,
    pub require_description: bool,
    pub min_length: i64,
}

pub fn requirements(r: &Reader) -> Result<Requirements> {
    Ok(Requirements {
        require_task: r.setting("time_entry_require_task")?,
        require_description: r.setting("time_entry_require_description")?,
        min_length: r.setting("time_entry_description_min_length")?,
    })
}

/// Check the requirements; a failure has the code the old program used.
pub fn validate_requirements(
    req: &Requirements,
    project_id: Option<i64>,
    task_id: Option<i64>,
    notes: Option<&str>,
) -> Result<()> {
    if !req.require_task && !req.require_description {
        return Ok(());
    }
    if req.require_task && project_id.is_some() && task_id.is_none() {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_REQUEST,
            "task_required",
            "A task must be selected when logging time for a project",
        ));
    }
    if req.require_description {
        let text = notes.unwrap_or("").trim();
        if text.is_empty() {
            return Err(Error::new(
                twb_core::axum::http::StatusCode::BAD_REQUEST,
                "description_required",
                "A description is required when logging time",
            ));
        }
        let min = req.min_length.max(0) as usize;
        if text.chars().count() < min {
            return Err(Error::new(
                twb_core::axum::http::StatusCode::BAD_REQUEST,
                "description_too_short",
                format!("Description must be at least {min} characters"),
            ));
        }
    }
    Ok(())
}

/// Can this person edit the schedule (times, project, task) of an entry of `owner_id`?
pub fn may_edit_schedule(user: &User, owner_id: i64) -> bool {
    user.is_admin || (user.id == owner_id && user.can("edit_own_time_entries"))
}

/// Can this person see an entry of `owner_id`?
pub fn may_view(user: &User, owner_id: i64) -> bool {
    user.is_admin || user.id == owner_id || user.can("view_all_time_entries")
}

/// Can this person change an entry of `owner_id`? (owners may, admins may, edit_all may)
pub fn may_edit(user: &User, owner_id: i64) -> bool {
    if user.is_admin || user.id == owner_id {
        return true;
    }
    user.can("edit_all_time_entries")
}

/// Can this person delete an entry of `owner_id`?
pub fn may_delete(user: &User, owner_id: i64) -> bool {
    if user.is_admin || user.id == owner_id {
        return true;
    }
    user.can("delete_all_time_entries")
}

/// The allowed `source` values of the API.
pub const SOURCES: &[&str] = &["manual", "auto", "api", "template", "bulk", "agent"];

/// Every stored `source`, also the ones the old imports wrote: `data_import.py` used `import`
/// and `toggl`, `harvest_move/load.py` used `harvest`. Imported hours keep their source.
pub const STORED_SOURCES: &[&str] = &[
    "manual", "auto", "api", "template", "bulk", "agent", "import", "toggl", "harvest",
];

pub fn source_or_manual(source: Option<&str>) -> String {
    match source.map(str::trim) {
        Some(s) if STORED_SOURCES.contains(&s) => s.to_owned(),
        _ => "manual".to_owned(),
    }
}

/// "HH:MM:SS".
pub fn format_clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

/// Hours with two decimals for a duration in seconds.
pub fn hours_decimal(seconds: i64, rounding: Option<&Rounding>) -> Result<twb_core::Dec4> {
    let _ = rounding;
    twb_core::Dec4::hours_from_seconds(seconds.max(0))?.round_to(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn rounding_matches_the_old_program() {
        assert_eq!(round_time_duration(449, 15, Method::Nearest), 0);
        assert_eq!(round_time_duration(450, 15, Method::Nearest), 900);
        assert_eq!(round_time_duration(900, 15, Method::Nearest), 900);
        assert_eq!(round_time_duration(901, 15, Method::Up), 1800);
        assert_eq!(round_time_duration(901, 15, Method::Down), 900);
        assert_eq!(round_time_duration(59, 1, Method::Up), 59);
        assert_eq!(apply_minimum_duration(300, 15), 900);
        assert_eq!(apply_minimum_duration(1200, 15), 1200);
    }

    #[test]
    fn boundary_rounds_start_down_and_end_up() {
        let (s, e) = round_entry_boundaries(
            local("2026-03-04 09:46:20"),
            local("2026-03-04 09:54:10"),
            5,
        );
        assert_eq!(s, local("2026-03-04 09:45:00"));
        assert_eq!(e, local("2026-03-04 09:55:00"));
        let (s, e) = round_entry_boundaries(
            local("2026-03-04 23:50:00"),
            local("2026-03-04 23:56:00"),
            15,
        );
        assert_eq!(s, local("2026-03-04 23:45:00"));
        assert_eq!(e, local("2026-03-05 00:00:00"));
        let (s, e) = round_entry_boundaries(
            local("2026-03-04 10:00:00"),
            local("2026-03-04 10:00:00"),
            15,
        );
        assert_eq!(e, local("2026-03-04 10:15:00"));
        let _ = s;
    }

    #[test]
    fn typed_hours_are_read_like_the_old_timesheet() {
        assert_eq!(parse_hours("1:30"), Some(5400));
        assert_eq!(parse_hours("1.5"), Some(5400));
        assert_eq!(parse_hours("1,5"), Some(5400));
        assert_eq!(parse_hours("90m"), Some(5400));
        assert_eq!(parse_hours("2h"), Some(7200));
        assert_eq!(parse_hours("1h 30m"), Some(5400));
        assert_eq!(parse_hours("0"), None);
        assert_eq!(parse_hours("25:00"), None);
        assert_eq!(parse_hours(""), None);
        assert_eq!(fmt_hm(3900), "1:05");
        assert_eq!(fmt_hm(59), "0:01");
    }

    #[test]
    fn typed_durations_for_the_manual_form() {
        assert_eq!(parse_duration_to_seconds("1:30"), Some(5400));
        assert_eq!(parse_duration_to_seconds("0100"), Some(3600));
        assert_eq!(parse_duration_to_seconds("130"), Some(5400));
        assert_eq!(parse_duration_to_seconds("1h"), Some(3600));
        assert_eq!(parse_duration_to_seconds("1.5"), Some(5400));
        assert_eq!(parse_duration_to_seconds("1,5"), Some(5400));
        assert_eq!(parse_duration_to_seconds("45"), Some(2700));
        assert_eq!(parse_duration_to_seconds(""), None);
        assert_eq!(parse_duration_to_seconds("1:75"), None);
    }

    #[test]
    fn billable_follows_the_task_then_the_project_then_the_client() {
        assert!(!resolve_default_billable(
            Some(true),
            Some(true),
            Some(false),
            None
        ));
        assert!(!resolve_default_billable(
            Some(true),
            Some(false),
            None,
            None
        ));
        assert!(!resolve_default_billable(
            Some(false),
            Some(true),
            Some(true),
            Some(true)
        ));
        assert!(!resolve_default_billable(
            Some(true),
            Some(true),
            Some(true),
            Some(false)
        ));
        assert!(resolve_default_billable(Some(true), Some(true), None, None));
    }
}
