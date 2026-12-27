//! Native OS idle detection and server-authoritative idle state machine.
//!
//! Contract:
//! - Local OS idle time ONLY gates `POST /api/v1/timer/heartbeat`.
//! - The "Still working?" prompt is shown ONLY when the server arms
//!   `idle_notified` with an `idle_notified_at` check token.
//! - The desktop app NEVER stops a running timer locally; answers go through
//!   `POST /api/v1/timer/idle-response` (first answer on any device wins).

use serde::{Deserialize, Serialize};

pub const DEFAULT_IDLE_TIMEOUT_MINUTES: u64 = 30;
pub const MIN_IDLE_TIMEOUT_MINUTES: u64 = 1;
pub const MAX_IDLE_TIMEOUT_MINUTES: u64 = 480;
pub const GRACE_SECONDS: u64 = 300;
pub const HEARTBEAT_ACTIVE_WINDOW_SECONDS: u64 = 60;

pub fn clamp_idle_timeout_minutes(value: Option<u64>) -> u64 {
    match value {
        Some(v) if v >= MIN_IDLE_TIMEOUT_MINUTES => v.min(MAX_IDLE_TIMEOUT_MINUTES),
        _ => DEFAULT_IDLE_TIMEOUT_MINUTES,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnansweredAction {
    Review,
    AutoStop,
}

impl UnansweredAction {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("auto_stop") => Self::AutoStop,
            _ => Self::Review,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerTimerSnapshot {
    pub active: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub timer_id: Option<i64>,
    #[serde(default)]
    pub idle_timeout_minutes: Option<u64>,
    #[serde(default)]
    pub idle_unanswered_action: Option<String>,
    #[serde(default)]
    pub idle_notified: bool,
    #[serde(default)]
    pub idle_notified_at: Option<String>,
    #[serde(default)]
    pub needs_review: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IdleEvent {
    None,
    ShowPrompt {
        idle_notified_at: String,
        idle_timeout_minutes: u64,
        unanswered_action: UnansweredAction,
        grace_seconds: u64,
    },
    DismissPrompt,
    NeedsReview {
        timer_id: Option<i64>,
        idle_timeout_minutes: u64,
    },
}

#[derive(Debug, Clone)]
pub struct IdleController {
    timer_active: bool,
    prompt_shown: bool,
    idle_flagged: bool,
    needs_review: bool,
    idle_timeout_minutes: u64,
    unanswered_action: UnansweredAction,
    idle_notified_at: Option<String>,
    needs_review_notified_for: Option<String>,
}

impl Default for IdleController {
    fn default() -> Self {
        Self {
            timer_active: false,
            prompt_shown: false,
            idle_flagged: false,
            needs_review: false,
            idle_timeout_minutes: DEFAULT_IDLE_TIMEOUT_MINUTES,
            unanswered_action: UnansweredAction::Review,
            idle_notified_at: None,
            needs_review_notified_for: None,
        }
    }
}

impl IdleController {
    pub fn idle_timeout_minutes(&self) -> u64 {
        self.idle_timeout_minutes
    }

    pub fn should_send_heartbeat(&self, os_idle_seconds: Option<u64>) -> bool {
        if !self.timer_active || self.prompt_shown || self.idle_flagged || self.needs_review {
            return false;
        }
        let Some(idle_seconds) = os_idle_seconds else {
            // Do not blindly send heartbeats on platforms where OS idle time is unavailable.
            return false;
        };
        let threshold_seconds = self.idle_timeout_minutes * 60;
        if idle_seconds >= threshold_seconds {
            return false;
        }
        idle_seconds < HEARTBEAT_ACTIVE_WINDOW_SECONDS
    }

    pub fn evaluate_status(&mut self, status: &ServerTimerSnapshot) -> IdleEvent {
        let active = status.active && !status.paused;
        self.timer_active = active;
        self.idle_flagged = status.idle_notified;
        self.needs_review = status.needs_review;
        if status.idle_timeout_minutes.is_some() {
            self.idle_timeout_minutes = clamp_idle_timeout_minutes(status.idle_timeout_minutes);
        }
        if status.idle_unanswered_action.is_some() {
            self.unanswered_action =
                UnansweredAction::parse(status.idle_unanswered_action.as_deref());
        }

        if !active {
            let had_prompt = self.prompt_shown;
            self.clear_grace();
            self.needs_review_notified_for = None;
            return if had_prompt {
                IdleEvent::DismissPrompt
            } else {
                IdleEvent::None
            };
        }

        if status.needs_review {
            self.clear_grace();
            let key = status
                .timer_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "unknown".to_owned());
            if self.needs_review_notified_for.as_deref() != Some(key.as_str()) {
                self.needs_review_notified_for = Some(key);
                return IdleEvent::NeedsReview {
                    timer_id: status.timer_id,
                    idle_timeout_minutes: self.idle_timeout_minutes,
                };
            }
            return IdleEvent::None;
        }

        self.needs_review_notified_for = None;

        if !status.idle_notified {
            if self.prompt_shown {
                self.clear_grace();
                return IdleEvent::DismissPrompt;
            }
            return IdleEvent::None;
        }

        // Only prompt when the server supplied its check token so cross-device
        // answers participate in first-answer-wins.
        let Some(token) = status
            .idle_notified_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return IdleEvent::None;
        };

        if self.prompt_shown && self.idle_notified_at.as_deref() == Some(token) {
            return IdleEvent::None;
        }

        self.prompt_shown = true;
        self.idle_notified_at = Some(token.to_owned());
        IdleEvent::ShowPrompt {
            idle_notified_at: token.to_owned(),
            idle_timeout_minutes: self.idle_timeout_minutes,
            unanswered_action: self.unanswered_action,
            grace_seconds: GRACE_SECONDS,
        }
    }

    pub fn clear_grace(&mut self) {
        self.prompt_shown = false;
        self.idle_notified_at = None;
    }

    pub fn current_token(&self) -> Option<&str> {
        self.idle_notified_at.as_deref()
    }
}

/// Read native OS idle time in whole seconds (`None` when unsupported on this platform).
#[cfg(windows)]
pub fn system_idle_seconds() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is stack-allocated with `cbSize` properly initialized.
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if ok == 0 {
        return None;
    }
    // SAFETY: `GetTickCount` is always safe and returns wrapped u32 milliseconds.
    let now = unsafe { GetTickCount() };
    Some(u64::from(now.wrapping_sub(info.dwTime)) / 1000)
}

#[cfg(target_os = "macos")]
pub fn system_idle_seconds() -> Option<u64> {
    use std::process::Command;
    let Ok(output) = Command::new("ioreg").args(["-c", "IOHIDSystem"]).output() else {
        return None;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if line.contains("HIDIdleTime")
            && let Some(raw) = line.split('=').nth(1)
            && let Ok(nanos) = raw.trim().parse::<u64>()
        {
            return Some(nanos / 1_000_000_000);
        }
    }
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn system_idle_seconds() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heartbeat_gated_strictly_by_os_activity_and_prompt_state() {
        let mut ctrl = IdleController::default();
        assert!(!ctrl.should_send_heartbeat(Some(0)));

        let active = ServerTimerSnapshot {
            active: true,
            paused: false,
            timer_id: Some(7),
            idle_timeout_minutes: Some(15),
            ..Default::default()
        };
        assert_eq!(ctrl.evaluate_status(&active), IdleEvent::None);
        assert!(ctrl.should_send_heartbeat(Some(10)));
        assert!(!ctrl.should_send_heartbeat(Some(60)));
        assert!(!ctrl.should_send_heartbeat(Some(900)));
        assert!(!ctrl.should_send_heartbeat(None));

        // Server arms idle_notified WITH token -> ShowPrompt, stop heartbeating.
        let idle = ServerTimerSnapshot {
            idle_notified: true,
            idle_notified_at: Some("2026-12-27T12:00:00Z".to_owned()),
            idle_unanswered_action: Some("auto_stop".to_owned()),
            ..active.clone()
        };
        assert_eq!(
            ctrl.evaluate_status(&idle),
            IdleEvent::ShowPrompt {
                idle_notified_at: "2026-12-27T12:00:00Z".to_owned(),
                idle_timeout_minutes: 15,
                unanswered_action: UnansweredAction::AutoStop,
                grace_seconds: GRACE_SECONDS,
            }
        );
        assert!(!ctrl.should_send_heartbeat(Some(0)));
        // Duplicate poll with same token does not re-arm.
        assert_eq!(ctrl.evaluate_status(&idle), IdleEvent::None);

        // Server flags needs_review -> dismisses grace, notifies once, AND NEVER heartbeats.
        let review = ServerTimerSnapshot {
            idle_notified: false,
            needs_review: true,
            ..active.clone()
        };
        assert_eq!(
            ctrl.evaluate_status(&review),
            IdleEvent::NeedsReview {
                timer_id: Some(7),
                idle_timeout_minutes: 15,
            }
        );
        assert!(!ctrl.should_send_heartbeat(Some(0)));
        assert_eq!(ctrl.evaluate_status(&review), IdleEvent::None);
    }

    #[test]
    fn prompt_never_arms_without_server_check_token_and_blocks_heartbeat() {
        let mut ctrl = IdleController::default();
        let missing_token = ServerTimerSnapshot {
            active: true,
            idle_notified: true,
            idle_notified_at: None,
            ..Default::default()
        };
        assert_eq!(ctrl.evaluate_status(&missing_token), IdleEvent::None);
        assert!(!ctrl.should_send_heartbeat(Some(0)));
    }

    #[test]
    fn clamps_timeout_and_parses_unanswered_action() {
        assert_eq!(clamp_idle_timeout_minutes(None), 30);
        assert_eq!(clamp_idle_timeout_minutes(Some(0)), 30);
        assert_eq!(clamp_idle_timeout_minutes(Some(999)), 480);
        assert_eq!(
            UnansweredAction::parse(Some("auto_stop")),
            UnansweredAction::AutoStop
        );
        assert_eq!(
            UnansweredAction::parse(Some("other")),
            UnansweredAction::Review
        );
    }
}
