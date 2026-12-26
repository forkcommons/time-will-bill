//! Small parsing helpers for the import and export area: booleans, dates, instants, numbers and
//! the row-level validation shared by the wizard and the old one-shot imports.

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use twb_core::{Date, Dec4, Error, Instant, Result, Tz};

/// "1", "true", "yes", "y" (in any letters) are true; all else is false.
pub fn bool_true(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "y"
    )
}

/// A yes/no flag. Empty is `None` unless `default` says otherwise.
pub fn flag(text: Option<&str>, default: Option<bool>) -> Option<bool> {
    let Some(raw) = text.map(str::trim).filter(|s| !s.is_empty()) else {
        return default;
    };
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "y" | "on" => Some(true),
        "0" | "false" | "no" | "n" | "off" => Some(false),
        _ => default,
    }
}

/// A whole number, or an error text.
pub fn parse_int(text: &str) -> Option<i64> {
    text.trim().replace([' ', '_'], "").parse::<i64>().ok()
}

/// A decimal number; a single comma is taken as the decimal mark when there is no point.
pub fn parse_dec(text: &str) -> Result<Dec4> {
    let s = text.trim().replace([' ', '\u{a0}'], "");
    let normalized = if s.contains('.') || s.matches(',').count() != 1 {
        s.replace(',', "")
    } else {
        s.replace(',', ".")
    };
    Dec4::parse(&normalized).map_err(|e| Error::field("value", e.message))
}

/// A decimal or nothing; empty text is `None`.
pub fn parse_dec_opt(text: Option<&str>) -> Result<Option<Dec4>> {
    match text.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => parse_dec(raw).map(Some),
        None => Ok(None),
    }
}

/// Hours from a decimal text of hours, as whole seconds rounded half-up.
pub fn hours_to_seconds(text: &str) -> Result<i64> {
    let hours = parse_dec(text)?;
    if hours.is_negative() {
        return Err(Error::invalid("Hours cannot be negative."));
    }
    let seconds = hours.raw() as i128 * 3600;
    Ok(((seconds + 5000) / 10000) as i64)
}

/// A clean date `YYYY-MM-DD` from the usual written forms.
pub fn parse_date_flex(text: &str) -> Option<Date> {
    let raw = text.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(d) = Date::parse(raw) {
        return Some(d);
    }
    let (date_part, _) = split_date_time(raw);
    let na = parse_naive_date(date_part)?;
    Some(Date::from_chrono(na))
}

fn parse_naive_date(text: &str) -> Option<NaiveDate> {
    let t = text.trim();
    for fmt in ["%Y-%m-%d", "%d/%m/%Y", "%m/%d/%Y", "%Y/%m/%d"] {
        if let Ok(d) = NaiveDate::parse_from_str(t, fmt) {
            return Some(d);
        }
    }
    None
}

fn parse_naive_time(text: &str) -> Option<NaiveTime> {
    let t = text.trim();
    for fmt in ["%H:%M:%S", "%H:%M", "%H.%M", "%I:%M:%S %p", "%I:%M %p"] {
        if let Ok(v) = NaiveTime::parse_from_str(t, fmt) {
            return Some(v);
        }
    }
    None
}

fn split_date_time(raw: &str) -> (&str, Option<&str>) {
    let t = raw.trim();
    if let Some((d, rest)) = t.split_once('T') {
        return (d, Some(rest.trim_end_matches('Z')));
    }
    if let Some((d, rest)) = t.split_once(' ') {
        return (d, Some(rest));
    }
    (t, None)
}

/// An instant from a written date and time. Times without a zone are local in `tz`.
pub fn parse_instant(text: &str, tz: Tz) -> Option<Instant> {
    let raw = text.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(&raw.replace(' ', "T")) {
        return Instant::parse(
            &dt.with_timezone(&chrono::Utc)
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
        )
        .ok();
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Instant::parse(
            &dt.with_timezone(&chrono::Utc)
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
        )
        .ok();
    }
    let (date_part, time_part) = split_date_time(raw);
    let date = parse_naive_date(date_part)?;
    let time = match time_part {
        Some(t) if !t.is_empty() => parse_naive_time(t)?,
        _ => NaiveTime::from_hms_opt(0, 0, 0)?,
    };
    let na = NaiveDateTime::new(date, time);
    let d = Date::from_chrono(na.date());
    Instant::from_local(d, na.time(), tz).ok()
}

