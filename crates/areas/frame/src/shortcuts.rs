//! Keyboard shortcuts: the defaults of the old program and each person's own keys
//! (app/utils/keyboard_shortcuts_defaults.py).

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use ts_rs::TS;
use twb_core::{Error, Result};

#[derive(Debug, Clone, Serialize, TS)]
pub struct Shortcut {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub context: String,
    pub default_key: String,
    pub current_key: String,
}

#[derive(Debug, Serialize, TS)]
pub struct ShortcutConfig {
    pub shortcuts: Vec<Shortcut>,
    pub overrides: BTreeMap<String, String>,
}

struct Default {
    id: &'static str,
    default_key: &'static str,
    name: &'static str,
    description: &'static str,
    category: &'static str,
    context: &'static str,
}

const DEFAULTS: &[Default] = &[
    Default {
        id: "global_command_palette",
        default_key: "ctrl+k",
        name: "Open command palette",
        description: "Open command palette",
        category: "Global",
        context: "global",
    },
    Default {
        id: "global_search",
        default_key: "ctrl+/",
        name: "Toggle search",
        description: "Focus search box",
        category: "Global",
        context: "global",
    },
    Default {
        id: "global_sidebar",
        default_key: "ctrl+b",
        name: "Toggle sidebar",
        description: "Show/hide the sidebar",
        category: "Global",
        context: "global",
    },
    Default {
        id: "appearance_dark_mode",
        default_key: "ctrl+d",
        name: "Toggle dark mode",
        description: "Switch between light and dark themes",
        category: "Appearance",
        context: "global",
    },
    Default {
        id: "help_shortcuts_panel",
        default_key: "shift+/",
        name: "Show keyboard shortcuts",
        description: "Show keyboard shortcuts cheat sheet",
        category: "Help",
        context: "global",
    },
    Default {
        id: "actions_quick_actions",
        default_key: "shift+?",
        name: "Show quick actions",
        description: "Show quick actions menu",
        category: "Actions",
        context: "global",
    },
    Default {
        id: "nav_dashboard",
        default_key: "g d",
        name: "Go to Dashboard",
        description: "Navigate to the main dashboard",
        category: "Navigation",
        context: "global",
    },
    Default {
        id: "nav_projects",
        default_key: "g p",
        name: "Go to Projects",
        description: "View all projects",
        category: "Navigation",
        context: "global",
    },
    Default {
        id: "nav_tasks",
        default_key: "g t",
        name: "Go to Tasks",
        description: "View all tasks",
        category: "Navigation",
        context: "global",
    },
    Default {
        id: "nav_reports",
        default_key: "g r",
        name: "Go to Reports",
        description: "View reports",
        category: "Navigation",
        context: "global",
    },
    Default {
        id: "nav_invoices",
        default_key: "g i",
        name: "Go to Invoices",
        description: "View all invoices",
        category: "Navigation",
        context: "global",
    },
    Default {
        id: "create_project",
        default_key: "c p",
        name: "Create new project",
        description: "Create a new project",
        category: "Actions",
        context: "global",
    },
    Default {
        id: "create_task",
        default_key: "c t",
        name: "Create new task",
        description: "Create a new task",
        category: "Actions",
        context: "global",
    },
    Default {
        id: "create_client",
        default_key: "c c",
        name: "Create new client",
        description: "Create a new client",
        category: "Actions",
        context: "global",
    },
    Default {
        id: "timer_start",
        default_key: "t s",
        name: "Start timer",
        description: "Start a new timer",
        category: "Timer",
        context: "global",
    },
    Default {
        id: "timer_pause",
        default_key: "t p",
        name: "Pause timer",
        description: "Pause or stop the active timer",
        category: "Timer",
        context: "global",
    },
    Default {
        id: "timer_log",
        default_key: "t l",
        name: "Log time manually",
        description: "Log time manually",
        category: "Timer",
        context: "global",
    },
    Default {
        id: "table_select_all",
        default_key: "ctrl+a",
        name: "Select all rows",
        description: "Select all rows in the table",
        category: "Table",
        context: "table",
    },
    Default {
        id: "table_delete",
        default_key: "delete",
        name: "Delete selected",
        description: "Delete selected rows",
        category: "Table",
        context: "table",
    },
    Default {
        id: "table_clear_selection",
        default_key: "escape",
        name: "Clear selection",
        description: "Clear table selection",
        category: "Table",
        context: "table",
    },
    Default {
        id: "modal_close",
        default_key: "escape",
        name: "Close modal",
        description: "Close the active modal",
        category: "Modal",
        context: "modal",
    },
    Default {
        id: "modal_submit",
        default_key: "enter",
        name: "Submit form",
        description: "Submit form in modal",
        category: "Modal",
        context: "modal",
    },
    Default {
        id: "editing_save",
        default_key: "ctrl+s",
        name: "Save changes",
        description: "Save the current form",
        category: "Editing",
        context: "editing",
    },
    Default {
        id: "editing_undo",
        default_key: "ctrl+z",
        name: "Undo",
        description: "Undo last action",
        category: "Editing",
        context: "global",
    },
    Default {
        id: "editing_redo",
        default_key: "ctrl+shift+z",
        name: "Redo",
        description: "Redo last action",
        category: "Editing",
        context: "global",
    },
];

