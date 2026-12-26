//! The rules of team chat that do not need the database, as the old
//! `app/models/team_chat.py`, `app/services/team_chat_service.py` and `app/routes/team_chat.py`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::files::Rules;
use twb_core::{Error, Instant, Result};

pub const DM_TYPES: &[&str] = &["direct", "group_dm"];

/// The old `ALLOWED_EXTENSIONS` of the chat upload route.
pub const CHAT_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "pdf", "doc", "docx", "txt", "xls", "xlsx", "zip", "rar",
    "csv", "json",
];

/// 10 MB, as the old `MAX_FILE_SIZE`.
pub const CHAT_FILES: Rules = Rules {
    max_bytes: 10 * 1024 * 1024,
    extensions: CHAT_EXTENSIONS,
};

/// Sorted pair key so that a direct message is found in O(1) (old `direct_key_for`).
pub fn direct_key_for(user_a: i64, user_b: i64) -> String {
    let (lo, hi) = if user_a <= user_b {
        (user_a, user_b)
    } else {
        (user_b, user_a)
    };
    format!("{lo}:{hi}")
}

/// The key of exactly two different people (old `_dm_direct_key`).
pub fn dm_direct_key(user_ids: &[i64]) -> Option<String> {
    let ids: BTreeSet<i64> = user_ids.iter().copied().collect();
    if ids.len() == 2 {
        Some(direct_key_for(
            *ids.iter().next()?,
            *ids.iter().next_back()?,
        ))
    } else {
        None
    }
}

pub fn is_dm(channel_type: &str) -> bool {
    DM_TYPES.contains(&channel_type)
}

/// The usernames that the old `ChatMessage.parse_mentions` found, and the special handles.
pub fn parse_mentions(message: &str) -> (Vec<String>, Vec<String>) {
    let chars: Vec<char> = message.chars().collect();
    let mut users = Vec::new();
    let mut special = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            let mut j = i + 1;
            let start = j;
            while j < chars.len() && is_mention_char(chars[j]) {
                j += 1;
            }
            if j > start {
                let text: String = chars[start..j].iter().collect();
                let lowered = text.to_lowercase();
                if lowered == "channel" || lowered == "here" || lowered == "everyone" {
                    if !special.contains(&lowered) {
                        special.push(lowered);
                    }
                } else if !users.contains(&lowered) {
                    users.push(lowered);
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    (users, special)
}

fn is_mention_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-')
}

/// `@channel` or `@here` (the old `_resolve_mentions` test) tells every member but the sender.
pub fn addresses_channel(text: &str) -> bool {
    let lowered = text.to_lowercase();
    lowered.contains("@channel") || lowered.contains("@here")
}

/// How the old `_preview_message` shows the last message of a sidebar row.
pub fn preview_text(
    message: &str,
    message_type: &str,
    attachment_filename: Option<&str>,
) -> String {
    let mut text = message.to_owned();
    if message_type == "system" {
        if text.is_empty() {
            text = "[system]".to_owned();
        }
    } else if let Some(name) = attachment_filename
        && text.is_empty()
    {
        text = format!("📎 {name}");
    }
    if text.chars().count() > 120 {
        let head: String = text.chars().take(117).collect();
        text = format!("{head}…");
    }
    text
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ChatNotificationLevel")]
pub enum NotificationLevel {
    All,
    Mentions,
    None,
}

impl NotificationLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            NotificationLevel::All => "all",
            NotificationLevel::Mentions => "mentions",
            NotificationLevel::None => "none",
        }
    }

    pub fn parse(text: &str) -> Result<NotificationLevel> {
        Ok(match text.trim().to_ascii_lowercase().as_str() {
            "all" => NotificationLevel::All,
            "mentions" => NotificationLevel::Mentions,
            "none" => NotificationLevel::None,
            _ => {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_REQUEST,
                    "validation_error",
                    "Invalid notification level",
                ));
            }
        })
    }
}

/// The old `_should_notify_member`.
pub fn should_notify(
    level: NotificationLevel,
    muted_until: Option<Instant>,
    now: Instant,
    mentioned: bool,
) -> bool {
    if muted_until.is_some_and(|until| until > now) {
        return false;
    }
    match level {
        NotificationLevel::None => false,
        NotificationLevel::Mentions => mentioned,
        NotificationLevel::All => true,
    }
}

