//! Global keyboard shortcuts configuration.

use serde::{Deserialize, Serialize};

pub const DEFAULT_TOGGLE_TIMER_SHORTCUT: &str = "CommandOrControl+Shift+T";
pub const DEFAULT_SHOW_WINDOW_SHORTCUT: &str = "CommandOrControl+Shift+Period";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutConfig {
    pub toggle_timer: String,
    pub show_window: String,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            toggle_timer: DEFAULT_TOGGLE_TIMER_SHORTCUT.to_owned(),
            show_window: DEFAULT_SHOW_WINDOW_SHORTCUT.to_owned(),
        }
    }
}

impl ShortcutConfig {
    pub fn normalized(&self) -> Self {
        let toggle = self.toggle_timer.trim();
        let show = self.show_window.trim();
        Self {
            toggle_timer: if toggle.is_empty() {
                DEFAULT_TOGGLE_TIMER_SHORTCUT.to_owned()
            } else {
                toggle.to_owned()
            },
            show_window: if show.is_empty() {
                DEFAULT_SHOW_WINDOW_SHORTCUT.to_owned()
            } else {
                show.to_owned()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcuts_match_desktop_contract() {
        let cfg = ShortcutConfig::default();
        assert_eq!(cfg.toggle_timer, "CommandOrControl+Shift+T");
        assert_eq!(cfg.show_window, "CommandOrControl+Shift+Period");

        let custom = ShortcutConfig {
            toggle_timer: "  ".to_owned(),
            show_window: "CommandOrControl+Alt+W".to_owned(),
        }
        .normalized();
        assert_eq!(custom.toggle_timer, "CommandOrControl+Shift+T");
        assert_eq!(custom.show_window, "CommandOrControl+Alt+W");
    }
}