const FORBIDDEN: &[&str] = &["ctrl+w", "ctrl+n", "ctrl+t", "alt+f4", "ctrl+shift+w"];

/// Lowercase, one space between words, Ctrl on every system (as the old API).
pub fn normalize_key(key: &str) -> String {
    let lowered = key.trim().to_lowercase();
    let collapsed = lowered.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.replace("command", "ctrl").replace("cmd", "ctrl")
}

fn find(id: &str) -> Option<&'static Default> {
    DEFAULTS.iter().find(|d| d.id == id)
}

/// Every shortcut with its default key and the key this person uses.
pub fn merge_overrides(overrides: &BTreeMap<String, String>) -> Vec<Shortcut> {
    DEFAULTS
        .iter()
        .map(|d| {
            let own = overrides
                .get(d.id)
                .map(|k| normalize_key(k))
                .unwrap_or_default();
            Shortcut {
                id: d.id.to_owned(),
                name: d.name.to_owned(),
                description: d.description.to_owned(),
                category: d.category.to_owned(),
                context: d.context.to_owned(),
                default_key: d.default_key.to_owned(),
                current_key: if own.is_empty() {
                    d.default_key.to_owned()
                } else {
                    own
                },
            }
        })
        .collect()
}

/// Checks the overrides of one person. Gives the merged list and only the keys that differ from the
/// defaults. A key that is empty goes back to its default.
pub fn validate_overrides(
    overrides: &BTreeMap<String, String>,
) -> Result<(Vec<Shortcut>, BTreeMap<String, String>)> {
    let mut normalized: BTreeMap<String, String> = BTreeMap::new();
    for (id, key) in overrides {
        if find(id).is_none() {
            return Err(Error::invalid(format!("Unknown shortcut id: {id}")));
        }
        let next = normalize_key(key);
        if next.is_empty() {
            continue;
        }
        if FORBIDDEN.contains(&next.as_str()) {
            return Err(Error::invalid(format!("Forbidden key: {key}")));
        }
        normalized.insert(id.clone(), next);
    }
    let mut effective: HashMap<(&'static str, String), Vec<&'static str>> = HashMap::new();
    for d in DEFAULTS {
        let current = normalized
            .get(d.id)
            .cloned()
            .unwrap_or_else(|| d.default_key.to_owned());
        effective
            .entry((d.context, current))
            .or_default()
            .push(d.id);
    }
    for d in DEFAULTS {
        let current = normalized
            .get(d.id)
            .cloned()
            .unwrap_or_else(|| d.default_key.to_owned());
        let ids = effective
            .get(&(d.context, current.clone()))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if ids.len() > 1 {
            return Err(Error::invalid(format!(
                "Conflict: key '{current}' is assigned to multiple actions"
            )));
        }
    }
    let to_save = normalized
        .into_iter()
        .filter(|(id, key)| find(id).is_some_and(|d| d.default_key != key))
        .collect();
    let merged = merge_overrides(&to_save);
    Ok((merged, to_save))
}

/// What a person saved, as text for `users.keyboard_shortcuts_overrides`. `None` means defaults.
pub fn parse_stored(text: Option<&str>) -> BTreeMap<String, String> {
    text.and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_default()
}

pub fn config(overrides: BTreeMap<String, String>) -> ShortcutConfig {
    ShortcutConfig {
        shortcuts: merge_overrides(&overrides),
        overrides,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_normalized_as_before() {
        assert_eq!(normalize_key("  Cmd +  K "), "ctrl + k");
        assert_eq!(normalize_key("Command+Shift+Z"), "ctrl+shift+z");
        assert_eq!(normalize_key("g   D"), "g d");
    }

    #[test]
    fn an_override_changes_only_that_key_and_conflicts_fail() {
        let mut own = BTreeMap::new();
        own.insert("global_search".to_owned(), "Ctrl+Shift+F".to_owned());
        let (merged, saved) = validate_overrides(&own).unwrap();
        assert_eq!(
            saved.get("global_search").map(String::as_str),
            Some("ctrl+shift+f")
        );
        let search = merged.iter().find(|s| s.id == "global_search").unwrap();
        assert_eq!(search.default_key, "ctrl+/");
        assert_eq!(search.current_key, "ctrl+shift+f");

        let mut clash = BTreeMap::new();
        clash.insert("global_search".to_owned(), "ctrl+k".to_owned());
        assert!(
            validate_overrides(&clash)
                .unwrap_err()
                .message
                .contains("Conflict")
        );
        let mut bad = BTreeMap::new();
        bad.insert("nope".to_owned(), "ctrl+x".to_owned());
        assert!(
            validate_overrides(&bad)
                .unwrap_err()
                .message
                .contains("Unknown shortcut id")
        );
        let mut blocked = BTreeMap::new();
        blocked.insert("global_search".to_owned(), "Ctrl+W".to_owned());
        assert!(
            validate_overrides(&blocked)
                .unwrap_err()
                .message
                .contains("Forbidden key")
        );
    }

    #[test]
    fn an_empty_key_reverts_to_the_default() {
        let mut own = BTreeMap::new();
        own.insert("global_search".to_owned(), "".to_owned());
        let (merged, saved) = validate_overrides(&own).unwrap();
        assert!(saved.is_empty());
        let search = merged.iter().find(|s| s.id == "global_search").unwrap();
        assert_eq!(search.current_key, "ctrl+/");
    }
}
