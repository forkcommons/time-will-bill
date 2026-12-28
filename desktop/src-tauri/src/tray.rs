//! System tray menu model and Tauri tray builder.

use serde::{Deserialize, Serialize};

pub const MENU_SHOW_TIMER: &str = "Show Timer";
pub const MENU_START_TIMER: &str = "Start Timer";
pub const MENU_PAUSE_TIMER: &str = "Pause Timer";
pub const MENU_RESUME_TIMER: &str = "Resume Timer";
pub const MENU_STOP_TIMER: &str = "Stop Timer";
pub const MENU_QUIT: &str = "Quit";

pub const ID_SHOW_TIMER: &str = "show-timer";
pub const ID_START_TIMER: &str = "start-timer";
pub const ID_PAUSE_TIMER: &str = "pause-timer";
pub const ID_RESUME_TIMER: &str = "resume-timer";
pub const ID_STOP_TIMER: &str = "stop-timer";
pub const ID_QUIT: &str = "quit";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItemSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrayTimerState {
    pub running: bool,
    pub paused: bool,
    #[serde(default)]
    pub elapsed_label: String,
}

impl TrayTimerState {
    pub fn menu_items(&self) -> Vec<TrayItemSpec> {
        vec![
            TrayItemSpec {
                id: ID_SHOW_TIMER,
                label: MENU_SHOW_TIMER,
                enabled: true,
            },
            TrayItemSpec {
                id: ID_START_TIMER,
                label: MENU_START_TIMER,
                enabled: !self.running,
            },
            TrayItemSpec {
                id: ID_PAUSE_TIMER,
                label: MENU_PAUSE_TIMER,
                enabled: self.running && !self.paused,
            },
            TrayItemSpec {
                id: ID_RESUME_TIMER,
                label: MENU_RESUME_TIMER,
                enabled: self.running && self.paused,
            },
            TrayItemSpec {
                id: ID_STOP_TIMER,
                label: MENU_STOP_TIMER,
                enabled: self.running,
            },
            TrayItemSpec {
                id: ID_QUIT,
                label: MENU_QUIT,
                enabled: true,
            },
        ]
    }

    pub fn tooltip(&self) -> String {
        let base = concat!("Time Will Bill v", env!("CARGO_PKG_VERSION"));
        if !self.running {
            return base.to_owned();
        }
        let label = if self.elapsed_label.trim().is_empty() {
            "running"
        } else {
            self.elapsed_label.trim()
        };
        if self.paused {
            format!("{base} — Paused: {label}")
        } else {
            format!("{base} — Timer: {label}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_menu_reflects_idle_running_and_paused_states() {
        let idle = TrayTimerState::default();
        let items = idle.menu_items();
        assert_eq!(items.len(), 6);
        assert!(items.iter().any(|i| i.label == "Show Timer" && i.enabled));
        assert!(items.iter().any(|i| i.label == "Start Timer" && i.enabled));
        assert!(items.iter().any(|i| i.label == "Pause Timer" && !i.enabled));
        assert!(
            items
                .iter()
                .any(|i| i.label == "Resume Timer" && !i.enabled)
        );
        assert!(items.iter().any(|i| i.label == "Stop Timer" && !i.enabled));
        assert!(items.iter().any(|i| i.label == "Quit" && i.enabled));

        let running = TrayTimerState {
            running: true,
            paused: false,
            elapsed_label: "01:15".to_owned(),
        };
        let r_items = running.menu_items();
        assert!(r_items.iter().any(|i| i.id == ID_START_TIMER && !i.enabled));
        assert!(r_items.iter().any(|i| i.id == ID_PAUSE_TIMER && i.enabled));
        assert!(
            r_items
                .iter()
                .any(|i| i.id == ID_RESUME_TIMER && !i.enabled)
        );
        assert!(r_items.iter().any(|i| i.id == ID_STOP_TIMER && i.enabled));
        assert_eq!(
            running.tooltip(),
            concat!("Time Will Bill v", env!("CARGO_PKG_VERSION"), " — Timer: 01:15")
        );

        let paused = TrayTimerState {
            running: true,
            paused: true,
            elapsed_label: "01:15".to_owned(),
        };
        let p_items = paused.menu_items();
        assert!(p_items.iter().any(|i| i.id == ID_PAUSE_TIMER && !i.enabled));
        assert!(p_items.iter().any(|i| i.id == ID_RESUME_TIMER && i.enabled));
        assert_eq!(
            paused.tooltip(),
            concat!("Time Will Bill v", env!("CARGO_PKG_VERSION"), " — Paused: 01:15")
        );
    }
}
