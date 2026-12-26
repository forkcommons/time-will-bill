//! The rules of the calendar area, as the old program had them (app/models/calendar_event.py,
//! app/utils/calendar_overlay.py, app/utils/time_rounding.py).

use chrono::NaiveDateTime;
use serde::Serialize;
use ts_rs::TS;
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, Tz};

/// Views of the calendar and the choices of the event form.
pub const VIEWS: &[&str] = &["day", "week", "month"];
pub const EVENT_TYPES: &[&str] = &["event", "meeting", "appointment", "reminder", "deadline"];
pub const REMINDER_CHOICES: &[i64] = &[5, 15, 30, 60, 1440];

/// Colours of the calendar when a person chose none.
pub const DEFAULT_EVENT_COLOR: &str = "#2563eb";
pub const DEFAULT_TASK_COLOR: &str = "#b45309";
pub const DEFAULT_TIME_ENTRY_COLOR: &str = "#047857";
pub const RUNNING_COLOR: &str = "#0e7490";
pub const HOLIDAY_COLOR: &str = "#9333ea";
pub const TIME_OFF_COLOR: &str = "#ec4899";
pub const TIME_OFF_PENDING_COLOR: &str = "#f472b6";
pub const NO_PROJECT_COLOR: &str = "#6b7280";

/// Colours for the projects of time entries, by project id.
const PROJECT_COLORS: [&str; 10] = [
    "#3b82f6", "#ef4444", "#10b981", "#f59e0b", "#8b5cf6", "#ec4899", "#14b8a6", "#f97316",
    "#6366f1", "#84cc16",
];

pub fn project_color(project_id: Option<i64>) -> String {
    match project_id {
        Some(id) => PROJECT_COLORS[(id.rem_euclid(10)) as usize].to_owned(),
        None => NO_PROJECT_COLOR.to_owned(),
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TypeColors {
    pub event: String,
    pub task: String,
    pub time_entry: String,
    pub time_entry_running: String,
    pub holiday: String,
    pub time_off: String,
}

/// The colours of one person, with the defaults of the old program.
pub fn type_colors(r: &Reader, user_id: i64) -> Result<TypeColors> {
    let own = |key: &str| -> Result<String> {
        let value: String = r.person_setting(user_id, key)?;
        Ok(value.trim().to_owned())
    };
    let event = own("calendar_color_events")?;
    let task = own("calendar_color_tasks")?;
    let time_entry = own("calendar_color_time_entries")?;
    Ok(TypeColors {
        event: if event.is_empty() {
            DEFAULT_EVENT_COLOR.to_owned()
        } else {
            event
        },
        task: if task.is_empty() {
            DEFAULT_TASK_COLOR.to_owned()
        } else {
            task
        },
        time_entry: if time_entry.is_empty() {
            DEFAULT_TIME_ENTRY_COLOR.to_owned()
        } else {
            time_entry
        },
        time_entry_running: RUNNING_COLOR.to_owned(),
        holiday: HOLIDAY_COLOR.to_owned(),
        time_off: TIME_OFF_COLOR.to_owned(),
    })
}

/// The view a person chose, or empty when they follow their last view.
pub fn default_view(r: &Reader, user_id: i64) -> Result<String> {
    let value: String = r.person_setting(user_id, "calendar_default_view")?;
    Ok(value.trim().to_owned())
}

/// Minutes used for the calendar grid snap (create / move / resize). The old
/// `get_calendar_snap_minutes`, on the rounding of the time area.
pub fn snap_minutes(r: &Reader, user_id: i64) -> Result<i64> {
    let rounding = twb_time::rules::rounding_for(r, user_id)?;
    Ok(twb_time::rules::get_calendar_snap_minutes(&rounding))
}

/// A time from the browser. A time without a zone is the office's own wall clock, as before.
pub fn parse_time(text: &str, office: Tz) -> Result<Instant> {
    let text = text.trim();
    if let Ok(instant) = Instant::parse(text) {
        return Ok(instant);
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(text, format) {
            let date = Date::from_chrono(naive.date());
            return Instant::from_local(date, naive.time(), office);
        }
    }
    Err(Error::invalid("Invalid date format"))
}

/// The duration of an event in hours, two decimals (CalendarEvent.duration_hours).
pub fn duration_hours(start: Instant, end: Instant) -> Result<Dec4> {
    Dec4::hours_from_seconds(end.seconds_since(start))?.round_to(2)
}

/// Whole hours of an event for the detail page (`%.2f` in the old template).
pub fn hours_text(start: Instant, end: Instant) -> Result<String> {
    duration_hours(start, end).map(|h| h.format(2))?
}

/// "HH:MM:SS" of a duration in seconds.
pub fn clock_text(seconds: i64) -> String {
    let seconds = seconds.max(0);
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

/// Dec4 as two decimals for a CSV line.
pub fn decimal_text(value: Dec4) -> String {
    value.format(2).unwrap_or_else(|_| value.to_string())
}

/// The colour of a type, with the colours of the person.
pub fn color_for(colors: &TypeColors, kind: &str) -> String {
    match kind {
        "event" => colors.event.clone(),
        "task" => colors.task.clone(),
        "time_entry" => colors.time_entry.clone(),
        "time_entry_running" => colors.time_entry_running.clone(),
        "holiday" => HOLIDAY_COLOR.to_owned(),
        "time_off" => TIME_OFF_COLOR.to_owned(),
        _ => NO_PROJECT_COLOR.to_owned(),
    }
}

/// Old `Task.status.replace("_", " ").title()` for the badge of a search result.
pub fn title_case(text: &str) -> String {
    text.replace('_', " ")
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use twb_core::time::zone;

    #[test]
    fn a_time_without_a_zone_is_the_office_wall_clock() {
        let rome = zone("Europe/Rome").unwrap();
        let utc = zone("UTC").unwrap();
        assert_eq!(
            parse_time("2026-03-04T09:00:00", rome).unwrap().to_string(),
            "2026-03-04T08:00:00Z"
        );
        assert_eq!(
            parse_time("2026-03-04T09:00:00Z", rome)
                .unwrap()
                .to_string(),
            "2026-03-04T09:00:00Z"
        );
        assert_eq!(
            parse_time("2026-03-04T10:30", utc).unwrap().to_string(),
            "2026-03-04T10:30:00Z"
        );
        assert!(parse_time("tomorrow", utc).is_err());
    }

    #[test]
    fn the_duration_and_the_project_colours_follow_the_old_rules() {
        let start = Instant::parse("2026-03-04T09:00:00Z").unwrap();
        let end = Instant::parse("2026-03-04T10:30:00Z").unwrap();
        assert_eq!(duration_hours(start, end).unwrap().to_string(), "1.5");
        assert_eq!(hours_text(start, end).unwrap(), "1.50");
        assert_eq!(clock_text(5400), "01:30:00");
        assert_eq!(project_color(Some(0)), "#3b82f6");
        assert_eq!(project_color(Some(11)), "#ef4444");
        assert_eq!(project_color(None), "#6b7280");
        assert_eq!(title_case("in_progress"), "In Progress");
        assert_eq!(title_case("todo"), "Todo");
    }
}
