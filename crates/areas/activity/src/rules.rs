//! Small rules of the activity and audit logs, as app/models/activity.py and audit_log.py.

use twb_core::{Date, Error, Instant, Result};

/// Colour class of an activity action (old `Activity.get_color`).
pub fn activity_color(action: &str) -> &'static str {
    match action {
        "created" | "started" | "completed" | "paid" => "green",
        "updated" | "assigned" | "sent" | "archived" | "unarchived" | "status_changed" => "blue",
        "deleted" | "stopped" => "red",
        _ => "gray",
    }
}

/// Icon class of an activity action (old `Activity.get_icon`).
pub fn activity_icon(action: &str) -> &'static str {
    match action {
        "created" => "fas fa-plus-circle text-green-500",
        "updated" => "fas fa-edit text-blue-500",
        "deleted" => "fas fa-trash text-red-500",
        "started" => "fas fa-play text-green-500",
        "stopped" => "fas fa-stop text-red-500",
        "completed" => "fas fa-check-circle text-green-500",
        "assigned" => "fas fa-user-plus text-blue-500",
        "commented" => "fas fa-comment text-gray-500",
        "sent" => "fas fa-paper-plane text-blue-500",
        "paid" => "fas fa-dollar-sign text-green-500",
        _ => "fas fa-circle text-gray-500",
    }
}

/// Colour class of an audit log action (old `AuditLog.get_color`).
pub fn audit_color(action: &str) -> &'static str {
    match action {
        "created" => "green",
        "updated" => "blue",
        "deleted" => "red",
        _ => "gray",
    }
}

/// Icon class of an audit log action (old `AuditLog.get_icon`).
pub fn audit_icon(action: &str) -> &'static str {
    match action {
        "created" => "fas fa-plus-circle text-green-500",
        "updated" => "fas fa-edit text-blue-500",
        "deleted" => "fas fa-trash text-red-500",
        _ => "fas fa-circle text-gray-500",
    }
}

/// Reads a boundary of a date range: a day (`YYYY-MM-DD`) or an instant with `Z` or an offset.
/// A day starts at 00:00:00 UTC; `end` makes it the last second of that day.
pub fn parse_bound(text: &str, end: bool) -> Result<Instant> {
    let text = text.trim();
    let bad = || {
        Error::invalid(
            "Invalid start_date or end_date format; use ISO 8601 (e.g. 2024-01-15 or 2024-01-15T00:00:00Z).",
        )
    };
    if text.len() == 10 {
        let day = Date::parse(text).map_err(|_| bad())?;
        let start = Instant::parse(&format!("{day}T00:00:00Z")).map_err(|_| bad())?;
        return Ok(if end {
            start.add_seconds(86_399)
        } else {
            start
        });
    }
    Instant::parse(text).map_err(|_| bad())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_has_its_colour_and_icon() {
        assert_eq!(activity_color("created"), "green");
        assert_eq!(activity_color("deleted"), "red");
        assert_eq!(activity_color("commented"), "gray");
        assert_eq!(activity_icon("paid"), "fas fa-dollar-sign text-green-500");
        assert_eq!(activity_icon("other"), "fas fa-circle text-gray-500");
        assert_eq!(audit_color("created"), "green");
        assert_eq!(audit_color("updated"), "blue");
        assert_eq!(audit_color("deleted"), "red");
        assert_eq!(audit_color("other"), "gray");
        assert_eq!(audit_icon("updated"), "fas fa-edit text-blue-500");
    }

    #[test]
    fn a_bound_takes_a_day_or_an_instant() {
        assert_eq!(
            parse_bound("2026-03-04", false).unwrap().to_string(),
            "2026-03-04T00:00:00Z"
        );
        assert_eq!(
            parse_bound("2026-03-04", true).unwrap().to_string(),
            "2026-03-04T23:59:59Z"
        );
        assert_eq!(
            parse_bound("2026-03-04T10:30:00Z", false)
                .unwrap()
                .to_string(),
            "2026-03-04T10:30:00Z"
        );
        assert!(parse_bound("next week", false).is_err());
        assert!(parse_bound("2026-13-40", false).is_err());
    }
}