/// Instant formatted as a local date and time without zone, as the old exports wrote it.
pub fn local_stamp(instant: Instant, tz: Tz) -> String {
    instant.local(tz).format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// "HH:MM:SS" of whole seconds.
pub fn clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

/// Hours with two decimals from seconds.
pub fn hours(seconds: i64) -> Dec4 {
    Dec4::hours_from_seconds(seconds.max(0))
        .map(|d| d.round_to(2).unwrap_or(Dec4::ZERO))
        .unwrap_or(Dec4::ZERO)
}

/// Escape a value for `LIKE` with `ESCAPE '\'`.
pub fn like_pattern(text: &str) -> String {
    format!(
        "%{}%",
        text.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

/// ISO week of a date: (year, week, Monday, Sunday).
pub fn iso_week(date: Date) -> (i32, u32, Date, Date) {
    let na = date.chrono();
    let iso = na.iso_week();
    let monday =
        NaiveDate::from_isoywd_opt(iso.year(), iso.week(), chrono::Weekday::Mon).unwrap_or(na);
    let sunday = monday + chrono::Duration::days(6);
    (
        iso.year(),
        iso.week(),
        Date::from_chrono(monday),
        Date::from_chrono(sunday),
    )
}

/// Monday of the week that holds `date` (ISO).
pub fn week_start(date: Date) -> Date {
    iso_week(date).2
}

/// Title case of an old status like `in_progress` -> `In Progress`.
pub fn title_words(text: &str) -> String {
    text.split('_')
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A date range from query text with the old default of the last 30 days.
pub fn range_or_last_30(
    start: Option<&str>,
    end: Option<&str>,
    today: Date,
) -> Result<(Date, Date)> {
    let end = match end.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Date::parse(raw)
            .map_err(|_| Error::field("end_date", "Enter a date, like 2026-03-04."))?,
        None => today,
    };
    let start = match start.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Date::parse(raw)
            .map_err(|_| Error::field("start_date", "Enter a date, like 2026-03-04."))?,
        None => end.add_days(-30),
    };
    if start > end {
        return Err(Error::field(
            "end_date",
            "The end date is before the start date.",
        ));
    }
    Ok((start, end))
}

/// Both dates given, as the two API doors require.
pub fn required_range(start: Option<&str>, end: Option<&str>) -> Result<(Date, Date)> {
    let start_raw = start.map(str::trim).filter(|s| !s.is_empty());
    let end_raw = end.map(str::trim).filter(|s| !s.is_empty());
    let (Some(s), Some(e)) = (start_raw, end_raw) else {
        return Err(Error::field(
            "start_date",
            "start_date and end_date are required (YYYY-MM-DD)",
        ));
    };
    let start =
        Date::parse(s).map_err(|_| Error::field("start_date", "Enter a date, like 2026-03-04."))?;
    let end =
        Date::parse(e).map_err(|_| Error::field("end_date", "Enter a date, like 2026-03-04."))?;
    if start > end {
        return Err(Error::field(
            "end_date",
            "The end date is before the start date.",
        ));
    }
    Ok((start, end))
}

/// The date part of an instant in the office zone.
pub fn instant_date(instant: Instant, tz: Tz) -> Date {
    instant.date_in(tz)
}

/// First instant of a local day.
pub fn day_start(date: Date, tz: Tz) -> Option<Instant> {
    Instant::from_local(date, NaiveTime::from_hms_opt(0, 0, 0)?, tz).ok()
}

/// True when the date is a Saturday or Sunday.
pub fn is_weekend(date: Date) -> bool {
    matches!(
        date.chrono().weekday(),
        chrono::Weekday::Sat | chrono::Weekday::Sun
    )
}

/// Minutes of a time value, if any (kept for callers of `parse_instant`).
pub fn _unused(_: NaiveDateTime) -> u32 {
    0
}

pub fn _seconds_of_day(t: NaiveTime) -> u32 {
    t.num_seconds_from_midnight()
}

pub fn _day_of_year(d: NaiveDate) -> u32 {
    d.ordinal()
}
