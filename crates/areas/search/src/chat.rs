//! Team chat search of the old `TeamChatService.search`. The chat area owns the chat tables and
//! its `search_messages` does the lookup; this keeps the old search reply shape.

use serde_json::{Value, json};
use twb_core::{Reader, Result, User};

/// "1", "true" or "yes", as the old `has_file` inputs.
pub fn parse_has_file(raw: Option<&str>) -> bool {
    matches!(raw, Some("1" | "true" | "yes"))
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(ch),
        }
    }
    out
}

fn is_handle_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-')
}

/// The old render_message_html: the text with its mentions and task links, nothing unsafe.
pub fn render_message_html(text: &str) -> String {
    let escaped = escape_html(text);
    let chars: Vec<char> = escaped.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '#' && chars[i..].starts_with(&['#', 't', 'a', 's', 'k', '-']) {
            let mut end = i + 6;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            if end > i + 6 {
                let id: String = chars[i + 6..end].iter().collect();
                out.push_str(&format!(
                    "<a href=\"/tasks/{id}\" class=\"chat-ref\">#task-{id}</a>"
                ));
                i = end;
                continue;
            }
        }
        if ch == '@' {
            let mut end = i + 1;
            while end < chars.len() && is_handle_char(chars[end]) {
                end += 1;
            }
            if end > i + 1 {
                let handle: String = chars[i + 1..end].iter().collect();
                out.push_str(&format!("<span class=\"chat-mention\">@{handle}</span>"));
                i = end;
                continue;
            }
        }
        if ch == '\n' {
            out.push_str("<br>");
        } else {
            out.push(ch);
        }
        i += 1;
    }
    out
}

/// The old TeamChatService.search: messages the person may see that hold `q`. The chat area
/// owns the chat tables and decides which messages a person may see; this keeps the old reply
/// shape, with the message HTML rendered as the old search page did.
pub fn search(
    r: &Reader,
    user: &User,
    q: &str,
    channel_id: Option<i64>,
    from_user: Option<i64>,
    has_file: bool,
    limit: i64,
) -> Result<Vec<Value>> {
    let messages =
        twb_chat::store::search_messages(r, user, q, channel_id, from_user, has_file, limit)?;
    let mut out = Vec::with_capacity(messages.len());
    for message in messages {
        let mut value = serde_json::to_value(&message)?;
        if !message.is_deleted {
            value["message_html"] = json!(render_message_html(&message.message));
        }
        out.push(value);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_and_task_numbers_are_marked_up_safely() {
        assert_eq!(
            render_message_html("hi @sam see #task-12 & <b>"),
            "hi <span class=\"chat-mention\">@sam</span> see <a href=\"/tasks/12\" class=\"chat-ref\">#task-12</a> &amp; &lt;b&gt;"
        );
        assert_eq!(render_message_html("one\ntwo"), "one<br>two");
        assert!(parse_has_file(Some("1")));
        assert!(parse_has_file(Some("true")));
        assert!(parse_has_file(Some("yes")));
        assert!(!parse_has_file(Some("no")));
        assert!(!parse_has_file(None));
    }
}
