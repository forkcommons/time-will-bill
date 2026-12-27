//! Team chat search of the old `TeamChatService.search`. The chat area owns the chat tables and
//! its `search_messages` does the lookup; this keeps the old search reply shape.

use serde_json::{Value, json};
use twb_core::{Reader, Result, User};

/// "1", "true" or "yes", as the old `has_file` inputs.
pub fn parse_has_file(raw: Option<&str>) -> bool {
    matches!(raw, Some("1" | "true" | "yes"))
}

/// The chat renderer of the chat area: markdown, `@name` mentions and `#task-12` links, safe HTML.
pub fn render_message_html(text: &str) -> String {
    twb_chat::render::render_message_html(text)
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
            "<p>hi <span class=\"chat-mention\" data-username=\"sam\">@sam</span> see <a class=\"chat-task-ref\" href=\"/tasks/12\" data-task-id=\"12\">#task-12</a> &amp; &lt;b&gt;</p>\n"
        );
        assert_eq!(render_message_html("one\ntwo"), "<p>one<br>two</p>\n");
        assert!(render_message_html("please **bold** this").contains("<strong>bold</strong>"));
        assert!(parse_has_file(Some("1")));
        assert!(parse_has_file(Some("true")));
        assert!(parse_has_file(Some("yes")));
        assert!(!parse_has_file(Some("no")));
        assert!(!parse_has_file(None));
    }
}
