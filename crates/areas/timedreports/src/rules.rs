//! The rules of scheduled reports, as the old `app/services/scheduled_report_service.py`.

use chrono::{Datelike, NaiveTime};
use serde_json::Value;
use twb_core::{Date, Error, Instant, Result, Tz};

/// The old `_calculate_next_run: cadence` choices.
pub const CADENCES: [&str; 4] = ["daily", "weekly", "monthly", "custom-cron"];
/// The old `_get_recipients_for_field_value: distribution_mode` choices.
pub const DISTRIBUTION_MODES: [&str; 3] = ["mapping", "template", "single"];

fn at_eight(date: Date, tz: Tz) -> Result<Instant> {
    let eight =
        NaiveTime::from_hms_opt(8, 0, 0).ok_or_else(|| Error::internal("08:00 is a valid time"))?;
    Instant::from_local(date, eight, tz)
}

/// A simple cron line of the form `minute hour day month weekday`, as the screen builds it from
/// chosen days and an hour (for example `0 9 * * 1,3`). Anything else is `None`.
struct SimpleCron {
    minute: u32,
    hour: u32,
    day: Option<u32>,
    month: Option<u32>,
    /// 0 = Sunday, 1 = Monday, ..., 6 = Saturday.
    weekdays: Option<Vec<u32>>,
}

fn single_number(text: &str) -> Option<u32> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse::<u32>().ok()
}

fn parse_simple_cron(cron: &str) -> Option<SimpleCron> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    if fields.len() != 5 {
        return None;
    }
    let minute = single_number(fields[0]).filter(|v| *v <= 59)?;
    let hour = single_number(fields[1]).filter(|v| *v <= 23)?;
    let day = if fields[2] == "*" {
        None
    } else {
        Some(single_number(fields[2]).filter(|v| (1..=31).contains(v))?)
    };
    let month = if fields[3] == "*" {
        None
    } else {
        Some(single_number(fields[3]).filter(|v| (1..=12).contains(v))?)
    };
    let weekdays = if fields[4] == "*" {
        None
    } else {
        let mut days: Vec<u32> = Vec::new();
        for part in fields[4].split(',') {
            let value = single_number(part).filter(|v| *v <= 7)? % 7;
            if !days.contains(&value) {
                days.push(value);
            }
        }
        if days.is_empty() {
            return None;
        }
        Some(days)
    };
    Some(SimpleCron {
        minute,
        hour,
        day,
        month,
        weekdays,
    })
}

/// The first moment after `now` that a simple cron matches, in the office time zone.
fn next_simple(cron: &SimpleCron, now: Instant, office: Tz) -> Option<Instant> {
    let local = now.local(office);
    let today = Date::from_chrono(local.date());
    let time = NaiveTime::from_hms_opt(cron.hour, cron.minute, 0)?;
    for offset in 0..(366 * 4) {
        let date = today.add_days(offset);
        if let Some(month) = cron.month
            && date.month() != month
        {
            continue;
        }
        if let Some(day) = cron.day
            && date.day() != day
        {
            continue;
        }
        if let Some(weekdays) = &cron.weekdays {
            let weekday = (date.weekday_from_monday() + 1) % 7;
            if !weekdays.contains(&weekday) {
                continue;
            }
        }
        let instant = Instant::from_local(date, time, office).ok()?;
        if instant > now {
            return Some(instant);
        }
    }
    None
}

/// The old `_calculate_next_run`: daily, weekly and monthly at 08:00 of the office time zone.
/// A custom cron line of the simple form (`minute hour day month weekday`) runs at its chosen
/// time; a cron line the program cannot read and an unknown cadence run the next day at 08:00, as
/// the old program did.
pub fn calculate_next_run(
    now: Instant,
    office: Tz,
    cadence: &str,
    cron: Option<&str>,
) -> Result<Instant> {
    let local = now.local(office);
    let date = Date::from_chrono(local.date());
    match cadence {
        "weekly" => {
            let today = i64::from(date.weekday_from_monday());
            let mut days = (7 - today) % 7;
            if days == 0 {
                days = 7;
            }
            at_eight(date.add_days(days), office)
        }
        "monthly" => {
            let (year, month) = if local.month() == 12 {
                (local.year() + 1, 1)
            } else {
                (local.year(), local.month() + 1)
            };
            at_eight(Date::new(year, month, 1)?, office)
        }
        "custom-cron" => {
            if let Some(parsed) = cron.and_then(parse_simple_cron)
                && let Some(next) = next_simple(&parsed, now, office)
            {
                return Ok(next);
            }
            at_eight(date.add_days(1), office)
        }
        // daily and anything else: the next day at 08:00.
        _ => at_eight(date.add_days(1), office),
    }
}

