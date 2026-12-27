//! The rules of the client portal: notification kinds, dashboard widgets, the look of a portal,
//! and the small texts of the old program (app/models/client_notification.py,
//! app/models/client_portal_dashboard_preference.py, app/models/client_portal_customization.py,
//! app/routes/client_portal_customization.py).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::Dec4;

/// `NotificationType` of the old program.
pub const NOTIFICATION_TYPES: &[&str] = &[
    "invoice_created",
    "invoice_paid",
    "invoice_overdue",
    "project_milestone",
    "budget_alert",
    "time_entry_approval",
    "project_status_change",
    "quote_available",
    "comment_added",
    "file_uploaded",
    "general",
];

pub fn valid_notification_type(kind: &str) -> bool {
    NOTIFICATION_TYPES.contains(&kind)
}

/// Widget keys of the client portal dashboard (default layout order).
pub const DEFAULT_WIDGET_ORDER: &[&str] = &[
    "stats",
    "pending_actions",
    "projects",
    "invoices",
    "time_entries",
];

pub fn valid_widget(id: &str) -> bool {
    DEFAULT_WIDGET_ORDER.contains(&id)
}

/// The file endings the custom logo may have (`ALLOWED_EXTENSIONS`).
pub const LOGO_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "svg", "webp"];
pub const LOGO_MAX_BYTES: usize = 5 * 1024 * 1024;

pub fn allowed_logo(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, ext)| LOGO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// The priorities of a client issue (`new_issue.html`).
pub const ISSUE_PRIORITIES: &[&str] = &["low", "medium", "high", "urgent"];

pub fn valid_priority(value: &str) -> bool {
    ISSUE_PRIORITIES.contains(&value)
}

/// Text with no blanks around it; empty becomes nothing.
pub fn clean(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// `format_tax_rate`: a tax percentage without useless zeros ("21", "9.5").
pub fn format_rate(rate: Dec4) -> String {
    let rounded = rate.round_to(4).unwrap_or(rate);
    let text = rounded.format(4).unwrap_or_else(|_| rounded.to_string());
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// The CSS variables of a customization (`ClientPortalCustomization.get_css_variables`).
pub fn css_variables(
    primary_color: Option<&str>,
    secondary_color: Option<&str>,
    accent_color: Option<&str>,
    font_family: Option<&str>,
    heading_font: Option<&str>,
) -> String {
    let mut out: Vec<String> = Vec::new();
    for (name, value) in [
        ("--portal-primary-color", primary_color),
        ("--portal-secondary-color", secondary_color),
        ("--portal-accent-color", accent_color),
        ("--portal-font-family", font_family),
        ("--portal-heading-font", heading_font),
    ] {
        if let Some(value) = clean(value) {
            out.push(format!("{name}: {value};"));
        }
    }
    out.join("\n")
}

/// A dashboard layout: only known widgets, each once, in the order of the request.
pub fn clean_widget_ids(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in list {
        if valid_widget(item) && !out.contains(item) {
            out.push(item.clone());
        }
    }
    out
}

/// `ClientApprovalPolicy.applies_to_entry`: whether a policy asks the client to approve an entry.
#[allow(clippy::too_many_arguments)]
pub fn policy_applies(
    enabled: bool,
    requires_approval: bool,
    policy_project_id: Option<i64>,
    policy_client_id: i64,
    entry_project_id: Option<i64>,
    entry_project_client_id: i64,
    billable_only: bool,
    entry_billable: bool,
    min_hours: Option<Dec4>,
    duration_seconds: Option<i64>,
) -> bool {
    if !enabled || !requires_approval {
        return false;
    }
    if let Some(project) = policy_project_id
        && entry_project_id != Some(project)
    {
        return false;
    }
    if entry_project_client_id != policy_client_id {
        return false;
    }
    if billable_only && !entry_billable {
        return false;
    }
    if let Some(min) = min_hours
        && let Some(seconds) = duration_seconds
        && let Ok(hours) = Dec4::hours_from_seconds(seconds)
        && hours < min
    {
        return false;
    }
    true
}

/// Who may use the portal API token: the old `_portal_client` needs a client and a portal token.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Validated {
    pub ok: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tax_rate_prints_without_useless_zeros() {
        assert_eq!(format_rate(Dec4::from_int(21).unwrap()), "21");
        assert_eq!(format_rate(Dec4::parse("9.5000").unwrap()), "9.5");
        assert_eq!(format_rate(Dec4::ZERO), "0");
    }

    #[test]
    fn only_known_widgets_and_notification_types_are_kept() {
        assert!(valid_notification_type("invoice_paid"));
        assert!(!valid_notification_type("made_up"));
        assert!(valid_widget("time_entries"));
        assert!(!valid_widget("unknown"));
        let cleaned = clean_widget_ids(&[
            "stats".into(),
            "unknown".into(),
            "stats".into(),
            "projects".into(),
        ]);
        assert_eq!(cleaned, vec!["stats", "projects"]);
    }

    #[test]
    fn css_variables_keep_the_order_of_the_old_model() {
        let css = css_variables(Some("#111111"), None, Some("#222222"), None, Some("Lato"));
        assert_eq!(
            css,
            "--portal-primary-color: #111111;\n--portal-accent-color: #222222;\n--portal-heading-font: Lato;"
        );
    }

    #[test]
    fn a_policy_asks_only_for_matching_entries() {
        let minutes = Some(Dec4::from_int(2).unwrap());
        assert!(policy_applies(
            true,
            true,
            Some(4),
            9,
            Some(4),
            9,
            true,
            true,
            minutes,
            Some(7200)
        ));
        assert!(!policy_applies(
            true,
            true,
            Some(4),
            9,
            Some(5),
            9,
            true,
            true,
            minutes,
            Some(7200)
        ));
        assert!(!policy_applies(
            true,
            true,
            None,
            9,
            Some(4),
            9,
            true,
            false,
            minutes,
            Some(7200)
        ));
        assert!(!policy_applies(
            true,
            true,
            None,
            9,
            Some(4),
            9,
            false,
            false,
            minutes,
            Some(3599)
        ));
        assert!(!policy_applies(
            true,
            true,
            None,
            9,
            Some(4),
            10,
            false,
            true,
            None,
            None
        ));
        assert!(!policy_applies(
            false,
            true,
            None,
            9,
            Some(4),
            9,
            false,
            true,
            None,
            None
        ));
    }
}
