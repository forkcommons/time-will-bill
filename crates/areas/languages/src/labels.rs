//! The display names of the old `app/utils/i18n_helpers.py` for the choices that the
//! languages area carries: budget alerts, weekly goals and import/export jobs. The screens
//! translate the same English texts with `t(...)`; these functions keep the maps of the old
//! program, with its fallbacks.

/// Python `str.capitalize()`.
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
        None => String::new(),
    }
}

/// Python `str.replace("_", " ").title()`.
fn title_words(text: &str) -> String {
    text.replace('_', " ")
        .split_whitespace()
        .map(capitalize)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn get_alert_type_display(alert_type: &str) -> String {
    match alert_type {
        "warning_80" => "80% Budget Warning".to_owned(),
        "warning_100" => "Budget Limit Reached".to_owned(),
        "over_budget" => "Over Budget".to_owned(),
        _ => title_words(alert_type),
    }
}

pub fn get_alert_level_display(level: &str) -> String {
    match level {
        "info" => "Info".to_owned(),
        "warning" => "Warning".to_owned(),
        "critical" => "Critical".to_owned(),
        _ => capitalize(level),
    }
}

pub fn get_alert_levels() -> Vec<(&'static str, &'static str)> {
    vec![
        ("info", "Info"),
        ("warning", "Warning"),
        ("critical", "Critical"),
    ]
}

pub fn get_goal_status_display(status: &str) -> String {
    match status {
        "active" => "Active".to_owned(),
        "completed" => "Completed".to_owned(),
        "failed" => "Failed".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        _ => capitalize(status),
    }
}

pub fn get_goal_statuses() -> Vec<(&'static str, &'static str)> {
    vec![
        ("active", "Active"),
        ("completed", "Completed"),
        ("failed", "Failed"),
        ("cancelled", "Cancelled"),
    ]
}

pub fn get_job_status_display(status: &str) -> String {
    match status {
        "pending" => "Pending".to_owned(),
        "processing" => "Processing".to_owned(),
        "completed" => "Completed".to_owned(),
        "failed" => "Failed".to_owned(),
        "partial" => "Partial".to_owned(),
        _ => capitalize(status),
    }
}

pub fn get_job_statuses() -> Vec<(&'static str, &'static str)> {
    vec![
        ("pending", "Pending"),
        ("processing", "Processing"),
        ("completed", "Completed"),
        ("failed", "Failed"),
        ("partial", "Partial"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_labels_match_the_old_program() {
        assert_eq!(get_alert_level_display("info"), "Info");
        assert_eq!(get_alert_level_display("warning"), "Warning");
        assert_eq!(get_alert_level_display("critical"), "Critical");
        assert_eq!(get_alert_level_display("other"), "Other");
        assert_eq!(
            get_alert_levels(),
            vec![
                ("info", "Info"),
                ("warning", "Warning"),
                ("critical", "Critical")
            ]
        );
        assert_eq!(get_alert_type_display("warning_80"), "80% Budget Warning");
        assert_eq!(
            get_alert_type_display("warning_100"),
            "Budget Limit Reached"
        );
        assert_eq!(get_alert_type_display("over_budget"), "Over Budget");
        assert_eq!(get_alert_type_display("custom_kind"), "Custom Kind");
        assert_eq!(get_goal_status_display("active"), "Active");
        assert_eq!(get_goal_status_display("completed"), "Completed");
        assert_eq!(get_goal_status_display("failed"), "Failed");
        assert_eq!(get_goal_status_display("cancelled"), "Cancelled");
        assert_eq!(get_goal_status_display("archived"), "Archived");
        assert_eq!(
            get_goal_statuses(),
            vec![
                ("active", "Active"),
                ("completed", "Completed"),
                ("failed", "Failed"),
                ("cancelled", "Cancelled")
            ]
        );
        assert_eq!(get_job_status_display("pending"), "Pending");
        assert_eq!(get_job_status_display("processing"), "Processing");
        assert_eq!(get_job_status_display("completed"), "Completed");
        assert_eq!(get_job_status_display("failed"), "Failed");
        assert_eq!(get_job_status_display("partial"), "Partial");
        assert_eq!(get_job_status_display("queued"), "Queued");
        assert_eq!(
            get_job_statuses(),
            vec![
                ("pending", "Pending"),
                ("processing", "Processing"),
                ("completed", "Completed"),
                ("failed", "Failed"),
                ("partial", "Partial")
            ]
        );
    }
}