/// A date from `YYYY-MM-DD` or an ISO instant (the first ten characters of the text).
pub fn parse_date_loose(text: &str) -> Option<Date> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(date) = Date::parse(trimmed) {
        return Some(date);
    }
    let head: String = trimmed.chars().take(10).collect();
    Date::parse(&head).ok()
}

/// The old `_get_recipients_for_field_value`: mapping, template or the default recipients.
pub fn recipients_for_field_value(
    distribution_mode: Option<&str>,
    template: Option<&str>,
    field_value: &str,
    default_recipients: &[String],
    mapping_email: Option<&str>,
) -> Vec<String> {
    match distribution_mode.unwrap_or("single") {
        "mapping" => match mapping_email.map(str::trim).filter(|e| !e.is_empty()) {
            Some(email) => vec![email.to_owned()],
            None => {
                tracing::warn!(
                    "No email mapping found for {field_value}, using default recipients"
                );
                default_recipients.to_vec()
            }
        },
        "template" => match template {
            Some(t) if t.contains("{value}") || t.contains("{value_lower}") => {
                let email = t
                    .replace("{value_lower}", &field_value.to_lowercase())
                    .replace("{value}", field_value);
                vec![email]
            }
            other => {
                tracing::warn!("Invalid email template '{other:?}', using default recipients");
                default_recipients.to_vec()
            }
        },
        _ => default_recipients.to_vec(),
    }
}

/// The previous calendar month of a day: first and last day.
pub fn previous_month(today: Date) -> Result<(Date, Date)> {
    let year = today.year();
    let month = today.month();
    let first_this = Date::new(year, month, 1)?;
    let last_prev = first_this.add_days(-1);
    let first_prev = Date::new(last_prev.year(), last_prev.month(), 1)?;
    Ok((first_prev, last_prev))
}

/// A custom field value as the old `str(value).strip()`, or `None` when it is empty.
pub fn field_value_text(value: &Value) -> Option<String> {
    let text = match value {
        Value::Null => return None,
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    };
    let trimmed = text.trim().to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// A date and time of the office clock in words for the generated line of a mail.
pub fn local_stamp(instant: Instant, office: Tz) -> String {
    instant.local(office).format("%Y-%m-%d %H:%M").to_string()
}

/// A text or number value of a filter (`true`, `1`, `false`, `0`).
pub fn flag(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "on" | "yes"
        ),
        _ => false,
    }
}

