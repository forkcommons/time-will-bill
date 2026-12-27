//! Reading and writing the chat tables: channels, members, messages, reactions, attachments,
//! read state and typing. Rules follow `app/services/team_chat_service.py`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::render::render_message_html;
use crate::rules::{self, NotificationLevel};

// ---------------------------------------------------------------------------
// Shapes sent to the screens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Peer {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Preview {
    pub id: i64,
    pub message: String,
    pub user_id: i64,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Channel {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub topic: Option<String>,
    pub channel_type: String,
    pub created_by: i64,
    pub project_id: Option<i64>,
    pub is_archived: bool,
    pub is_default: bool,
    pub auto_created_for: Option<String>,
    pub direct_key: Option<String>,
    pub last_message_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub message_count: i64,
    pub member_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_member: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_admin: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub membership: Option<Member>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub peer: Option<Peer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unread_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mention_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_starred: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notification_level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_message: Option<Preview>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Member {
    pub id: i64,
    pub channel_id: i64,
    pub user_id: i64,
    pub is_admin: bool,
    pub notifications_enabled: bool,
    pub notification_level: String,
    pub muted_until: Option<Instant>,
    pub is_starred: bool,
    pub joined_at: Instant,
    pub last_read_at: Option<Instant>,
    pub last_read_message_id: Option<i64>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MemberSummary {
    pub user_id: i64,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub is_admin: bool,
    pub joined_at: Instant,
    pub notification_level: String,
    pub is_starred: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Attachment {
    pub id: Option<i64>,
    pub filename: Option<String>,
    pub size: Option<i64>,
    pub mime_type: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub url: String,
    pub preview_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReactionBucket {
    pub count: i64,
    pub user_ids: Vec<i64>,
    pub me: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Message {
    pub id: i64,
    pub channel_id: i64,
    pub user_id: i64,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub message: String,
    pub message_type: String,
    pub attachment_url: Option<String>,
    pub attachment_filename: Option<String>,
    pub attachment_size: Option<i64>,
    pub attachments: Vec<Attachment>,
    pub reply_to_id: Option<i64>,
    pub thread_root_id: Option<i64>,
    pub reply_count: i64,
    pub last_reply_at: Option<Instant>,
    pub mentions: Vec<i64>,
    pub reactions: BTreeMap<String, ReactionBucket>,
    pub meta: Option<Value>,
    pub is_edited: bool,
    pub is_deleted: bool,
    pub is_pinned: bool,
    pub pinned_by: Option<i64>,
    pub pinned_at: Option<Instant>,
    pub created_at: Instant,
    pub edited_at: Option<Instant>,
    pub deleted_at: Option<Instant>,
    pub message_html: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserHit {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TypingUser {
    pub user_id: i64,
    pub display_name: String,
    pub thread_root_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChannelDetail {
    pub channel: Channel,
    pub members: Vec<MemberSummary>,
    pub pinned: Vec<Message>,
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn avatar_url(filename: Option<&str>) -> Option<String> {
    filename
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(|f| format!("/api/v1/avatars/{}", f.rsplit('/').next().unwrap_or(f)))
}

fn display_name(username: &str, full_name: Option<&str>) -> String {
    full_name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| username.to_owned())
}

struct UserInfo {
    id: i64,
    username: String,
    display_name: String,
    avatar_url: Option<String>,
    status: String,
}

fn status_of(now: Instant, last_seen: Option<Instant>, last_login: Option<Instant>) -> String {
    twb_users::rules::status_of(now, last_seen, last_login).to_owned()
}

fn user_info(r: &Reader, id: i64) -> Result<Option<UserInfo>> {
    let now = r.now();
    let row = r
        .query_row(
            "SELECT id, username, full_name, avatar_filename, last_seen_at, last_login FROM users WHERE id = ?1",
            [id],
            |x| {
                let username: String = x.get(1)?;
                let full_name: Option<String> = x.get(2)?;
                let avatar: Option<String> = x.get(3)?;
                let last_seen: Option<Instant> = x.get(4)?;
                let last_login: Option<Instant> = x.get(5)?;
                Ok(UserInfo {
                    id: x.get(0)?,
                    display_name: display_name(&username, full_name.as_deref()),
                    username,
                    avatar_url: avatar_url(avatar.as_deref()),
                    status: status_of(now, last_seen, last_login),
                })
            },
        )
        .optional()?;
    Ok(row)
}

fn parse_json(text: Option<String>) -> Option<Value> {
    text.and_then(|t| serde_json::from_str(&t).ok())
}

fn mentions_vec(value: Option<Value>) -> Vec<i64> {
    value
        .and_then(|v| v.as_array().cloned())
        .map(|list| list.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Channels
// ---------------------------------------------------------------------------

const CHANNEL_SELECT: &str = "SELECT c.id, c.name, c.description, c.topic, c.channel_type, c.created_by,
    c.project_id, c.is_archived, c.is_default, c.auto_created_for, c.direct_key, c.last_message_at,
    c.created_at, c.updated_at,
    (SELECT count(*) FROM chat_messages m WHERE m.channel_id = c.id AND m.is_deleted = 0 AND m.thread_root_id IS NULL),
    (SELECT count(*) FROM chat_channel_members cm WHERE cm.channel_id = c.id)
    FROM chat_channels c";

fn read_channel(row: &Row) -> twb_core::rusqlite::Result<Channel> {
    Ok(Channel {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        topic: row.get(3)?,
        channel_type: row.get(4)?,
        created_by: row.get(5)?,
        project_id: row.get(6)?,
        is_archived: row.get(7)?,
        is_default: row.get(8)?,
        auto_created_for: row.get(9)?,
        direct_key: row.get(10)?,
        last_message_at: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        message_count: row.get(14)?,
        member_count: row.get(15)?,
        is_member: None,
        is_admin: None,
        membership: None,
        peer: None,
        unread_count: None,
        mention_count: None,
        is_starred: None,
        notification_level: None,
        last_message: None,
    })
}

pub fn get_channel(r: &Reader, id: i64) -> Result<Option<Channel>> {
    Ok(r.query_row(
        &format!("{CHANNEL_SELECT} WHERE c.id = ?1"),
        [id],
        read_channel,
    )
    .optional()?)
}

pub fn require_channel(r: &Reader, id: i64) -> Result<Channel> {
    get_channel(r, id)?.ok_or_else(|| Error::not_found("Channel not found"))
}

/// Adds `is_member` and `is_admin`, as the old `serialize_channel(channel, viewer=...)`.
pub fn with_viewer(r: &Reader, mut channel: Channel, viewer_id: i64) -> Result<Channel> {
    let membership = get_membership(r, channel.id, viewer_id)?;
    channel.is_member = Some(membership.is_some());
    channel.is_admin = Some(membership.as_ref().is_some_and(|m| m.is_admin));
    Ok(channel)
}

pub fn get_membership(r: &Reader, channel_id: i64, user_id: i64) -> Result<Option<Member>> {
    let now = r.now();
    let row = r
        .query_row(
            "SELECT cm.id, cm.channel_id, cm.user_id, cm.is_admin, cm.notifications_enabled,
                    cm.notification_level, cm.muted_until, cm.is_starred, cm.joined_at,
                    cm.last_read_at, cm.last_read_message_id, u.username, u.full_name,
                    u.avatar_filename, u.last_seen_at, u.last_login
             FROM chat_channel_members cm LEFT JOIN users u ON u.id = cm.user_id
             WHERE cm.channel_id = ?1 AND cm.user_id = ?2",
            params![channel_id, user_id],
            |x| {
                let username: Option<String> = x.get(11)?;
                let full_name: Option<String> = x.get(12)?;
                let avatar: Option<String> = x.get(13)?;
                let last_seen: Option<Instant> = x.get(14)?;
                let last_login: Option<Instant> = x.get(15)?;
                Ok(Member {
                    id: x.get(0)?,
                    channel_id: x.get(1)?,
                    user_id: x.get(2)?,
                    is_admin: x.get(3)?,
                    notifications_enabled: x.get(4)?,
                    notification_level: x.get(5)?,
                    muted_until: x.get(6)?,
                    is_starred: x.get(7)?,
                    joined_at: x.get(8)?,
                    last_read_at: x.get(9)?,
                    last_read_message_id: x.get(10)?,
                    display_name: username
                        .as_deref()
                        .map(|u| display_name(u, full_name.as_deref())),
                    username,
                    avatar_url: avatar_url(avatar.as_deref()),
                    status: status_of(now, last_seen, last_login),
                })
            },
        )
        .optional()?;
    Ok(row)
}

pub fn is_member(r: &Reader, channel_id: i64, user_id: i64) -> Result<bool> {
    let count: i64 = r.query_row(
        "SELECT count(*) FROM chat_channel_members WHERE channel_id = ?1 AND user_id = ?2",
        params![channel_id, user_id],
        |x| x.get(0),
    )?;
    Ok(count > 0)
}

pub fn can_view(r: &Reader, user: &User, channel: &Channel) -> Result<bool> {
    if is_member(r, channel.id, user.id)? {
        return Ok(true);
    }
    Ok(user.is_admin && matches!(channel.channel_type.as_str(), "public" | "private"))
}

pub fn can_post(r: &Reader, user: &User, channel: &Channel) -> Result<bool> {
    if channel.is_archived {
        return Ok(false);
    }
    is_member(r, channel.id, user.id)
}

pub fn can_manage(r: &Reader, user: &User, channel: &Channel) -> Result<bool> {
    if rules::is_dm(&channel.channel_type) {
        return Ok(false);
    }
    if user.is_admin {
        return Ok(true);
    }
    Ok(get_membership(r, channel.id, user.id)?.is_some_and(|m| m.is_admin))
}

fn forbid(message: &'static str) -> Error {
    Error::new(
        twb_core::axum::http::StatusCode::FORBIDDEN,
        "forbidden",
        message,
    )
}

pub fn require_view(r: &Reader, user: &User, channel: &Channel) -> Result<()> {
    if can_view(r, user, channel)? {
        Ok(())
    } else {
        Err(forbid("Access denied"))
    }
}

pub fn require_post(r: &Reader, user: &User, channel: &Channel) -> Result<()> {
    if can_post(r, user, channel)? {
        Ok(())
    } else {
        Err(forbid("Cannot post in this channel"))
    }
}

pub fn require_manage(r: &Reader, user: &User, channel: &Channel) -> Result<()> {
    if can_manage(r, user, channel)? {
        Ok(())
    } else {
        Err(forbid("Insufficient permissions"))
    }
}

pub fn require_view_id(r: &Reader, user: &User, channel_id: i64) -> Result<Channel> {
    let channel = require_channel(r, channel_id)?;
    require_view(r, user, &channel)?;
    Ok(channel)
}

pub fn require_post_id(r: &Reader, user: &User, channel_id: i64) -> Result<Channel> {
    let channel = require_channel(r, channel_id)?;
    require_post(r, user, &channel)?;
    Ok(channel)
}

fn member_ids(r: &Reader, channel_id: i64) -> Result<Vec<i64>> {
    let mut q =
        r.prepare("SELECT user_id FROM chat_channel_members WHERE channel_id = ?1 ORDER BY id")?;
    let rows = q.query_map([channel_id], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn dm_peer(r: &Reader, channel_id: i64, viewer_id: i64) -> Result<Option<Peer>> {
    let other: Option<i64> = r
        .query_row(
            "SELECT user_id FROM chat_channel_members WHERE channel_id = ?1 AND user_id <> ?2 ORDER BY id LIMIT 1",
            params![channel_id, viewer_id],
            |x| x.get(0),
        )
        .optional()?;
    let Some(other) = other else {
        return Ok(None);
    };
    Ok(user_info(r, other)?.map(|u| Peer {
        id: u.id,
        username: u.username,
        display_name: u.display_name,
        avatar_url: u.avatar_url,
        status: u.status,
    }))
}

/// What the old `_unread_for_membership` counted: unread messages and those that mention the person.
fn unread_for(
    r: &Reader,
    user_id: i64,
    channel_id: i64,
    membership: &Member,
) -> Result<(i64, i64)> {
    let mut last_read = membership.last_read_message_id.unwrap_or(0);
    if last_read == 0
        && let Some(at) = membership.last_read_at
    {
        let anchor: Option<i64> = r
            .query_row(
                "SELECT id FROM chat_messages WHERE channel_id = ?1 AND created_at <= ?2 ORDER BY id DESC LIMIT 1",
                params![channel_id, at],
                |x| x.get(0),
            )
            .optional()?;
        last_read = anchor.unwrap_or(0);
    }
    let unread: i64 = r.query_row(
        "SELECT count(*) FROM chat_messages WHERE channel_id = ?1 AND is_deleted = 0
           AND user_id <> ?2 AND id > ?3",
        params![channel_id, user_id, last_read],
        |x| x.get(0),
    )?;
    let mention_count: i64 = r.query_row(
        "SELECT count(*) FROM chat_messages m WHERE m.channel_id = ?1 AND m.is_deleted = 0
           AND m.user_id <> ?2 AND m.id > ?3 AND m.mentions IS NOT NULL
           AND EXISTS (SELECT 1 FROM json_each(m.mentions) j WHERE j.value = ?2)",
        params![channel_id, user_id, last_read],
        |x| x.get(0),
    )?;
    Ok((unread, mention_count))
}

fn last_message_preview(r: &Reader, channel_id: i64) -> Result<Option<Preview>> {
    let row = r
        .query_row(
            "SELECT id, message, user_id, message_type, attachment_filename, created_at, is_deleted
             FROM chat_messages WHERE channel_id = ?1 AND is_deleted = 0 ORDER BY id DESC LIMIT 1",
            [channel_id],
            |x| {
                Ok((
                    x.get::<_, i64>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, i64>(2)?,
                    x.get::<_, String>(3)?,
                    x.get::<_, Option<String>>(4)?,
                    x.get::<_, Instant>(5)?,
                    x.get::<_, bool>(6)?,
                ))
            },
        )
        .optional()?;
    Ok(row.map(
        |(id, message, user_id, kind, filename, created_at, deleted)| {
            let text = if deleted {
                "[deleted]".to_owned()
            } else {
                rules::preview_text(&message, &kind, filename.as_deref())
            };
            Preview {
                id,
                message: text,
                user_id,
                created_at,
            }
        },
    ))
}

pub fn list_sidebar(r: &Reader, user: &User, include_archived: bool) -> Result<Vec<Channel>> {
    let mut q = r.prepare(
        "SELECT cm.channel_id FROM chat_channel_members cm JOIN chat_channels c ON c.id = cm.channel_id
         WHERE cm.user_id = ?1 ORDER BY cm.id",
    )?;
    let ids: Vec<i64> = q
        .query_map([user.id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    let mut items: Vec<(bool, i64, Channel)> = Vec::new();
    for id in ids {
        let Some(channel) = get_channel(r, id)? else {
            continue;
        };
        if channel.is_archived && !include_archived {
            continue;
        }
        let Some(membership) = get_membership(r, id, user.id)? else {
            continue;
        };
        let (unread, mentions) = unread_for(r, user.id, id, &membership)?;
        let mut row = with_viewer(r, channel.clone(), user.id)?;
        row.unread_count = Some(unread);
        row.mention_count = Some(mentions);
        row.is_starred = Some(membership.is_starred);
        row.notification_level = Some(membership.notification_level.clone());
        row.last_message = last_message_preview(r, id)?;
        if channel.channel_type == "direct" {
            row.peer = dm_peer(r, id, user.id)?;
        }
        let activity = channel.last_message_at.unwrap_or(channel.updated_at).unix();
        items.push((membership.is_starred, -activity, row));
    }
    items.sort_by_key(|a| (a.0, a.1));
    Ok(items.into_iter().map(|(_, _, c)| c).collect())
}

pub fn browse_public_channels(
    r: &Reader,
    user: &User,
    query: Option<&str>,
) -> Result<Vec<Channel>> {
    let q_text = query.map(|s| format!("%{}%", s.trim().to_lowercase()));
    let mut q = r.prepare(&format!(
        "{CHANNEL_SELECT} WHERE c.channel_type = 'public' AND c.is_archived = 0
         AND (?1 IS NULL OR twb_lower(c.name) LIKE ?1 OR twb_lower(coalesce(c.description, '')) LIKE ?1)
         ORDER BY c.name ASC LIMIT 100"
    ))?;
    let rows = q.query_map([q_text], read_channel)?;
    let channels: Vec<Channel> = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    let mut out = Vec::with_capacity(channels.len());
    for channel in channels {
        let mut row = with_viewer(r, channel, user.id)?;
        row.is_member = Some(row.is_member.unwrap_or(false));
        out.push(row);
    }
    Ok(out)
}

pub struct NewChannel {
    pub name: String,
    pub created_by: i64,
    pub description: Option<String>,
    pub channel_type: String,
    pub project_id: Option<i64>,
    pub member_ids: Vec<i64>,
    pub topic: Option<String>,
    pub is_default: bool,
    pub auto_created_for: Option<String>,
}

fn log_name(channel: &Channel) -> String {
    if rules::is_dm(&channel.channel_type) {
        "Direct message".to_owned()
    } else {
        channel.name.clone()
    }
}

pub fn create_channel(tx: &Tx, new: NewChannel) -> Result<Channel> {
    let creator: Option<String> = tx
        .query_row(
            "SELECT username FROM users WHERE id = ?1",
            [new.created_by],
            |x| x.get(0),
        )
        .optional()?;
    if creator.is_none() {
        return Err(Error::not_found("Creator not found"));
    }
    let now = tx.now();
    let name = new.name.trim().to_owned();
    let channel_type = if new.channel_type.trim().is_empty() {
        "public".to_owned()
    } else {
        new.channel_type.trim().to_owned()
    };
    tx.execute(
        "INSERT INTO chat_channels (name, description, topic, channel_type, created_by, project_id,
             is_archived, is_default, auto_created_for, direct_key, last_message_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, NULL, NULL, ?9, ?9)",
        params![
            name,
            new.description,
            new.topic,
            channel_type,
            new.created_by,
            new.project_id,
            new.is_default,
            new.auto_created_for,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
         VALUES (?1, ?2, 1, 1, 'all', 0, ?3)",
        params![id, new.created_by, now],
    )?;
    let mut added: BTreeSet<i64> = BTreeSet::new();
    for uid in new.member_ids {
        if uid == new.created_by || !added.insert(uid) {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
             VALUES (?1, ?2, 0, 1, 'all', 0, ?3)",
            params![id, uid, now],
        )?;
    }
    let channel = require_channel(tx, id)?;
    tx.log(Change::created("chat_channel", id, log_name(&channel)).after(&channel))?;
    emit_channel_updated(tx, &channel)?;
    Ok(channel)
}

#[derive(Default)]
pub struct ChannelEdit {
    pub name: Option<String>,
    pub description: Option<String>,
    pub topic: Option<String>,
}

pub fn update_channel(tx: &Tx, user: &User, channel_id: i64, edit: ChannelEdit) -> Result<Channel> {
    let old = require_channel(tx, channel_id)?;
    require_manage(tx, user, &old)?;
    tx.execute(
        "UPDATE chat_channels SET name = ?1, description = ?2, topic = ?3, updated_at = ?4 WHERE id = ?5",
        params![
            edit.name.map(|n| n.trim().to_owned()).unwrap_or_else(|| old.name.clone()),
            edit.description.or_else(|| old.description.clone()),
            edit.topic.or_else(|| old.topic.clone()),
            tx.now(),
            channel_id
        ],
    )?;
    let channel = require_channel(tx, channel_id)?;
    tx.log(
        Change::updated("chat_channel", channel_id, log_name(&channel))
            .before(&old)
            .after(&channel),
    )?;
    emit_channel_updated(tx, &channel)?;
    Ok(channel)
}

pub fn archive(tx: &Tx, user: &User, channel_id: i64, archived: bool) -> Result<Channel> {
    let old = require_channel(tx, channel_id)?;
    require_manage(tx, user, &old)?;
    tx.execute(
        "UPDATE chat_channels SET is_archived = ?1, updated_at = ?2 WHERE id = ?3",
        params![archived, tx.now(), channel_id],
    )?;
    let channel = require_channel(tx, channel_id)?;
    tx.log(
        Change::updated(
            "chat_channel",
            channel_id,
            format!(
                "{} ({})",
                log_name(&channel),
                if archived { "archived" } else { "open" }
            ),
        )
        .before(&old)
        .after(&channel),
    )?;
    emit_channel_updated(tx, &channel)?;
    Ok(channel)
}

pub fn join(tx: &Tx, user: &User, channel_id: i64) -> Result<Channel> {
    let channel = get_channel(tx, channel_id)?.ok_or_else(|| Error::not_found("Not found"))?;
    if channel.channel_type != "public" {
        return Err(forbid("Only public channels can be joined"));
    }
    if channel.is_archived {
        return Err(forbid("Channel is archived"));
    }
    if get_membership(tx, channel_id, user.id)?.is_none() {
        let now = tx.now();
        tx.execute(
            "INSERT INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
             VALUES (?1, ?2, 0, 1, 'all', 0, ?3)",
            params![channel_id, user.id, now],
        )?;
        tx.log(Change::created("chat_member", channel_id, &channel.name))?;
        emit_member_changed(tx, channel_id, "joined", user.id)?;
        emit_unread(tx, user.id)?;
    }
    get_channel(tx, channel_id)?.ok_or_else(|| Error::not_found("Channel not found"))
}

pub fn leave(tx: &Tx, user: &User, channel: &Channel) -> Result<()> {
    let membership =
        get_membership(tx, channel.id, user.id)?.ok_or_else(|| forbid("Not a member"))?;
    if rules::is_dm(&channel.channel_type) {
        return Err(forbid("Cannot leave a direct message"));
    }
    let admin_count: i64 = tx.query_row(
        "SELECT count(*) FROM chat_channel_members WHERE channel_id = ?1 AND is_admin = 1",
        [channel.id],
        |x| x.get(0),
    )?;
    if membership.is_admin && admin_count <= 1 {
        return Err(Error::conflict("Cannot leave as the only admin"));
    }
    tx.execute(
        "DELETE FROM chat_channel_members WHERE channel_id = ?1 AND user_id = ?2",
        params![channel.id, user.id],
    )?;
    tx.log(Change::new(
        "left",
        "chat_member",
        channel.id,
        &channel.name,
    ))?;
    emit_member_changed(tx, channel.id, "left", user.id)?;
    emit_unread(tx, user.id)?;
    Ok(())
}

pub fn add_members(tx: &Tx, actor: &User, channel_id: i64, user_ids: &[i64]) -> Result<Vec<i64>> {
    let channel = require_channel(tx, channel_id)?;
    require_manage(tx, actor, &channel)?;
    let now = tx.now();
    let mut added = Vec::new();
    for uid in user_ids {
        if is_member(tx, channel_id, *uid)? {
            continue;
        }
        tx.execute(
            "INSERT INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
             VALUES (?1, ?2, 0, 1, 'all', 0, ?3)",
            params![channel_id, uid, now],
        )?;
        added.push(*uid);
    }
    if !added.is_empty() {
        tx.log(Change::updated("chat_channel", channel_id, &channel.name))?;
        for uid in &added {
            emit_member_changed(tx, channel_id, "added", *uid)?;
            emit_unread(tx, *uid)?;
        }
    }
    Ok(added)
}

pub fn remove_member(tx: &Tx, actor: &User, channel_id: i64, user_id: i64) -> Result<()> {
    let channel = require_channel(tx, channel_id)?;
    require_manage(tx, actor, &channel)?;
    let membership = get_membership(tx, channel_id, user_id)?
        .ok_or_else(|| Error::not_found("User is not a member"))?;
    if membership.is_admin {
        let admins: i64 = tx.query_row(
            "SELECT count(*) FROM chat_channel_members WHERE channel_id = ?1 AND is_admin = 1",
            [channel_id],
            |x| x.get(0),
        )?;
        if admins <= 1 {
            return Err(Error::conflict("Cannot remove the only admin"));
        }
    }
    tx.execute(
        "DELETE FROM chat_channel_members WHERE channel_id = ?1 AND user_id = ?2",
        params![channel_id, user_id],
    )?;
    tx.log(Change::new(
        "removed",
        "chat_member",
        channel_id,
        &channel.name,
    ))?;
    emit_member_changed(tx, channel_id, "removed", user_id)?;
    emit_unread(tx, user_id)?;
    Ok(())
}

pub fn set_member_admin(
    tx: &Tx,
    actor: &User,
    channel_id: i64,
    user_id: i64,
    is_admin: bool,
) -> Result<()> {
    let channel = require_channel(tx, channel_id)?;
    require_manage(tx, actor, &channel)?;
    if get_membership(tx, channel_id, user_id)?.is_none() {
        return Err(Error::not_found("User is not a member"));
    }
    tx.execute(
        "UPDATE chat_channel_members SET is_admin = ?1 WHERE channel_id = ?2 AND user_id = ?3",
        params![is_admin, channel_id, user_id],
    )?;
    emit_member_changed(tx, channel_id, "admin_changed", user_id)?;
    Ok(())
}

pub fn set_notification_level(
    tx: &Tx,
    user: &User,
    channel_id: i64,
    level: &str,
) -> Result<Member> {
    if get_membership(tx, channel_id, user.id)?.is_none() {
        return Err(forbid("Not a member"));
    }
    let level = NotificationLevel::parse(if level.trim().is_empty() {
        "all"
    } else {
        level
    })?;
    tx.execute(
        "UPDATE chat_channel_members SET notification_level = ?1 WHERE channel_id = ?2 AND user_id = ?3",
        params![level.as_str(), channel_id, user.id],
    )?;
    get_membership(tx, channel_id, user.id)?.ok_or_else(|| Error::not_found("Not a member"))
}

pub fn set_starred(tx: &Tx, user: &User, channel_id: i64, starred: bool) -> Result<Member> {
    if get_membership(tx, channel_id, user.id)?.is_none() {
        return Err(forbid("Not a member"));
    }
    tx.execute(
        "UPDATE chat_channel_members SET is_starred = ?1 WHERE channel_id = ?2 AND user_id = ?3",
        params![starred, channel_id, user.id],
    )?;
    get_membership(tx, channel_id, user.id)?.ok_or_else(|| Error::not_found("Not a member"))
}

pub fn get_or_create_dm(tx: &Tx, user: &User, peer_id: i64) -> Result<Channel> {
    if peer_id == user.id {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_REQUEST,
            "validation_error",
            "Cannot DM yourself",
        ));
    }
    let active: Option<bool> = tx
        .query_row(
            "SELECT is_active FROM users WHERE id = ?1",
            [peer_id],
            |x| x.get(0),
        )
        .optional()?;
    if active != Some(true) {
        return Err(Error::not_found("User not found"));
    }
    let key = rules::direct_key_for(user.id, peer_id);
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM chat_channels WHERE direct_key = ?1 AND channel_type = 'direct'",
            [&key],
            |x| x.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        if !is_member(tx, id, user.id)? {
            tx.execute(
                "INSERT OR IGNORE INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
                 VALUES (?1, ?2, 0, 1, 'all', 0, ?3)",
                params![id, user.id, tx.now()],
            )?;
        }
        let channel = require_channel(tx, id)?;
        emit_channel_updated(tx, &channel)?;
        return Ok(channel);
    }
    // Fallback: direct channels with exactly these two members, as the old scan.
    let candidates: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT c.id FROM chat_channels c WHERE c.channel_type = 'direct' AND c.id IN (
                 SELECT channel_id FROM chat_channel_members WHERE user_id IN (?1, ?2)
                 GROUP BY channel_id HAVING count(*) = 2)
               ORDER BY c.id",
        )?;
        let rows = q.query_map(params![user.id, peer_id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for id in candidates {
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM chat_channel_members WHERE channel_id = ?1",
            [id],
            |x| x.get(0),
        )?;
        if count == 2 {
            tx.execute(
                "UPDATE chat_channels SET direct_key = ?1 WHERE id = ?2 AND direct_key IS NULL",
                params![key, id],
            )?;
            return require_channel(tx, id);
        }
    }
    let display = user_info(tx, peer_id)?
        .map(|u| u.display_name)
        .unwrap_or_else(|| "User".to_owned());
    let now = tx.now();
    tx.execute(
        "INSERT INTO chat_channels (name, description, topic, channel_type, created_by, project_id,
             is_archived, is_default, auto_created_for, direct_key, last_message_at, created_at, updated_at)
         VALUES (?1, NULL, NULL, 'direct', ?2, NULL, 0, 0, NULL, ?3, NULL, ?4, ?4)",
        params![format!("DM: {display}"), user.id, key, now],
    )?;
    let id = tx.last_insert_rowid();
    for uid in [user.id, peer_id] {
        tx.execute(
            "INSERT INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
             VALUES (?1, ?2, 0, 1, 'all', 0, ?3)",
            params![id, uid, now],
        )?;
    }
    let channel = require_channel(tx, id)?;
    tx.log(Change::created("chat_channel", id, "Direct message"))?;
    emit_channel_updated(tx, &channel)?;
    Ok(channel)
}

pub fn create_group_dm(
    tx: &Tx,
    user: &User,
    user_ids: &[i64],
    title: Option<String>,
) -> Result<Channel> {
    let mut ids: BTreeSet<i64> = user_ids.iter().copied().filter(|id| *id != 0).collect();
    ids.insert(user.id);
    if ids.len() < 3 {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_REQUEST,
            "validation_error",
            "Group DM requires at least 3 participants",
        ));
    }
    let ids: Vec<i64> = ids.into_iter().collect();
    let marks = vec!["?"; ids.len()].join(",");
    let mut values: Vec<twb_core::rusqlite::types::Value> =
        ids.iter().map(|id| (*id).into()).collect();
    values.push(1i64.into());
    let active_count: i64 = tx.query_row(
        &format!("SELECT count(*) FROM users WHERE id IN ({marks}) AND is_active = ?"),
        twb_core::rusqlite::params_from_iter(values),
        |x| x.get(0),
    )?;
    if active_count != ids.len() as i64 {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_REQUEST,
            "validation_error",
            "One or more users are invalid",
        ));
    }
    let name = title
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Group conversation".to_owned());
    let now = tx.now();
    tx.execute(
        "INSERT INTO chat_channels (name, description, topic, channel_type, created_by, project_id,
             is_archived, is_default, auto_created_for, direct_key, last_message_at, created_at, updated_at)
         VALUES (?1, NULL, NULL, 'group_dm', ?2, NULL, 0, 0, NULL, NULL, NULL, ?3, ?3)",
        params![name, user.id, now],
    )?;
    let id = tx.last_insert_rowid();
    for uid in &ids {
        tx.execute(
            "INSERT INTO chat_channel_members (channel_id, user_id, is_admin, notifications_enabled, notification_level, is_starred, joined_at)
             VALUES (?1, ?2, ?3, 1, 'all', 0, ?4)",
            params![id, uid, *uid == user.id, now],
        )?;
    }
    let channel = require_channel(tx, id)?;
    tx.log(Change::created("chat_channel", id, "Group conversation"))?;
    emit_channel_updated(tx, &channel)?;
    Ok(channel)
}

pub fn find_project_channel_id(r: &Reader, project_id: i64) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT id FROM chat_channels WHERE project_id = ?1 AND is_archived = 0 ORDER BY id ASC LIMIT 1",
        [project_id],
        |x| x.get(0),
    )
    .optional()?)
}

pub fn find_project_channel(r: &Reader, project_id: i64) -> Result<Option<Channel>> {
    match find_project_channel_id(r, project_id)? {
        Some(id) => get_channel(r, id),
        None => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------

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

const MESSAGE_SELECT: &str = "SELECT m.id, m.channel_id, m.user_id, m.message, m.message_type,
    m.attachment_url, m.attachment_filename, m.attachment_size, m.reply_to_id, m.thread_root_id,
    m.reply_count, m.last_reply_at, m.mentions, m.reactions, m.meta, m.is_edited, m.is_deleted,
    m.is_pinned, m.pinned_by, m.pinned_at, m.created_at, m.edited_at, m.deleted_at,
    u.username, u.full_name, u.avatar_filename
    FROM chat_messages m LEFT JOIN users u ON u.id = m.user_id";

fn read_message_row(x: &Row) -> twb_core::rusqlite::Result<MessageRow> {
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
}

fn get_message_row(r: &Reader, id: i64) -> Result<Option<MessageRow>> {
    Ok(r.query_row(
        &format!("{MESSAGE_SELECT} WHERE m.id = ?1"),
        [id],
        read_message_row,
    )
    .optional()?)
}

fn message_attachments(r: &Reader, message_id: i64, channel_id: i64) -> Result<Vec<Attachment>> {
    let mut q = r.prepare(
        "SELECT id, filename, size, mime_type, width, height FROM chat_attachments
         WHERE message_id = ?1 ORDER BY id ASC",
    )?;
    let rows = q.query_map([message_id], |x| {
        let id: i64 = x.get(0)?;
        let mime: Option<String> = x.get(3)?;
        let url = format!("/chat/channels/{channel_id}/attachments/{id}");
        Ok(Attachment {
            id: Some(id),
            filename: x.get(1)?,
            size: x.get(2)?,
            mime_type: mime.clone(),
            width: x.get(4)?,
            height: x.get(5)?,
            url: url.clone(),
            preview_url: mime
                .as_deref()
                .filter(|m| m.starts_with("image/"))
                .map(|_| format!("{url}/preview")),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn reaction_summary(
    r: &Reader,
    message_id: i64,
    legacy: Option<&Value>,
    viewer_id: i64,
) -> Result<BTreeMap<String, ReactionBucket>> {
    let mut q = r.prepare(
        "SELECT emoji, user_id FROM chat_message_reactions WHERE message_id = ?1 ORDER BY id",
    )?;
    let rows = q.query_map([message_id], |x| {
        Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
    })?;
    let mut summary: BTreeMap<String, ReactionBucket> = BTreeMap::new();
    let mut any = false;
    for row in rows {
        let (emoji, user_id) = row?;
        any = true;
        let bucket = summary.entry(emoji).or_insert_with(|| ReactionBucket {
            count: 0,
            user_ids: Vec::new(),
            me: false,
        });
        bucket.count += 1;
        bucket.user_ids.push(user_id);
        if user_id == viewer_id {
            bucket.me = true;
        }
    }
    if !any && let Some(Value::Object(map)) = legacy {
        for (emoji, ids) in map {
            let users: Vec<i64> = ids
                .as_array()
                .map(|list| list.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default();
            let me = users.contains(&viewer_id);
            summary.insert(
                emoji.clone(),
                ReactionBucket {
                    count: users.len() as i64,
                    user_ids: users,
                    me,
                },
            );
        }
    }
    Ok(summary)
}

fn serialize_message(r: &Reader, row: &MessageRow, viewer_id: i64) -> Result<Message> {
    let legacy_url = if row.attachment_url.is_some() && !row.is_deleted {
        Some(format!(
            "/chat/channels/{}/messages/{}/attachments/download",
            row.channel_id, row.id
        ))
    } else {
        None
    };
    let mut attachments = if row.is_deleted {
        Vec::new()
    } else {
        message_attachments(r, row.id, row.channel_id)?
    };
    if attachments.is_empty() && !row.is_deleted && row.attachment_url.is_some() {
        attachments.push(Attachment {
            id: None,
            filename: row.attachment_filename.clone(),
            size: row.attachment_size,
            mime_type: None,
            width: None,
            height: None,
            url: legacy_url.clone().unwrap_or_default(),
            preview_url: None,
        });
    }
    let reactions = reaction_summary(r, row.id, row.reactions.as_ref(), viewer_id)?;
    let message_html = if row.is_deleted {
        "<span class=\"chat-msg-deleted\">Message deleted</span>".to_owned()
    } else {
        render_message_html(&row.message)
    };
    Ok(Message {
        id: row.id,
        channel_id: row.channel_id,
        user_id: row.user_id,
        username: row.username.clone(),
        display_name: row
            .username
            .as_deref()
            .map(|u| display_name(u, row.full_name.as_deref())),
        avatar_url: avatar_url(row.avatar_filename.as_deref()),
        message: if row.is_deleted {
            String::new()
        } else {
            row.message.clone()
        },
        message_type: row.message_type.clone(),
        attachment_url: if row.is_deleted { None } else { legacy_url },
        attachment_filename: if row.is_deleted {
            None
        } else {
            row.attachment_filename.clone()
        },
        attachment_size: if row.is_deleted {
            None
        } else {
            row.attachment_size
        },
        attachments,
        reply_to_id: row.reply_to_id,
        thread_root_id: row.thread_root_id,
        reply_count: row.reply_count,
        last_reply_at: row.last_reply_at,
        mentions: mentions_vec(row.mentions.clone()),
        reactions,
        meta: if row.is_deleted {
            None
        } else {
            row.meta.clone()
        },
        is_edited: row.is_edited,
        is_deleted: row.is_deleted,
        is_pinned: row.is_pinned,
        pinned_by: row.pinned_by,
        pinned_at: row.pinned_at,
        created_at: row.created_at,
        edited_at: row.edited_at,
        deleted_at: row.deleted_at,
        message_html,
    })
}

pub fn serialize_message_id(r: &Reader, id: i64, viewer_id: i64) -> Result<Message> {
    let row = get_message_row(r, id)?.ok_or_else(|| Error::not_found("Message not found"))?;
    serialize_message(r, &row, viewer_id)
}

pub struct ListMessages {
    pub before_id: Option<i64>,
    pub after_id: Option<i64>,
    pub around_id: Option<i64>,
    pub thread_root_id: Option<i64>,
    pub limit: i64,
}

fn clamp_limit(limit: i64) -> i64 {
    if limit <= 0 { 50 } else { limit.clamp(1, 200) }
}

pub fn list_messages(
    r: &Reader,
    channel_id: i64,
    which: &ListMessages,
    viewer_id: i64,
) -> Result<Vec<Message>> {
    let limit = clamp_limit(which.limit);
    let rows: Vec<MessageRow>;
    if let Some(around_id) = which.around_id {
        let half = limit / 2;
        let mut older: Vec<MessageRow> = {
            let mut q = r.prepare(&format!(
                "{MESSAGE_SELECT} WHERE m.channel_id = ?1 AND m.is_deleted = 0 AND m.id <= ?2
                 ORDER BY m.id DESC LIMIT ?3"
            ))?;
            let list = q.query_map(params![channel_id, around_id, half + 1], read_message_row)?;
            list.collect::<twb_core::rusqlite::Result<_>>()?
        };
        let newer: Vec<MessageRow> = {
            let mut q = r.prepare(&format!(
                "{MESSAGE_SELECT} WHERE m.channel_id = ?1 AND m.is_deleted = 0 AND m.id > ?2
                 ORDER BY m.id ASC LIMIT ?3"
            ))?;
            let list = q.query_map(params![channel_id, around_id, half], read_message_row)?;
            list.collect::<twb_core::rusqlite::Result<_>>()?
        };
        older.reverse();
        older.extend(newer);
        rows = older;
    } else if let Some(after_id) = which.after_id {
        let sql = if which.thread_root_id.is_some() {
            format!(
                "{MESSAGE_SELECT} WHERE m.channel_id = ?1 AND m.id > ?2
                 AND (m.thread_root_id = ?3 OR m.id = ?3) ORDER BY m.id ASC LIMIT ?4"
            )
        } else {
            format!(
                "{MESSAGE_SELECT} WHERE m.channel_id = ?1 AND m.id > ?2 AND m.is_deleted = 0
                 ORDER BY m.id ASC LIMIT ?4"
            )
        };
        let mut q = r.prepare(&sql)?;
        let thread = which.thread_root_id.unwrap_or(0);
        let list = q.query_map(
            params![channel_id, after_id, thread, limit],
            read_message_row,
        )?;
        rows = list.collect::<twb_core::rusqlite::Result<_>>()?;
    } else {
        let thread = which.thread_root_id;
        let before = which.before_id;
        let sql = if thread.is_some() {
            format!(
                "{MESSAGE_SELECT} WHERE m.channel_id = ?1 AND (?2 IS NULL OR m.id < ?2)
                 AND (m.thread_root_id = ?3 OR m.id = ?3) ORDER BY m.id DESC LIMIT ?4"
            )
        } else {
            format!(
                "{MESSAGE_SELECT} WHERE m.channel_id = ?1 AND (?2 IS NULL OR m.id < ?2)
                 AND m.is_deleted = 0 ORDER BY m.id DESC LIMIT ?4"
            )
        };
        let mut q = r.prepare(&sql)?;
        let list = q.query_map(
            params![channel_id, before, thread.unwrap_or(0), limit],
            read_message_row,
        )?;
        let mut list: Vec<MessageRow> = list.collect::<twb_core::rusqlite::Result<_>>()?;
        list.reverse();
        rows = list;
    }
    rows.iter()
        .map(|row| serialize_message(r, row, viewer_id))
        .collect()
}

/// The old `TeamChatService.search`: messages the person may see that hold `q`. The `search`
/// area calls this (through its chat search doors) instead of reading the chat tables itself.
/// An admin may search a public or private channel that they are not a member of; every other
/// person only searches their own channels. One letter gives nothing.
pub fn search_messages(
    r: &Reader,
    user: &User,
    q: &str,
    channel_id: Option<i64>,
    from_user: Option<i64>,
    has_file: bool,
    limit: i64,
) -> Result<Vec<Message>> {
    let q = q.trim();
    if q.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let limit = clamp_limit(if limit <= 0 { 50 } else { limit });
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
        "{MESSAGE_SELECT} WHERE m.channel_id IN ({placeholders}) AND m.is_deleted = 0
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
    let rows: Vec<MessageRow> = stmt
        .query_map(params_from_iter(values), read_message_row)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    rows.iter()
        .map(|row| serialize_message(r, row, user.id))
        .collect()
}

pub fn list_pinned(r: &Reader, user: &User, channel_id: i64) -> Result<Vec<Message>> {
    let channel = require_channel(r, channel_id)?;
    require_view(r, user, &channel)?;
    let mut q = r.prepare(&format!(
        "{MESSAGE_SELECT} WHERE m.channel_id = ?1 AND m.is_pinned = 1 AND m.is_deleted = 0
         ORDER BY m.id DESC LIMIT 50"
    ))?;
    let rows = q
        .query_map([channel_id], read_message_row)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    rows.iter()
        .map(|row| serialize_message(r, row, user.id))
        .collect()
}

/// The old `_resolve_mentions`: `@channel`/`@here` or the active members named with `@name`.
pub fn resolve_mentions(
    r: &Reader,
    sender: &User,
    channel_id: i64,
    text: &str,
) -> Result<Vec<i64>> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let members = member_ids(r, channel_id)?;
    if rules::addresses_channel(text) {
        let mut out: Vec<i64> = members.into_iter().filter(|id| *id != sender.id).collect();
        out.sort_unstable();
        return Ok(out);
    }
    let handles = twb_notes::rules::extract_mention_usernames(text);
    if handles.is_empty() {
        return Ok(Vec::new());
    }
    let names: Vec<&str> = handles.iter().map(String::as_str).collect();
    let marks = vec!["?"; names.len()].join(",");
    let mut values: Vec<twb_core::rusqlite::types::Value> =
        names.iter().map(|n| (*n).to_owned().into()).collect();
    values.push(1i64.into());
    let mut q = r.prepare(&format!(
        "SELECT id FROM users WHERE lower(username) IN ({marks}) AND is_active = ?"
    ))?;
    let ids: Vec<i64> = q
        .query_map(twb_core::rusqlite::params_from_iter(values), |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let member_set: BTreeSet<i64> = members.into_iter().collect();
    let mut resolved: Vec<i64> = ids
        .into_iter()
        .filter(|id| *id != sender.id && member_set.contains(id))
        .collect();
    resolved.sort_unstable();
    resolved.dedup();
    Ok(resolved)
}

pub struct NewAttachment {
    pub storage_path: String,
    pub filename: String,
    pub size: Option<i64>,
    pub mime_type: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

pub struct NewMessage {
    pub message: String,
    pub message_type: String,
    pub reply_to_id: Option<i64>,
    pub thread_root_id: Option<i64>,
    pub attachment_url: Option<String>,
    pub attachment_filename: Option<String>,
    pub attachment_size: Option<i64>,
    pub attachments: Vec<NewAttachment>,
    pub meta: Option<Value>,
}

pub enum Posted {
    Message(Box<Message>),
    Ephemeral(Value),
}

fn check_message_ref(tx: &Tx, channel_id: i64, id: i64) -> Result<Option<i64>> {
    let row: Option<(i64, Option<i64>, bool)> = tx
        .query_row(
            "SELECT channel_id, thread_root_id, is_deleted FROM chat_messages WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    match row {
        Some((found_channel, root, false)) if found_channel == channel_id => Ok(root),
        _ => Err(Error::not_found("Message not found")),
    }
}

pub fn post_message(tx: &Tx, sender: &User, channel_id: i64, input: NewMessage) -> Result<Posted> {
    let channel = require_channel(tx, channel_id)?;
    require_post(tx, sender, &channel)?;
    let text = input.message.trim().to_owned();
    if text.starts_with('/')
        && let Some(reply) = handle_slash_command(tx, sender, &channel, &text)?
    {
        return Ok(reply);
    }
    let reply_to = input.reply_to_id;
    let thread_root = input.thread_root_id;
    if let Some(id) = reply_to {
        check_message_ref(tx, channel_id, id)?;
    }
    if let Some(id) = thread_root
        && check_message_ref(tx, channel_id, id)?.is_some()
    {
        return Err(Error::field(
            "thread_root_id",
            "A thread root must be a main message.",
        ));
    }
    let mut attachment_url = input.attachment_url;
    let mut attachment_filename = input.attachment_filename;
    let mut attachment_size = input.attachment_size;
    let mut message_type = if input.message_type.trim().is_empty() {
        "text".to_owned()
    } else {
        input.message_type
    };
    if !input.attachments.is_empty() && attachment_url.is_none() {
        let first = &input.attachments[0];
        attachment_url = Some(first.storage_path.clone());
        if attachment_filename.is_none() {
            attachment_filename = Some(first.filename.clone());
        }
        if attachment_size.is_none() {
            attachment_size = first.size;
        }
        if message_type == "text" {
            message_type = "file".to_owned();
        }
    }
    if text.is_empty() && attachment_url.is_none() && input.attachments.is_empty() {
        return Err(Error::invalid("Message cannot be empty"));
    }
    let body = if text.is_empty() {
        attachment_filename.clone().unwrap_or_default()
    } else {
        text.clone()
    };
    let mentions = resolve_mentions(tx, sender, channel_id, &text)?;
    let now = tx.now();
    let meta_text = match input.meta {
        Some(value) => Some(serde_json::to_string(&value)?),
        None => None,
    };
    tx.execute(
        "INSERT INTO chat_messages (channel_id, user_id, message, message_type, attachment_url,
             attachment_filename, attachment_size, reply_to_id, thread_root_id, reply_count,
             last_reply_at, mentions, reactions, meta, is_edited, is_deleted, deleted_at,
             edited_at, is_pinned, pinned_by, pinned_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, NULL, ?10, NULL, ?11, 0, 0, NULL,
             NULL, 0, NULL, NULL, ?12, ?12)",
        params![
            channel_id,
            sender.id,
            body,
            message_type,
            attachment_url,
            attachment_filename,
            attachment_size,
            reply_to,
            thread_root,
            if mentions.is_empty() {
                None
            } else {
                Some(serde_json::to_string(&mentions)?)
            },
            meta_text,
            now
        ],
    )?;
    let message_id = tx.last_insert_rowid();
    for att in &input.attachments {
        tx.execute(
            "INSERT INTO chat_attachments (message_id, storage_path, filename, size, mime_type, width, height, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                message_id,
                att.storage_path,
                if att.filename.trim().is_empty() { "file" } else { att.filename.trim() },
                att.size,
                att.mime_type,
                att.width,
                att.height,
                now
            ],
        )?;
    }
    tx.execute(
        "UPDATE chat_channels SET updated_at = ?1, last_message_at = ?1 WHERE id = ?2",
        params![now, channel_id],
    )?;
    if let Some(root_id) = thread_root {
        tx.execute(
            "UPDATE chat_messages SET reply_count = coalesce(reply_count, 0) + 1,
                 last_reply_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, root_id],
        )?;
    }
    let message = serialize_message_id(tx, message_id, sender.id)?;
    tx.log(
        Change::created("chat_message", message_id, "Chat message")
            .describe(format!("New message in chat channel {}", channel_id)),
    )?;
    emit_to_members(
        tx,
        channel_id,
        "chat.message.created",
        json!({"id": message_id, "channel_id": channel_id, "message": message}),
    )?;
    for uid in member_ids(tx, channel_id)? {
        if uid != sender.id {
            emit_unread(tx, uid)?;
        }
    }
    if !mentions.is_empty() {
        notify_mentions(tx, &channel, &text, sender, &mentions)?;
    }
    Ok(Posted::Message(Box::new(message)))
}

/// Who to tell by browser push about a mention: the channel name and the members whose
/// notification level lets a mention through (old `notify_mentions`).
pub fn mention_push_recipients(
    r: &Reader,
    channel_id: i64,
    sender_id: i64,
    mentions: &[i64],
) -> Result<(String, Vec<i64>)> {
    let channel = require_channel(r, channel_id)?;
    let now = r.now();
    let mut out = Vec::new();
    for uid in mentions {
        if *uid == sender_id {
            continue;
        }
        let Some(membership) = get_membership(r, channel_id, *uid)? else {
            continue;
        };
        let level = NotificationLevel::parse(&membership.notification_level)
            .unwrap_or(NotificationLevel::All);
        if rules::should_notify(level, membership.muted_until, now, true) {
            out.push(*uid);
        }
    }
    Ok((channel.name, out))
}

/// The old `notify_mentions`: tell each mentioned member, by the level of their membership.
fn notify_mentions(
    tx: &Tx,
    channel: &Channel,
    message_text: &str,
    sender: &User,
    mentions: &[i64],
) -> Result<()> {
    let _ = message_text;
    let title = "You were mentioned";
    let body = format!(
        "{} mentioned you in {}",
        sender.display_name(),
        channel.name
    );
    let now = tx.now();
    for uid in mentions {
        let Some(membership) = get_membership(tx, channel.id, *uid)? else {
            continue;
        };
        let level = NotificationLevel::parse(&membership.notification_level)
            .unwrap_or(NotificationLevel::All);
        if !rules::should_notify(level, membership.muted_until, now, true) {
            continue;
        }
        tx.event_for(
            "chat.mention",
            json!({
                "id": channel.id,
                "channel_id": channel.id,
                "channel_name": channel.name,
                "sender_id": sender.id,
                "title": title,
                "message": body,
            }),
            &Audience::new().user(*uid),
        )?;
    }
    Ok(())
}

pub fn edit_message(tx: &Tx, user: &User, message_id: i64, new_text: &str) -> Result<Message> {
    let row =
        get_message_row(tx, message_id)?.ok_or_else(|| Error::not_found("Message not found"))?;
    let channel = require_channel(tx, row.channel_id)?;
    require_view(tx, user, &channel)?;
    if row.is_deleted {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::GONE,
            "gone",
            "Message was deleted",
        ));
    }
    if row.user_id != user.id && !user.is_admin {
        return Err(forbid("Access denied"));
    }
    let text = new_text.trim().to_owned();
    let mentions = resolve_mentions(tx, user, row.channel_id, &text)?;
    let now = tx.now();
    tx.execute(
        "UPDATE chat_messages SET message = ?1, is_edited = 1, edited_at = ?2, updated_at = ?2,
             mentions = ?3 WHERE id = ?4",
        params![
            text,
            now,
            if mentions.is_empty() {
                None
            } else {
                Some(serde_json::to_string(&mentions)?)
            },
            message_id
        ],
    )?;
    let message = serialize_message_id(tx, message_id, user.id)?;
    tx.log(Change::updated("chat_message", message_id, "Chat message"))?;
    emit_to_members(
        tx,
        row.channel_id,
        "chat.message.updated",
        json!({"id": message_id, "channel_id": row.channel_id, "message": message}),
    )?;
    Ok(message)
}

pub fn delete_message(tx: &Tx, user: &User, message_id: i64) -> Result<()> {
    let row =
        get_message_row(tx, message_id)?.ok_or_else(|| Error::not_found("Message not found"))?;
    let channel = require_channel(tx, row.channel_id)?;
    require_view(tx, user, &channel)?;
    if row.user_id != user.id && !user.is_admin {
        return Err(forbid("Access denied"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE chat_messages SET is_deleted = 1, deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, message_id],
    )?;
    tx.log(Change::deleted("chat_message", message_id, "Chat message"))?;
    emit_to_members(
        tx,
        row.channel_id,
        "chat.message.deleted",
        json!({"id": message_id, "message_id": message_id, "channel_id": row.channel_id}),
    )?;
    Ok(())
}

pub fn toggle_reaction(
    tx: &Tx,
    user: &User,
    message_id: i64,
    emoji: &str,
) -> Result<BTreeMap<String, ReactionBucket>> {
    if emoji.trim().is_empty() {
        return Err(Error::invalid("Emoji required"));
    }
    let row =
        get_message_row(tx, message_id)?.ok_or_else(|| Error::not_found("Message not found"))?;
    if get_membership(tx, row.channel_id, user.id)?.is_none() {
        return Err(forbid("Access denied"));
    }
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM chat_message_reactions WHERE message_id = ?1 AND user_id = ?2 AND emoji = ?3",
            params![message_id, user.id, emoji],
            |x| x.get(0),
        )
        .optional()?;
    let added = existing.is_none();
    if let Some(id) = existing {
        tx.execute("DELETE FROM chat_message_reactions WHERE id = ?1", [id])?;
    } else {
        tx.execute(
            "INSERT INTO chat_message_reactions (message_id, user_id, emoji, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![message_id, user.id, emoji, tx.now()],
        )?;
    }
    let summary = reaction_summary(tx, message_id, None, user.id)?;
    let legacy: serde_json::Map<String, Value> = summary
        .iter()
        .map(|(emoji, bucket)| (emoji.clone(), json!(bucket.user_ids)))
        .collect();
    tx.execute(
        "UPDATE chat_messages SET reactions = ?1, updated_at = ?2 WHERE id = ?3",
        params![
            serde_json::to_string(&Value::Object(legacy))?,
            tx.now(),
            message_id
        ],
    )?;
    emit_to_members(
        tx,
        row.channel_id,
        "chat.message.reacted",
        json!({
            "id": message_id,
            "message_id": message_id,
            "channel_id": row.channel_id,
            "emoji": emoji,
            "reactions": summary,
            "added": added,
        }),
    )?;
    Ok(summary)
}

pub fn pin_message(tx: &Tx, user: &User, message_id: i64, pinned: bool) -> Result<Message> {
    let row =
        get_message_row(tx, message_id)?.ok_or_else(|| Error::not_found("Message not found"))?;
    let channel = require_channel(tx, row.channel_id)?;
    require_manage(tx, user, &channel)?;
    let now = tx.now();
    if pinned {
        tx.execute(
            "UPDATE chat_messages SET is_pinned = 1, pinned_by = ?1, pinned_at = ?2, updated_at = ?2 WHERE id = ?3",
            params![user.id, now, message_id],
        )?;
    } else {
        tx.execute(
            "UPDATE chat_messages SET is_pinned = 0, pinned_by = NULL, pinned_at = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, message_id],
        )?;
    }
    tx.log(Change::updated(
        "chat_message",
        message_id,
        if pinned {
            "Pinned message"
        } else {
            "Unpinned message"
        },
    ))?;
    let message = serialize_message_id(tx, message_id, user.id)?;
    emit_to_members(
        tx,
        row.channel_id,
        "chat.message.pinned",
        json!({"id": message_id, "channel_id": row.channel_id, "message": message, "pinned": pinned}),
    )?;
    Ok(message)
}

pub fn list_members(r: &Reader, user: &User, channel_id: i64) -> Result<Vec<MemberSummary>> {
    let channel = require_channel(r, channel_id)?;
    require_view(r, user, &channel)?;
    let now = r.now();
    let mut q = r.prepare(
        "SELECT cm.user_id, u.username, u.full_name, u.avatar_filename, cm.is_admin, cm.joined_at,
                cm.notification_level, cm.is_starred, u.last_seen_at, u.last_login
         FROM chat_channel_members cm JOIN users u ON u.id = cm.user_id
         WHERE cm.channel_id = ?1 ORDER BY cm.id",
    )?;
    let rows = q.query_map([channel_id], |x| {
        let username: String = x.get(1)?;
        let full_name: Option<String> = x.get(2)?;
        let avatar: Option<String> = x.get(3)?;
        let last_seen: Option<Instant> = x.get(8)?;
        let last_login: Option<Instant> = x.get(9)?;
        Ok(MemberSummary {
            user_id: x.get(0)?,
            display_name: display_name(&username, full_name.as_deref()),
            username,
            avatar_url: avatar_url(avatar.as_deref()),
            is_admin: x.get(4)?,
            joined_at: x.get(5)?,
            notification_level: x.get(6)?,
            is_starred: x.get(7)?,
            status: status_of(now, last_seen, last_login),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn channel_detail(r: &Reader, user: &User, channel_id: i64) -> Result<ChannelDetail> {
    let channel = require_channel(r, channel_id)?;
    require_view(r, user, &channel)?;
    let membership = get_membership(r, channel_id, user.id)?;
    let mut detail_channel = channel.clone();
    detail_channel.membership = membership;
    if channel.channel_type == "direct" {
        detail_channel.peer = dm_peer(r, channel_id, user.id)?;
    }
    let members = list_members(r, user, channel_id)?;
    let pinned = list_pinned(r, user, channel_id)?;
    Ok(ChannelDetail {
        channel: detail_channel,
        members,
        pinned,
    })
}

pub fn mark_read(tx: &Tx, user: &User, channel_id: i64, message_id: Option<i64>) -> Result<Member> {
    let channel = require_channel(tx, channel_id)?;
    require_view(tx, user, &channel)?;
    let membership =
        get_membership(tx, channel_id, user.id)?.ok_or_else(|| forbid("Access denied"))?;
    let message_id = match message_id {
        Some(id) => Some(id),
        None => tx
            .query_row(
                "SELECT id FROM chat_messages WHERE channel_id = ?1 AND thread_root_id IS NULL ORDER BY id DESC LIMIT 1",
                [channel_id],
                |x| x.get::<_, i64>(0),
            )
            .optional()?,
    };
    let Some(message_id) = message_id else {
        return Ok(membership);
    };
    let exists: Option<i64> = tx
        .query_row(
            "SELECT id FROM chat_messages WHERE id = ?1 AND channel_id = ?2",
            params![message_id, channel_id],
            |x| x.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(Error::not_found("Message not found"));
    }
    let current = membership.last_read_message_id.unwrap_or(0);
    // Nothing moved: no write and no live event (a screen that lists the messages again must not loop).
    if message_id <= current && membership.last_read_at.is_some() {
        return Ok(membership);
    }
    let now = tx.now();
    if message_id > current {
        tx.execute(
            "UPDATE chat_channel_members SET last_read_message_id = ?1, last_read_at = ?2
             WHERE channel_id = ?3 AND user_id = ?4",
            params![message_id, now, channel_id, user.id],
        )?;
    } else {
        tx.execute(
            "UPDATE chat_channel_members SET last_read_at = ?1 WHERE channel_id = ?2 AND user_id = ?3",
            params![now, channel_id, user.id],
        )?;
    }
    tx.event_for(
        "chat.read",
        json!({"id": channel_id, "channel_id": channel_id, "message_id": message_id}),
        &Audience::new().user(user.id),
    )?;
    emit_unread(tx, user.id)?;
    get_membership(tx, channel_id, user.id)?.ok_or_else(|| Error::not_found("Not a member"))
}

/// The API v1 way of reading: mark the newest and keep the legacy receipts, ignoring access errors.
pub fn mark_messages_read(
    tx: &Tx,
    channel_id: i64,
    user: &User,
    messages: &[Message],
) -> Result<()> {
    if messages.is_empty() {
        return Ok(());
    }
    if let Some(max_id) = messages
        .iter()
        .filter(|m| m.channel_id == channel_id)
        .map(|m| m.id)
        .max()
    {
        let _ = mark_read(tx, user, channel_id, Some(max_id));
    }
    let now = tx.now();
    for message in messages {
        tx.execute(
            "INSERT OR IGNORE INTO chat_read_receipts (message_id, user_id, read_at) VALUES (?1, ?2, ?3)",
            params![message.id, user.id, now],
        )?;
    }
    Ok(())
}

pub fn total_unread(r: &Reader, user: &User) -> Result<i64> {
    let mut q = r.prepare(
        "SELECT cm.channel_id FROM chat_channel_members cm JOIN chat_channels c ON c.id = cm.channel_id
         WHERE cm.user_id = ?1 AND c.is_archived = 0",
    )?;
    let ids: Vec<i64> = q
        .query_map([user.id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    let mut total = 0;
    for id in ids {
        if let Some(membership) = get_membership(r, id, user.id)? {
            let (unread, _) = unread_for(r, user.id, id, &membership)?;
            total += unread;
        }
    }
    Ok(total)
}

fn total_unread_for(r: &Reader, user_id: i64) -> Result<i64> {
    let mut q = r.prepare(
        "SELECT cm.channel_id FROM chat_channel_members cm JOIN chat_channels c ON c.id = cm.channel_id
         WHERE cm.user_id = ?1 AND c.is_archived = 0",
    )?;
    let ids: Vec<i64> = q
        .query_map([user_id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    let mut total = 0;
    for id in ids {
        if let Some(membership) = get_membership(r, id, user_id)? {
            let (unread, _) = unread_for(r, user_id, id, &membership)?;
            total += unread;
        }
    }
    Ok(total)
}

pub fn chat_users(
    r: &Reader,
    user: &User,
    channel_id: Option<i64>,
    q: Option<&str>,
) -> Result<Vec<UserHit>> {
    let now = r.now();
    let rows: Vec<UserHit> = if let Some(channel_id) = channel_id {
        let channel = require_channel(r, channel_id)?;
        require_view(r, user, &channel)?;
        let mut stmt = r.prepare(
            "SELECT u.id, u.username, u.full_name, u.avatar_filename, u.last_seen_at, u.last_login
             FROM chat_channel_members cm JOIN users u ON u.id = cm.user_id
             WHERE cm.channel_id = ?1 AND cm.user_id <> ?2 ORDER BY cm.id",
        )?;
        let list = stmt.query_map(params![channel_id, user.id], |x| Ok(read_user_hit(x, now)))?;
        list.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        let mut stmt = r.prepare(
            "SELECT id, username, full_name, avatar_filename, last_seen_at, last_login
             FROM users WHERE id <> ?1 AND is_active = 1 ORDER BY full_name, username",
        )?;
        let list = stmt.query_map([user.id], |x| Ok(read_user_hit(x, now)))?;
        list.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let needle = q.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
    Ok(match needle {
        Some(needle) => rows
            .into_iter()
            .filter(|u| {
                u.username.to_lowercase().contains(&needle)
                    || u.display_name.to_lowercase().contains(&needle)
            })
            .collect(),
        None => rows,
    })
}

fn read_user_hit(x: &Row, now: Instant) -> UserHit {
    let id: i64 = x.get(0).unwrap_or(0);
    let username: String = x.get(1).unwrap_or_default();
    let full_name: Option<String> = x.get(2).unwrap_or(None);
    let avatar: Option<String> = x.get(3).unwrap_or(None);
    let last_seen: Option<Instant> = x.get(4).unwrap_or(None);
    let last_login: Option<Instant> = x.get(5).unwrap_or(None);
    UserHit {
        id,
        display_name: display_name(&username, full_name.as_deref()),
        avatar_url: avatar_url(avatar.as_deref()),
        status: status_of(now, last_seen, last_login),
        username,
    }
}

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

pub struct AttachmentFile {
    pub storage_path: String,
    pub filename: String,
}

pub fn attachment_for_download(
    r: &Reader,
    user: &User,
    channel_id: i64,
    attachment_id: i64,
) -> Result<AttachmentFile> {
    let row = r
        .query_row(
            "SELECT a.storage_path, a.filename, m.channel_id FROM chat_attachments a
             JOIN chat_messages m ON m.id = a.message_id WHERE a.id = ?1",
            [attachment_id],
            |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((storage_path, filename, message_channel)) = row else {
        return Err(Error::not_found("Not found"));
    };
    if message_channel != channel_id {
        return Err(Error::invalid("Invalid attachment"));
    }
    let channel = require_channel(r, channel_id)?;
    require_view(r, user, &channel)?;
    Ok(AttachmentFile {
        storage_path,
        filename,
    })
}

pub fn legacy_attachment_for_download(
    r: &Reader,
    user: &User,
    channel_id: i64,
    message_id: i64,
) -> Result<AttachmentFile> {
    let row = get_message_row(r, message_id)?.ok_or_else(|| Error::not_found("Not found"))?;
    if row.channel_id != channel_id {
        return Err(Error::invalid("Invalid message"));
    }
    let channel = require_channel(r, channel_id)?;
    require_view(r, user, &channel)?;
    let Some(path) = row.attachment_url else {
        return Err(Error::not_found("No attachment found"));
    };
    Ok(AttachmentFile {
        storage_path: path,
        filename: row.attachment_filename.unwrap_or_else(|| "file".to_owned()),
    })
}

// ---------------------------------------------------------------------------
// Typing and presence
// ---------------------------------------------------------------------------

pub fn mark_typing(
    tx: &Tx,
    user: &User,
    channel_id: i64,
    thread_root_id: Option<i64>,
) -> Result<()> {
    let channel = require_channel(tx, channel_id)?;
    require_view(tx, user, &channel)?;
    let now = tx.now();
    let last: Option<Instant> = tx
        .query_row(
            "SELECT updated_at FROM chat_typing WHERE channel_id = ?1 AND user_id = ?2",
            params![channel_id, user.id],
            |x| x.get(0),
        )
        .optional()?;
    if let Some(last) = last
        && now.seconds_since(last) < 1
    {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO chat_typing (channel_id, user_id, thread_root_id, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(channel_id, user_id) DO UPDATE SET thread_root_id = excluded.thread_root_id, updated_at = excluded.updated_at",
        params![channel_id, user.id, thread_root_id, now],
    )?;
    for uid in member_ids(tx, channel_id)? {
        if uid == user.id {
            continue;
        }
        tx.event_for(
            "chat.typing",
            json!({
                "id": channel_id,
                "channel_id": channel_id,
                "user_id": user.id,
                "display_name": user.display_name(),
                "thread_root_id": thread_root_id,
            }),
            &Audience::new().user(uid),
        )?;
    }
    Ok(())
}

pub fn typing_users(r: &Reader, user: &User, channel_id: i64) -> Result<Vec<TypingUser>> {
    let channel = require_channel(r, channel_id)?;
    require_view(r, user, &channel)?;
    let since = r.now().add_seconds(-5);
    let mut q = r.prepare(
        "SELECT t.user_id, coalesce(nullif(trim(u.full_name), ''), u.username), t.thread_root_id
         FROM chat_typing t JOIN users u ON u.id = t.user_id
         WHERE t.channel_id = ?1 AND t.user_id <> ?2 AND t.updated_at >= ?3
         ORDER BY t.user_id",
    )?;
    let rows = q.query_map(params![channel_id, user.id, since], |x| {
        Ok(TypingUser {
            user_id: x.get(0)?,
            display_name: x.get(1)?,
            thread_root_id: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn heartbeat(tx: &Tx, user: &User) -> Result<()> {
    let now = tx.now();
    let before: Option<(Option<Instant>, Option<Instant>)> = tx
        .query_row(
            "SELECT last_seen_at, last_login FROM users WHERE id = ?1",
            [user.id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let _ = before.is_some();
    twb_users::store::touch_last_seen(tx, user.id, now)?;
    {
        let peers: Vec<i64> = {
            let mut q = tx.prepare(
                "SELECT DISTINCT other.user_id FROM chat_channel_members mine
                 JOIN chat_channel_members other ON other.channel_id = mine.channel_id AND other.user_id <> mine.user_id
                 WHERE mine.user_id = ?1",
            )?;
            let rows = q.query_map([user.id], |x| x.get(0))?;
            rows.collect::<twb_core::rusqlite::Result<_>>()?
        };
        for peer in peers {
            tx.event_for(
                "presence.update",
                json!({
                    "id": user.id,
                    "user_id": user.id,
                    "status": "online",
                    "display_name": user.display_name(),
                }),
                &Audience::new().user(peer),
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Slash commands
// ---------------------------------------------------------------------------

fn system_note(tx: &Tx, user: &User, channel: &Channel, text: String) -> Result<Posted> {
    let posted = post_message(
        tx,
        user,
        channel.id,
        NewMessage {
            message: text,
            message_type: "system".to_owned(),
            reply_to_id: None,
            thread_root_id: None,
            attachment_url: None,
            attachment_filename: None,
            attachment_size: None,
            attachments: Vec::new(),
            meta: None,
        },
    )?;
    match posted {
        Posted::Message(message) => Ok(Posted::Ephemeral(json!({"message": message}))),
        other => Ok(other),
    }
}

fn handle_slash_command(
    tx: &Tx,
    user: &User,
    channel: &Channel,
    text: &str,
) -> Result<Option<Posted>> {
    let Some((cmd, arg)) = rules::slash_command(text) else {
        return Ok(None);
    };
    match cmd.as_str() {
        "/tt" => {
            let reply = timer_reply(tx, user, &arg)?;
            let note = json!({"ephemeral": true, "text": reply, "channel_id": channel.id});
            tx.event_for(
                "chat.command",
                json!({"id": channel.id, "channel_id": channel.id, "ephemeral": true, "text": note["text"]}),
                &Audience::new().user(user.id),
            )?;
            Ok(Some(Posted::Ephemeral(note)))
        }
        "/topic" => {
            require_manage(tx, user, channel)?;
            update_channel(
                tx,
                user,
                channel.id,
                ChannelEdit {
                    topic: Some(arg.clone()),
                    ..ChannelEdit::default()
                },
            )?;
            let shown = if arg.is_empty() { "(cleared)" } else { &arg };
            Ok(Some(system_note(
                tx,
                user,
                channel,
                format!("Topic set to: {shown}"),
            )?))
        }
        "/mute" => {
            if get_membership(tx, channel.id, user.id)?.is_none() {
                return Err(forbid("Not a member"));
            }
            let hours = rules::mute_hours(&arg);
            let until = tx.now().add_seconds(hours.saturating_mul(3600));
            tx.execute(
                "UPDATE chat_channel_members SET muted_until = ?1 WHERE channel_id = ?2 AND user_id = ?3",
                params![until, channel.id, user.id],
            )?;
            Ok(Some(system_note(
                tx,
                user,
                channel,
                format!("Muted for {hours}h"),
            )?))
        }
        "/invite" => {
            require_manage(tx, user, channel)?;
            let mut handles = twb_notes::rules::extract_mention_usernames(&arg);
            if handles.is_empty() {
                let prefixed = format!("@{}", arg.replace('@', ""));
                handles = twb_notes::rules::extract_mention_usernames(&prefixed);
            }
            if handles.is_empty() {
                return Err(Error::invalid("Specify a user to invite"));
            }
            let names: Vec<&str> = handles.iter().map(String::as_str).collect();
            let marks = vec!["?"; names.len()].join(",");
            let mut values: Vec<twb_core::rusqlite::types::Value> =
                names.iter().map(|n| (*n).to_owned().into()).collect();
            values.push(1i64.into());
            let ids: Vec<i64> = {
                let mut q = tx.prepare(&format!(
                    "SELECT id FROM users WHERE lower(username) IN ({marks}) AND is_active = ?"
                ))?;
                let rows =
                    q.query_map(twb_core::rusqlite::params_from_iter(values), |x| x.get(0))?;
                rows.collect::<twb_core::rusqlite::Result<_>>()?
            };
            let added = add_members(tx, user, channel.id, &ids)?;
            Ok(Some(system_note(
                tx,
                user,
                channel,
                format!("Invited {} user(s)", added.len()),
            )?))
        }
        "/task" => {
            let mut parts = arg.splitn(2, char::is_whitespace);
            let sub = parts.next().unwrap_or("");
            let rest = parts.next().unwrap_or("").trim();
            if sub.eq_ignore_ascii_case("new")
                && !rest.is_empty()
                && let Some(project_id) = channel.project_id
            {
                let new = twb_tasks::store::NewTask {
                    name: rest.to_owned(),
                    project_id,
                    description: None,
                    priority: twb_tasks::rules::Priority::Medium,
                    status: None,
                    estimated_hours: None,
                    hourly_rate: None,
                    due_date: None,
                    assignee_ids: Vec::new(),
                    tags: None,
                    color: None,
                    milestone_id: None,
                    default_billable: twb_tasks::rules::DefaultBillable::Project,
                    custom_fields: None,
                    created_by: Some(user.id),
                };
                match twb_tasks::store::create_task(tx, user, new) {
                    Ok(task) => Ok(Some(system_note(
                        tx,
                        user,
                        channel,
                        format!("Task created: {}", task.name),
                    )?)),
                    Err(e) => Err(Error::new(
                        twb_core::axum::http::StatusCode::BAD_REQUEST,
                        "chat_error",
                        if e.message.is_empty() {
                            "Could not create task".to_owned()
                        } else {
                            e.message
                        },
                    )),
                }
            } else {
                Ok(None)
            }
        }
        _ => Ok(None),
    }
}

fn format_float_like(hours: Dec4) -> String {
    let text = hours.to_string();
    if text.contains('.') {
        text
    } else {
        format!("{text}.0")
    }
}

fn timer_reply(tx: &Tx, user: &User, text: &str) -> Result<String> {
    let (sub, arg) = rules::timer_command(text);
    match sub.as_str() {
        "start" => {
            if arg.is_empty() {
                return Ok("Usage: `start <project name or ID>`".to_owned());
            }
            let project: Option<(i64, String)> = {
                let by_id: Option<(i64, String)> = arg.parse::<i64>().ok().and_then(|id| {
                    tx.query_row("SELECT id, name FROM projects WHERE id = ?1", [id], |x| {
                        Ok((x.get(0)?, x.get(1)?))
                    })
                    .optional()
                    .ok()
                    .flatten()
                });
                match by_id {
                    Some(found) => Some(found),
                    None => tx
                        .query_row(
                            "SELECT id, name FROM projects WHERE twb_lower(name) LIKE ?1 ORDER BY id LIMIT 1",
                            [format!("%{}%", arg.to_lowercase())],
                            |x| Ok((x.get(0)?, x.get(1)?)),
                        )
                        .optional()?,
                }
            };
            let Some((project_id, name)) = project else {
                return Ok(format!("Project not found: `{arg}`"));
            };
            match twb_time::store::start_timer(
                tx,
                user,
                Some(project_id),
                None,
                None,
                None,
                None,
                None,
            ) {
                Ok(_) => Ok(format!("Timer started for *{name}*.")),
                Err(e) => Ok(format!("Could not start timer: {}", e.message)),
            }
        }
        "stop" => match twb_time::store::stop_timer(tx, user, None, None) {
            Ok(entry) => Ok(format!(
                "Timer stopped (duration {}).",
                entry.duration_formatted
            )),
            Err(e) => Ok(format!("Could not stop timer: {}", e.message)),
        },
        "status" => {
            let active = twb_time::store::active_timer(tx, user.id)?;
            match active {
                None => Ok("No active timer.".to_owned()),
                Some(entry) => {
                    let name = entry.project_name.clone().unwrap_or_else(|| "—".to_owned());
                    Ok(format!(
                        "Active timer on *{name}* (running {}).",
                        entry.duration_formatted
                    ))
                }
            }
        }
        "today" => {
            let today = tx.today_for(user)?;
            let (seconds, projects): (i64, i64) = tx.query_row(
                "SELECT coalesce(sum(duration_seconds), 0), count(DISTINCT project_id)
                 FROM time_entries WHERE user_id = ?1 AND work_date = ?2 AND end_time IS NOT NULL",
                params![user.id, today],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?;
            let hours = Dec4::hours_from_seconds(seconds)?.round_to(2)?;
            Ok(format!(
                "Today: *{}h* across *{projects}* project(s).",
                format_float_like(hours)
            ))
        }
        _ => Ok([
            "Available commands:",
            "• `start <project>` — start a timer",
            "• `stop` — stop the active timer",
            "• `status` — show the current timer",
            "• `today` — today's hours summary",
        ]
        .join("\n")),
    }
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

fn emit_to_members(tx: &Tx, channel_id: i64, event: &str, payload: Value) -> Result<()> {
    let mut ids: std::collections::BTreeSet<i64> =
        member_ids(tx, channel_id)?.into_iter().collect();
    // An admin may open a public or private channel without being a member; the old socket room let them listen.
    let channel_type: Option<String> = tx
        .query_row(
            "SELECT channel_type FROM chat_channels WHERE id = ?1",
            [channel_id],
            |x| x.get(0),
        )
        .optional()?;
    if matches!(channel_type.as_deref(), Some("public" | "private")) {
        let mut q = tx.prepare(
            "SELECT DISTINCT u.id FROM users u
             LEFT JOIN user_roles ur ON ur.user_id = u.id
             LEFT JOIN roles r ON r.id = ur.role_id
             WHERE u.is_active = 1 AND (u.role = 'admin' OR r.name IN ('admin', 'super_admin'))",
        )?;
        let admins = q.query_map([], |x| x.get::<_, i64>(0))?;
        for id in admins {
            ids.insert(id?);
        }
    }
    for uid in ids {
        tx.event_for(event, payload.clone(), &Audience::new().user(uid))?;
    }
    Ok(())
}

fn emit_channel_updated(tx: &Tx, channel: &Channel) -> Result<()> {
    emit_to_members(
        tx,
        channel.id,
        "chat.channel.updated",
        json!({"id": channel.id, "channel": channel}),
    )
}

fn emit_member_changed(tx: &Tx, channel_id: i64, action: &str, user_id: i64) -> Result<()> {
    emit_to_members(
        tx,
        channel_id,
        "chat.member.changed",
        json!({"id": channel_id, "channel_id": channel_id, "action": action, "user_id": user_id}),
    )
}

fn emit_unread(tx: &Tx, user_id: i64) -> Result<()> {
    let total = total_unread_for(tx, user_id)?;
    tx.event_for(
        "chat.unread",
        json!({"id": user_id, "total": total}),
        &Audience::new().user(user_id),
    )?;
    Ok(())
}

/// The channel of a message and its thread root, for the thread door.
pub fn message_location(r: &Reader, id: i64) -> Result<Option<(i64, Option<i64>)>> {
    Ok(r.query_row(
        "SELECT channel_id, thread_root_id FROM chat_messages WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )
    .optional()?)
}
