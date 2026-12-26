//! The rules of an issue, as app/models/issue.py and app/routes/issues.py: statuses, priorities,
//! and the cleaning of the texts of the old screen.

use twb_core::{Error, Result};

pub const STATUSES: [&str; 5] = ["open", "in_progress", "resolved", "closed", "cancelled"];
pub const PRIORITIES: [&str; 4] = ["low", "medium", "high", "urgent"];

/// `Issue.status_display`: "In Progress", the old words.
pub fn status_display(status: &str) -> String {
    match status {
        "open" => "Open".to_owned(),
        "in_progress" => "In Progress".to_owned(),
        "resolved" => "Resolved".to_owned(),
        "closed" => "Closed".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => title_case(&other.replace('_', " ")),
    }
}

fn title_case(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn priority_display(priority: &str) -> String {
    match priority {
        "low" => "Low".to_owned(),
        "medium" => "Medium".to_owned(),
        "high" => "High".to_owned(),
        "urgent" => "Urgent".to_owned(),
        other => other.to_owned(),
    }
}

pub fn priority_class(priority: &str) -> String {
    match priority {
        "low" | "medium" | "high" | "urgent" => format!("priority-{priority}"),
        _ => "priority-medium".to_owned(),
    }
}

pub fn is_open(status: &str) -> bool {
    matches!(status, "open" | "in_progress")
}

pub fn is_resolved(status: &str) -> bool {
    status == "resolved"
}

pub fn is_closed(status: &str) -> bool {
    status == "closed"
}

/// `Issue.update_priority`.
pub fn check_priority(priority: &str) -> Result<()> {
    if PRIORITIES.contains(&priority) {
        Ok(())
    } else {
        Err(Error::field(
            "priority",
            format!(
                "Invalid priority. Must be one of: {}",
                PRIORITIES.join(", ")
            ),
        ))
    }
}

/// The old `sanitize_input`: tags are removed, `&amp;` is a plain `&`, then the text is cut to
/// `max_length` letters. The old screen used it on the title (300) and the description (5000).
pub fn sanitize_input(text: &str, max_length: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let out = out.replace("&amp;", "&");
    out.chars().take(max_length).collect()
}

/// Words of the transition errors of `Issue.mark_in_progress`, `mark_resolved` and `cancel`.
pub fn transition_error(from: &str, to: &str) -> Option<&'static str> {
    match to {
        "in_progress" if matches!(from, "closed" | "cancelled") => {
            Some("Cannot mark a closed or cancelled issue as in progress")
        }
        "resolved" if matches!(from, "closed" | "cancelled") => {
            Some("Cannot resolve a closed or cancelled issue")
        }
        "cancelled" if from == "closed" => Some("Cannot cancel a closed issue"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_classes_match_the_old_model() {
        assert_eq!(status_display("in_progress"), "In Progress");
        assert_eq!(status_display("on_hold"), "On Hold");
        assert_eq!(priority_display("urgent"), "Urgent");
        assert_eq!(priority_class("urgent"), "priority-urgent");
        assert_eq!(priority_class("weird"), "priority-medium");
        assert!(is_open("in_progress"));
        assert!(!is_open("resolved"));
        assert!(is_resolved("resolved"));
        assert!(is_closed("closed"));
    }

    #[test]
    fn sanitize_removes_tags_and_keeps_ampersand() {
        assert_eq!(
            sanitize_input("  a <b>bold</b> &amp; safe  ", 300),
            "  a bold & safe  "
        );
        assert_eq!(sanitize_input("abcdef", 3), "abc");
    }
}