/// A whole number of a filter: a number or numeric text.
pub fn number_of(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twb_core::time::zone;

    fn at(text: &str) -> Instant {
        Instant::parse(text).unwrap()
    }

    #[test]
    fn next_run_follows_the_old_calendar() {
        let utc = zone("UTC").unwrap();
        // Wednesday 4 March 2026, 10:00 UTC.
        let now = at("2026-03-04T10:00:00Z");
        assert_eq!(
            calculate_next_run(now, utc, "daily", None)
                .unwrap()
                .to_string(),
            "2026-03-05T08:00:00Z"
        );
        assert_eq!(
            calculate_next_run(now, utc, "weekly", None)
                .unwrap()
                .to_string(),
            "2026-03-09T08:00:00Z"
        );
        assert_eq!(
            calculate_next_run(now, utc, "monthly", None)
                .unwrap()
                .to_string(),
            "2026-04-01T08:00:00Z"
        );
        assert_eq!(
            calculate_next_run(now, utc, "custom-cron", Some("0 8 * * *"))
                .unwrap()
                .to_string(),
            "2026-03-05T08:00:00Z"
        );
        assert_eq!(
            calculate_next_run(now, utc, "whatever", None)
                .unwrap()
                .to_string(),
            "2026-03-05T08:00:00Z"
        );
        // Monday: a week ahead.
        let monday = at("2026-03-09T06:00:00Z");
        assert_eq!(
            calculate_next_run(monday, utc, "weekly", None)
                .unwrap()
                .to_string(),
            "2026-03-16T08:00:00Z"
        );
        // December: the next month is January of the next year.
        let december = at("2026-12-20T10:00:00Z");
        assert_eq!(
            calculate_next_run(december, utc, "monthly", None)
                .unwrap()
                .to_string(),
            "2027-01-01T08:00:00Z"
        );
    }

    #[test]
    fn next_run_uses_the_office_zone() {
        let rome = zone("Europe/Rome").unwrap();
        // 2026-03-04 23:30 UTC is 5 March 00:30 in Rome: next day is 6 March 08:00 Rome = 07:00 UTC.
        let now = at("2026-03-04T23:30:00Z");
        assert_eq!(
            calculate_next_run(now, rome, "daily", None)
                .unwrap()
                .to_string(),
            "2026-03-06T07:00:00Z"
        );
    }

    #[test]
    fn a_chosen_day_and_hour_decides_the_next_custom_run() {
        let utc = zone("UTC").unwrap();
        // Wednesday 4 March 2026, 10:00 UTC. Monday and Wednesday at 09:00: Wednesday is past,
        // so the next run is Monday 9 March.
        let now = at("2026-03-04T10:00:00Z");
        assert_eq!(
            calculate_next_run(now, utc, "custom-cron", Some("0 9 * * 1,3"))
                .unwrap()
                .to_string(),
            "2026-03-09T09:00:00Z"
        );
        // Later the same Wednesday: 14:00 is still ahead.
        assert_eq!(
            calculate_next_run(now, utc, "custom-cron", Some("0 14 * * 3"))
                .unwrap()
                .to_string(),
            "2026-03-04T14:00:00Z"
        );
        // Sunday is 0 (and 7 is the same day).
        assert_eq!(
            calculate_next_run(now, utc, "custom-cron", Some("30 7 * * 0"))
                .unwrap()
                .to_string(),
            "2026-03-08T07:30:00Z"
        );
        assert_eq!(
            calculate_next_run(now, utc, "custom-cron", Some("30 7 * * 7"))
                .unwrap()
                .to_string(),
            "2026-03-08T07:30:00Z"
        );
        // A line the program cannot read keeps the old next day at 08:00.
        assert_eq!(
            calculate_next_run(now, utc, "custom-cron", Some("*/5 * * * *"))
                .unwrap()
                .to_string(),
            "2026-03-05T08:00:00Z"
        );
        assert_eq!(
            calculate_next_run(now, utc, "custom-cron", None)
                .unwrap()
                .to_string(),
            "2026-03-05T08:00:00Z"
        );
    }

    #[test]
    fn recipients_follow_mapping_template_and_single() {
        let defaults = vec!["boss@example.test".to_owned()];
        assert_eq!(
            recipients_for_field_value(
                Some("mapping"),
                None,
                "MM",
                &defaults,
                Some(" mm@example.test ")
            ),
            vec!["mm@example.test".to_owned()]
        );
        assert_eq!(
            recipients_for_field_value(Some("mapping"), None, "MM", &defaults, None),
            defaults
        );
        assert_eq!(
            recipients_for_field_value(
                Some("template"),
                Some("{value_lower}@example.test"),
                "KF",
                &defaults,
                None
            ),
            vec!["kf@example.test".to_owned()]
        );
        assert_eq!(
            recipients_for_field_value(
                Some("template"),
                Some("{value}@x.test"),
                "KF",
                &defaults,
                None
            ),
            vec!["KF@x.test".to_owned()]
        );
        assert_eq!(
            recipients_for_field_value(
                Some("template"),
                Some("no-placeholder"),
                "KF",
                &defaults,
                None
            ),
            defaults
        );
        assert_eq!(
            recipients_for_field_value(Some("single"), None, "KF", &defaults, Some("x@y.test")),
            defaults
        );
        assert_eq!(
            recipients_for_field_value(None, None, "KF", &defaults, Some("x@y.test")),
            defaults
        );
    }

    #[test]
    fn the_previous_month_is_a_calendar_month() {
        assert_eq!(
            previous_month(Date::parse("2026-03-04").unwrap()).unwrap(),
            (
                Date::parse("2026-02-01").unwrap(),
                Date::parse("2026-02-28").unwrap()
            )
        );
        assert_eq!(
            previous_month(Date::parse("2026-01-15").unwrap()).unwrap(),
            (
                Date::parse("2025-12-01").unwrap(),
                Date::parse("2025-12-31").unwrap()
            )
        );
    }
}
