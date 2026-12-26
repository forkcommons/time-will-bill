//! Team chat search of the old `TeamChatService.search`, reading the chat tables with SQL
//! (the chat area is not built yet; see the report).

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use twb_core::rusqlite::params_from_iter;
use twb_core::serde_json;
use twb_core::{Instant, Reader, Result, User};

use crate::rules;

fn parse_json(text: Option<String>) -> Option<Value> {
    text.and_then(|t| serde_json::from_str(&t).ok())
}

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

fn reaction_summary(r: &Reader, message_id: i64, viewer_id: i64) -> Result<Value> {
    let mut q = r.prepare(
        "SELECT emoji, user_id FROM chat_message_reactions WHERE message_id = ?1 ORDER BY id",
    )?;
    let rows: Vec<(String, i64)> = q
        .query_map([message_id], |x| Ok((x.get(0)?, x.get(1)?)))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut summary: BTreeMap<String, (Vec<i64>, bool)> = BTreeMap::new();
    for (emoji, user_id) in rows {
        let entry = summary.entry(emoji).or_insert_with(|| (Vec::new(), false));
        entry.0.push(user_id);
        if user_id == viewer_id {
            entry.1 = true;
        }
    }
    let mut out = Map::new();
    for (emoji, (ids, me)) in summary {
        out.insert(
            emoji,
            json!({"count": ids.len(), "user_ids": ids, "me": me}),
        );
    }
    Ok(Value::Object(out))
}