/// The slug of a project channel name (old `_slug_channel_name`).
pub fn slug_channel_name(name: &str, id: i64) -> String {
    let base = if name.trim().is_empty() {
        format!("project-{id}")
    } else {
        name.trim().to_lowercase()
    };
    let mut out = String::new();
    let mut last_dash = false;
    for ch in base.chars() {
        if ch.is_alphanumeric() || ch == '-' {
            out.push(ch);
            last_dash = ch == '-';
        } else if (ch.is_whitespace() || ch == '_') && !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let short: String = trimmed.chars().take(180).collect();
    if short.is_empty() {
        format!("project-{id}")
    } else {
        short
    }
}

/// The old `_handle_slash_command` split: command in small letters and the rest.
pub fn slash_command(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    if !text.starts_with('/') {
        return None;
    }
    let mut parts = text.splitn(2, char::is_whitespace);
    let cmd = parts.next().unwrap_or("").to_lowercase();
    let arg = parts.next().unwrap_or("").trim_start().to_owned();
    Some((cmd, arg))
}

/// The hours of `/mute`: a whole number, else 24.
pub fn mute_hours(arg: &str) -> i64 {
    let trimmed = arg.trim();
    if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        trimmed.parse().unwrap_or(24)
    } else {
        24
    }
}

/// The `/tt` text without the leading command: `subcommand` and the rest.
pub fn timer_command(text: &str) -> (String, String) {
    let text = text.trim();
    let mut parts = text.splitn(2, char::is_whitespace);
    let sub = parts.next().unwrap_or("").to_lowercase();
    let arg = parts.next().unwrap_or("").trim().to_owned();
    (sub, arg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direct_key_does_not_depend_on_the_order() {
        assert_eq!(direct_key_for(5, 12), "5:12");
        assert_eq!(direct_key_for(12, 5), "5:12");
        assert_eq!(dm_direct_key(&[7]), None);
        assert_eq!(dm_direct_key(&[7, 7]), None);
        assert_eq!(dm_direct_key(&[9, 4]), Some("4:9".to_owned()));
    }

    #[test]
    fn mentions_find_people_and_special_handles() {
        let (users, special) = parse_mentions("Hi @Sam.B, ask @bob- and @channel");
        assert_eq!(users, vec!["sam.b", "bob-"]);
        assert_eq!(special, vec!["channel"]);
        assert!(addresses_channel("hello @here"));
        assert!(!addresses_channel("hello @her"));
        let (users, special) = parse_mentions("@everyone");
        assert!(users.is_empty());
        assert_eq!(special, vec!["everyone"]);
    }

    #[test]
    fn the_preview_is_short_with_the_old_marks() {
        assert_eq!(preview_text("hello", "text", None), "hello");
        assert_eq!(preview_text("", "system", None), "[system]");
        assert_eq!(preview_text("", "file", Some("a.pdf")), "📎 a.pdf");
        let long = "x".repeat(130);
        let shown = preview_text(&long, "text", None);
        assert_eq!(shown.chars().count(), 118);
        assert!(shown.ends_with('…'));
    }

    #[test]
    fn a_member_is_told_by_the_notification_level_and_mute() {
        let now = Instant::parse("2026-03-04T10:00:00Z").unwrap();
        assert!(should_notify(NotificationLevel::All, None, now, false));
        assert!(!should_notify(
            NotificationLevel::Mentions,
            None,
            now,
            false
        ));
        assert!(should_notify(NotificationLevel::Mentions, None, now, true));
        assert!(!should_notify(NotificationLevel::None, None, now, true));
        assert!(!should_notify(
            NotificationLevel::All,
            Some(now.add_seconds(60)),
            now,
            true
        ));
        assert!(should_notify(
            NotificationLevel::All,
            Some(now.add_seconds(-60)),
            now,
            true
        ));
    }

    #[test]
    fn channel_names_are_slugs() {
        assert_eq!(slug_channel_name("Harbour Lease!", 4), "harbour-lease");
        assert_eq!(slug_channel_name("  ", 4), "project-4");
        assert_eq!(slug_channel_name("A__B  C", 1), "a-b-c");
    }

    #[test]
    fn slash_commands_split_at_the_first_space() {
        assert_eq!(
            slash_command("/topic  Ships and sails "),
            Some(("/topic".to_owned(), "Ships and sails".to_owned()))
        );
        assert_eq!(slash_command("hi /topic"), None);
        assert_eq!(mute_hours("12"), 12);
        assert_eq!(mute_hours("abc"), 24);
        assert_eq!(mute_hours(""), 24);
        assert_eq!(
            timer_command("start My Project"),
            ("start".to_owned(), "My Project".to_owned())
        );
    }
}
