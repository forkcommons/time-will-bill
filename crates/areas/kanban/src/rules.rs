//! The rules of kanban columns and saved board templates, as app/models/kanban_column.py and
//! app/models/kanban_board_template.py.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::{Error, Result};

/// The colors the old forms offered for a column.
pub const COLORS: [&str; 7] = [
    "primary",
    "secondary",
    "success",
    "danger",
    "warning",
    "info",
    "dark",
];

/// The keys when even the global columns are missing.
pub const FALLBACK_STATUS_KEYS: [&str; 6] = [
    "todo",
    "in_progress",
    "review",
    "done",
    "on_hold",
    "cancelled",
];

/// A column the old `initialize_default_columns` creates for an empty scope.
pub struct DefaultColumn {
    pub key: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub color: &'static str,
    pub position: i64,
    pub is_system: bool,
    pub is_complete_state: bool,
}

pub const DEFAULT_COLUMNS: [DefaultColumn; 4] = [
    DefaultColumn {
        key: "todo",
        label: "To Do",
        icon: "fas fa-list-check",
        color: "secondary",
        position: 0,
        is_system: true,
        is_complete_state: false,
    },
    DefaultColumn {
        key: "in_progress",
        label: "In Progress",
        icon: "fas fa-spinner",
        color: "warning",
        position: 1,
        is_system: true,
        is_complete_state: false,
    },
    DefaultColumn {
        key: "review",
        label: "Review",
        icon: "fas fa-user-check",
        color: "info",
        position: 2,
        is_system: false,
        is_complete_state: false,
    },
    DefaultColumn {
        key: "done",
        label: "Done",
        icon: "fas fa-check-circle",
        color: "success",
        position: 3,
        is_system: true,
        is_complete_state: true,
    },
];

/// One column of a saved template. `position` may be missing in an old row.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ColumnSpec {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub is_complete_state: bool,
    #[serde(default)]
    pub wip_limit: Option<i64>,
}

fn default_icon() -> String {
    "fas fa-circle".to_owned()
}

fn default_color() -> String {
    "secondary".to_owned()
}

/// `key.strip().lower().replace(" ", "_")`.
pub fn normalize_key(raw: &str) -> String {
    raw.trim().to_ascii_lowercase().replace(' ', "_")
}

/// `KanbanColumn.has_wip_limit`: a positive limit only.
pub fn has_wip_limit(limit: Option<i64>) -> bool {
    limit.is_some_and(|n| n > 0)
}

/// `KanbanColumn.would_exceed_wip` on numbers.
pub fn would_exceed_wip(limit: Option<i64>, current: i64, extra: i64) -> bool {
    has_wip_limit(limit) && current + extra > limit.unwrap_or(0)
}

/// `KanbanColumn.wip_violation_message` on numbers.
pub fn wip_violation_message(label: &str, limit: Option<i64>, current: i64) -> Option<String> {
    if would_exceed_wip(limit, current, 1) {
        Some(format!(
            "Column \"{}\" has reached its work-in-progress limit ({} tasks).",
            label,
            limit.unwrap_or(0)
        ))
    } else {
        None
    }
}

pub fn required_name(raw: &str, field: &'static str, message: &'static str) -> Result<String> {
    let text = raw.trim();
    if text.is_empty() {
        Err(Error::field(field, message))
    } else {
        Ok(text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_columns_are_the_four_of_the_old_program() {
        let keys: Vec<&str> = DEFAULT_COLUMNS.iter().map(|c| c.key).collect();
        assert_eq!(keys, vec!["todo", "in_progress", "review", "done"]);
        assert!(DEFAULT_COLUMNS.iter().filter(|c| c.is_system).count() == 3);
        assert!(DEFAULT_COLUMNS[3].is_complete_state);
    }

    #[test]
    fn a_wip_limit_counts_only_when_it_is_positive() {
        assert!(!has_wip_limit(None));
        assert!(!has_wip_limit(Some(0)));
        assert!(!has_wip_limit(Some(-1)));
        assert!(has_wip_limit(Some(2)));
        assert!(!would_exceed_wip(Some(2), 1, 1));
        assert!(would_exceed_wip(Some(2), 2, 1));
        assert!(!would_exceed_wip(None, 99, 1));
        assert_eq!(
            wip_violation_message("Doing", Some(2), 2).unwrap(),
            "Column \"Doing\" has reached its work-in-progress limit (2 tasks)."
        );
        assert!(wip_violation_message("Doing", Some(2), 1).is_none());
    }

    #[test]
    fn a_key_becomes_lowercase_with_underscores() {
        assert_eq!(normalize_key("  In Review "), "in_review");
    }
}