fn legacy_reactions(value: Option<Value>, viewer_id: i64) -> Value {
    let mut out = Map::new();
    if let Some(Value::Object(map)) = value {
        for (emoji, ids) in map {
            let users: Vec<i64> = ids
                .as_array()
                .map(|list| list.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default();
            let me = users.contains(&viewer_id);
            out.insert(
                emoji,
                json!({"count": users.len(), "user_ids": users, "me": me}),
            );
        }
    }
    Value::Object(out)
}

struct MessageRow {
    id: i64,
    channel_id: i64,
    user_id: i64,
    message: String,
    message_type: String,
    attachment_url: Option<String>,
    attachment_filename: Option<String>,
    attachment_size: Option<i64>,
    reply_to_id: Option<i64>,
    thread_root_id: Option<i64>,
    reply_count: i64,
    last_reply_at: Option<Instant>,
    mentions: Option<Value>,
    reactions: Option<Value>,
    meta: Option<Value>,
    is_edited: bool,
    is_deleted: bool,
    is_pinned: bool,
    pinned_by: Option<i64>,
    pinned_at: Option<Instant>,
    created_at: Instant,
    edited_at: Option<Instant>,
    deleted_at: Option<Instant>,
    username: Option<String>,
    full_name: Option<String>,
    avatar_filename: Option<String>,
}

fn attachments(r: &Reader, message_id: i64, channel_id: i64) -> Result<Vec<Value>> {
    let mut q = r.prepare(
        "SELECT id, filename, size, mime_type, width, height FROM chat_attachments
         WHERE message_id = ?1 ORDER BY id",
    )?;
    let rows = q.query_map([message_id], |x| {
        let id: i64 = x.get(0)?;
        let filename: Option<String> = x.get(1)?;
        let size: Option<i64> = x.get(2)?;
        let mime: Option<String> = x.get(3)?;
        let width: Option<i64> = x.get(4)?;
        let height: Option<i64> = x.get(5)?;
        let url = format!("/chat/channels/{channel_id}/attachments/{id}");
        let preview = if mime.as_deref().is_some_and(|m| m.starts_with("image/")) {
            Some(format!("{url}/preview"))
        } else {
            None
        };
        Ok(json!({
            "id": id,
            "filename": filename,
            "size": size,
            "mime_type": mime,
            "width": width,
            "height": height,
            "url": url,
            "preview_url": preview,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn serialize(r: &Reader, row: &MessageRow, viewer_id: i64) -> Result<Value> {
    let legacy_url = if row.attachment_url.is_some() && !row.is_deleted {
        Some(format!(
            "/chat/channels/{}/messages/{}/attachments/download",
            row.channel_id, row.id
        ))
    } else {
        None
    };
    let mut attachment_rows = if row.is_deleted {
        Vec::new()
    } else {
        attachments(r, row.id, row.channel_id)?
    };
    if attachment_rows.is_empty() && !row.is_deleted && row.attachment_url.is_some() {
        attachment_rows.push(json!({
            "id": null,
            "filename": row.attachment_filename,
            "size": row.attachment_size,
            "mime_type": null,
            "url": legacy_url,
            "preview_url": null,
        }));
    }
    let display_name = row
        .full_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .or_else(|| row.username.clone());
    let avatar_url = row
        .avatar_filename
        .as_deref()
        .filter(|f| !f.is_empty())
        .map(|f| format!("/api/v1/avatars/{}", f.rsplit('/').next().unwrap_or(f)));
    let reactions = {
        let from_table = reaction_summary(r, row.id, viewer_id)?;
        if from_table.as_object().is_some_and(|m| !m.is_empty()) {
            from_table
        } else {
            legacy_reactions(row.reactions.clone(), viewer_id)
        }
    };
    let message_text = if row.is_deleted {
        String::new()
    } else {
        row.message.clone()
    };
    let message_html = if row.is_deleted {
        "<span class=\"chat-msg-deleted\">Message deleted</span>".to_owned()
    } else {
        render_message_html(&row.message)
    };
    Ok(json!({
        "id": row.id,
        "channel_id": row.channel_id,
        "user_id": row.user_id,
        "username": row.username,
        "display_name": display_name,
        "avatar_url": avatar_url,
        "message": message_text,
        "message_type": row.message_type,
        "attachment_url": legacy_url,
        "attachment_filename": if row.is_deleted { None } else { row.attachment_filename.clone() },
        "attachment_size": if row.is_deleted { None } else { row.attachment_size },
        "attachments": attachment_rows,
        "reply_to_id": row.reply_to_id,
        "thread_root_id": row.thread_root_id,
        "reply_count": row.reply_count,
        "last_reply_at": row.last_reply_at,
        "mentions": row.mentions.clone().unwrap_or_else(|| json!([])),
        "reactions": reactions,
        "meta": if row.is_deleted { None } else { row.meta.clone() },
        "is_edited": row.is_edited,
        "is_deleted": row.is_deleted,
        "is_pinned": row.is_pinned,
        "pinned_by": row.pinned_by,
        "pinned_at": row.pinned_at,
        "created_at": row.created_at,
        "edited_at": row.edited_at,
        "deleted_at": row.deleted_at,
        "message_html": message_html,
    }))
}

/// The old TeamChatService.search: messages the person may see that hold `q`.
pub fn search(
    r: &Reader,
    user: &User,
    q: &str,
    channel_id: Option<i64>,
    from_user: Option<i64>,
    has_file: bool,
    limit: i64,
) -> Result<Vec<Value>> {
    let q = q.trim();
    if q.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let limit = rules::clamp_limit(if limit <= 0 { 50 } else { limit });
    let mut q_allowed =
        r.prepare("SELECT channel_id FROM chat_channel_members WHERE user_id = ?1")?;
    let mut allowed: Vec<i64> = q_allowed
        .query_map([user.id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    if let Some(channel_id) = channel_id {
        let is_member = allowed.contains(&channel_id);
        let admin_view = if !is_member && user.is_admin {
            let channel_type: Option<String> = r
                .query_row(
                    "SELECT channel_type FROM chat_channels WHERE id = ?1",
                    [channel_id],
                    |x| x.get(0),
                )
                .ok();
            matches!(channel_type.as_deref(), Some("public" | "private"))
        } else {
            false
        };
        if !is_member && !admin_view {
            return Ok(Vec::new());
        }
        allowed = vec![channel_id];
    }
    if allowed.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = allowed.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let mut values: Vec<twb_core::rusqlite::types::Value> =
        allowed.into_iter().map(Into::into).collect();
    let like = format!("%{q}%");
    values.push(like.into());
    let mut sql = format!(
        "SELECT m.id, m.channel_id, m.user_id, m.message, m.message_type, m.attachment_url,
                m.attachment_filename, m.attachment_size, m.reply_to_id, m.thread_root_id,
                m.reply_count, m.last_reply_at, m.mentions, m.reactions, m.meta, m.is_edited,
                m.is_deleted, m.is_pinned, m.pinned_by, m.pinned_at, m.created_at, m.edited_at,
                m.deleted_at, u.username, u.full_name, u.avatar_filename
         FROM chat_messages m LEFT JOIN users u ON u.id = m.user_id
         WHERE m.channel_id IN ({placeholders}) AND m.is_deleted = 0
           AND twb_lower(m.message) LIKE twb_lower(?)"
    );
    if let Some(from_user) = from_user {
        sql.push_str(" AND m.user_id = ?");
        values.push(from_user.into());
    }
    if has_file {
        sql.push_str(" AND (m.attachment_url IS NOT NULL OR m.message_type = 'file')");
    }
    sql.push_str(" ORDER BY m.id DESC LIMIT ?");
    values.push(limit.into());
    let mut stmt = r.prepare(&sql)?;
    let rows = stmt
        .query_map(params_from_iter(values), |x| {
            Ok(MessageRow {
                id: x.get(0)?,
                channel_id: x.get(1)?,
                user_id: x.get(2)?,
                message: x.get(3)?,
                message_type: x.get(4)?,
                attachment_url: x.get(5)?,
                attachment_filename: x.get(6)?,
                attachment_size: x.get(7)?,
                reply_to_id: x.get(8)?,
                thread_root_id: x.get(9)?,
                reply_count: x.get(10)?,
                last_reply_at: x.get(11)?,
                mentions: parse_json(x.get(12)?),
                reactions: parse_json(x.get(13)?),
                meta: parse_json(x.get(14)?),
                is_edited: x.get(15)?,
                is_deleted: x.get(16)?,
                is_pinned: x.get(17)?,
                pinned_by: x.get(18)?,
                pinned_at: x.get(19)?,
                created_at: x.get(20)?,
                edited_at: x.get(21)?,
                deleted_at: x.get(22)?,
                username: x.get(23)?,
                full_name: x.get(24)?,
                avatar_filename: x.get(25)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(serialize(r, row, user.id)?);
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
