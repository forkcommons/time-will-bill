//! The doors of team chat: the old session doors `/api/chat/...` and the API v1 doors
//! `/api/v1/team-chat/...`, the attachment doors under `/chat/...`, and the AI helper chat.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::{FromRequest, Request};
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Error, Json, Path, Query, Result, Upload};

use crate::ai;
use crate::rules;
use crate::store::{self, ChannelEdit, ListMessages, NewAttachment, NewMessage, Posted};

/// A JSON body that may be empty, as the old `request.get_json(silent=True) or {}`.
pub struct Body<T>(pub T);

impl<T, S> FromRequest<S> for Body<T>
where
    T: DeserializeOwned + Default,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request(req: Request, _state: &S) -> Result<Self> {
        let bytes = to_bytes(req.into_body(), 20 * 1024 * 1024)
            .await
            .map_err(|_| Error::invalid("The body could not be read."))?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(Body(T::default()));
        }
        let value = serde_json::from_slice(&bytes)
            .map_err(|_| Error::invalid("The body is not valid JSON."))?;
        Ok(Body(value))
    }
}

fn parse_opt_int(raw: Option<String>) -> Option<i64> {
    raw.and_then(|s| s.trim().parse::<i64>().ok())
}

fn parse_size(value: Option<&Value>) -> Result<Option<i64>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .filter(|v| *v >= 0)
            .map(Some)
            .ok_or_else(invalid_size),
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|v| *v >= 0)
            .map(Some)
            .ok_or_else(invalid_size),
        _ => Err(invalid_size()),
    }
}

fn invalid_size() -> Error {
    Error::field("attachment_size", "Must be a non-negative integer")
}

fn forbidden(message: &'static str) -> Error {
    Error::new(StatusCode::FORBIDDEN, "forbidden", message)
}

// ---------------------------------------------------------------------------
// Channels
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct BrowseQuery {
    q: Option<String>,
}

pub async fn list_channels(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let channels = c
        .read(move |r| store::list_sidebar(r, &user, false))
        .await?;
    Ok(Json(json!({ "channels": channels })))
}

pub async fn browse_channels(c: Ctx, Query(q): Query<BrowseQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let query = q.q;
    let channels = c
        .read(move |r| store::browse_public_channels(r, &user, query.as_deref()))
        .await?;
    Ok(Json(json!({ "channels": channels })))
}

#[derive(Deserialize, Default)]
pub struct CreateChannelInput {
    name: Option<String>,
    description: Option<String>,
    channel_type: Option<String>,
    is_private: Option<bool>,
    project_id: Option<i64>,
    member_ids: Option<Vec<i64>>,
    topic: Option<String>,
}

pub async fn create_channel(
    c: Ctx,
    Body(input): Body<CreateChannelInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let name = input.name.unwrap_or_default().trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "Channel name is required"));
    }
    let channel_type = input.channel_type.unwrap_or_else(|| {
        if input.is_private.unwrap_or(false) {
            "private".to_owned()
        } else {
            "public".to_owned()
        }
    });
    let channel = c
        .write(move |tx| {
            store::create_channel(
                tx,
                store::NewChannel {
                    name,
                    created_by: user.id,
                    description: input.description.filter(|d| !d.is_empty()),
                    channel_type,
                    project_id: input.project_id,
                    member_ids: input.member_ids.unwrap_or_default(),
                    topic: input.topic,
                    is_default: false,
                    auto_created_for: None,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "success": true, "channel": channel })),
    ))
}

pub async fn create_channel_v1(
    c: Ctx,
    Body(input): Body<CreateChannelInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let name = input.name.unwrap_or_default().trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "Required"));
    }
    let channel_type = input
        .channel_type
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "public".to_owned());
    let channel = c
        .write(move |tx| {
            store::create_channel(
                tx,
                store::NewChannel {
                    name,
                    created_by: user.id,
                    description: input.description.filter(|d| !d.is_empty()),
                    channel_type,
                    project_id: input.project_id,
                    member_ids: input.member_ids.unwrap_or_default(),
                    topic: input.topic,
                    is_default: false,
                    auto_created_for: None,
                },
            )
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "channel": channel }))))
}

pub async fn get_channel(c: Ctx, Path(channel_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let detail = c
        .read(move |r| store::channel_detail(r, &user, channel_id))
        .await?;
    Ok(Json(json!({
        "channel": detail.channel,
        "members": detail.members,
        "pinned": detail.pinned,
    })))
}

#[derive(Deserialize, Default)]
pub struct ChannelChange {
    name: Option<String>,
    description: Option<String>,
    topic: Option<String>,
}

pub async fn update_channel(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(change): Body<ChannelChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let channel = c
        .write(move |tx| {
            let channel = store::require_channel(tx, channel_id)?;
            store::require_view(tx, &user, &channel)?;
            store::update_channel(
                tx,
                &user,
                channel_id,
                ChannelEdit {
                    name: change.name,
                    description: change.description,
                    topic: change.topic,
                },
            )
        })
        .await?;
    Ok(Json(json!({ "success": true, "channel": channel })))
}

pub async fn join_channel(c: Ctx, Path(channel_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let channel = c
        .write(move |tx| store::join(tx, &user, channel_id))
        .await?;
    Ok(Json(json!({ "success": true, "channel": channel })))
}

pub async fn leave_channel(c: Ctx, Path(channel_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let channel = store::require_view_id(tx, &user, channel_id)?;
        store::leave(tx, &user, &channel)
    })
    .await?;
    Ok(Json(json!({ "success": true })))
}

#[derive(Deserialize, Default)]
pub struct ArchiveInput {
    archived: Option<bool>,
}

pub async fn archive_channel(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<ArchiveInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let archived = input.archived.unwrap_or(true);
    let channel = c
        .write(move |tx| {
            let channel = store::require_view_id(tx, &user, channel_id)?;
            let _ = channel;
            store::archive(tx, &user, channel_id, archived)
        })
        .await?;
    Ok(Json(json!({ "success": true, "channel": channel })))
}

#[derive(Deserialize, Default)]
pub struct ReadInput {
    message_id: Option<Value>,
}

pub async fn mark_read(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<ReadInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let message_id = match input.message_id {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    let (membership, total) = c
        .write(move |tx| {
            let _ = store::require_view_id(tx, &user, channel_id)?;
            let membership = store::mark_read(tx, &user, channel_id, message_id)?;
            let total = store::total_unread(tx, &user)?;
            Ok((membership, total))
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "membership": membership,
        "unread_total": total,
    })))
}

#[derive(Deserialize, Default)]
pub struct StarInput {
    starred: Option<bool>,
}

pub async fn star_channel(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<StarInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let starred = input.starred.unwrap_or(true);
    let membership = c
        .write(move |tx| {
            let _ = store::require_view_id(tx, &user, channel_id)?;
            store::set_starred(tx, &user, channel_id, starred)
        })
        .await?;
    Ok(Json(json!({ "success": true, "membership": membership })))
}

#[derive(Deserialize, Default)]
pub struct NotificationInput {
    level: Option<String>,
}

pub async fn channel_notifications(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<NotificationInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let level = input.level.unwrap_or_else(|| "all".to_owned());
    let membership = c
        .write(move |tx| {
            let _ = store::require_view_id(tx, &user, channel_id)?;
            store::set_notification_level(tx, &user, channel_id, &level)
        })
        .await?;
    Ok(Json(json!({ "success": true, "membership": membership })))
}

pub async fn list_members(c: Ctx, Path(channel_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let members = c
        .read(move |r| store::list_members(r, &user, channel_id))
        .await?;
    Ok(Json(json!({ "members": members })))
}

pub async fn list_members_v1(c: Ctx, Path(channel_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let members = c
        .read(move |r| {
            let channel = store::require_channel(r, channel_id)?;
            if !store::can_view(r, &user, &channel)? {
                return Err(forbidden("Access denied"));
            }
            store::list_members(r, &user, channel_id)
        })
        .await?;
    Ok(Json(json!({ "members": members })))
}

#[derive(Deserialize, Default)]
pub struct AddMembersInput {
    user_ids: Option<Vec<i64>>,
    member_ids: Option<Vec<i64>>,
}

pub async fn add_members(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<AddMembersInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let ids = input.user_ids.or(input.member_ids).unwrap_or_default();
    let members = c
        .write(move |tx| {
            let _ = store::require_view_id(tx, &user, channel_id)?;
            store::add_members(tx, &user, channel_id, &ids)?;
            store::list_members(tx, &user, channel_id)
        })
        .await?;
    Ok(Json(json!({ "success": true, "members": members })))
}

pub async fn remove_member(
    c: Ctx,
    Path((channel_id, user_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let _ = store::require_view_id(tx, &user, channel_id)?;
        store::remove_member(tx, &user, channel_id, user_id)
    })
    .await?;
    Ok(Json(json!({ "success": true })))
}

// ---------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct MessagesQuery {
    before_id: Option<String>,
    after_id: Option<String>,
    around_id: Option<String>,
    thread_root_id: Option<String>,
    limit: Option<String>,
}

pub async fn list_messages(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Query(q): Query<MessagesQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let which = ListMessages {
        before_id: parse_opt_int(q.before_id),
        after_id: parse_opt_int(q.after_id),
        around_id: parse_opt_int(q.around_id),
        thread_root_id: parse_opt_int(q.thread_root_id),
        limit: parse_opt_int(q.limit).unwrap_or(50),
    };
    let messages = c
        .write(move |tx| {
            let _ = store::require_view_id(tx, &user, channel_id)?;
            let messages = store::list_messages(tx, channel_id, &which, user.id)?;
            if which.after_id.is_none()
                && which.thread_root_id.is_none()
                && let Some(last) = messages.last()
            {
                let _ = store::mark_read(tx, &user, channel_id, Some(last.id));
            }
            Ok(messages)
        })
        .await?;
    Ok(Json(json!({ "messages": messages })))
}

pub async fn list_messages_v1(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Query(q): Query<MessagesQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let which = ListMessages {
        before_id: parse_opt_int(q.before_id),
        after_id: parse_opt_int(q.after_id),
        around_id: None,
        thread_root_id: parse_opt_int(q.thread_root_id),
        limit: parse_opt_int(q.limit).unwrap_or(50),
    };
    let messages = c
        .write(move |tx| {
            let channel = store::require_channel(tx, channel_id)?;
            if !store::can_view(tx, &user, &channel)? {
                return Err(forbidden("Access denied"));
            }
            let messages = store::list_messages(tx, channel_id, &which, user.id)?;
            store::mark_messages_read(tx, channel_id, &user, &messages)?;
            Ok(messages)
        })
        .await?;
    Ok(Json(json!({ "messages": messages })))
}

#[derive(Deserialize, Default)]
pub struct AttachmentInput {
    url: Option<String>,
    storage_path: Option<String>,
    filename: Option<String>,
    size: Option<i64>,
    mime_type: Option<String>,
    width: Option<i64>,
    height: Option<i64>,
}

#[derive(Deserialize, Default)]
pub struct PostMessageInput {
    message: Option<String>,
    content: Option<String>,
    attachment_url: Option<String>,
    attachment_filename: Option<String>,
    attachment_size: Option<Value>,
    attachments: Option<Vec<AttachmentInput>>,
    message_type: Option<String>,
    reply_to_id: Option<i64>,
    thread_root_id: Option<i64>,
    meta: Option<Value>,
}

fn clean_attachment_url(raw: Option<String>) -> Result<Option<String>> {
    match raw {
        None => Ok(None),
        Some(text) if text.trim().is_empty() => Ok(None),
        Some(text) => match twb_notes::rules::sanitize_attachment_url(Some(text.trim())) {
            Some(path) => Ok(Some(path)),
            None => Err(Error::invalid("Invalid attachment path")),
        },
    }
}

fn build_new_message(input: PostMessageInput, v1: bool) -> Result<NewMessage> {
    let text = if v1 {
        input.message
    } else {
        input.message.or(input.content)
    }
    .unwrap_or_default()
    .trim()
    .to_owned();
    let attachment_url = clean_attachment_url(input.attachment_url)?;
    let attachment_size = parse_size(input.attachment_size.as_ref())?;
    let mut attachments = Vec::new();
    for item in input.attachments.unwrap_or_default() {
        let raw = item.storage_path.or(item.url);
        let Some(raw) = raw else { continue };
        let Some(path) = twb_notes::rules::sanitize_attachment_url(Some(raw.trim())) else {
            continue;
        };
        attachments.push(NewAttachment {
            storage_path: path,
            filename: item.filename.unwrap_or_else(|| "file".to_owned()),
            size: item.size,
            mime_type: item.mime_type,
            width: item.width,
            height: item.height,
        });
    }
    if !v1 {
        if text.is_empty() && attachment_url.is_none() && attachments.is_empty() {
            return Err(Error::invalid("Message cannot be empty"));
        }
    } else if text.is_empty() && attachment_url.is_none() {
        return Err(Error::field("message", "Message cannot be empty"));
    }
    let message_type = input
        .message_type
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| {
            if attachment_url.is_some() || !attachments.is_empty() {
                "file".to_owned()
            } else {
                "text".to_owned()
            }
        });
    Ok(NewMessage {
        message: text,
        message_type,
        reply_to_id: input.reply_to_id,
        thread_root_id: input.thread_root_id,
        attachment_url,
        attachment_filename: input.attachment_filename,
        attachment_size,
        attachments,
        meta: input.meta,
    })
}

/// Browser push to the people named in a chat message (old `notify_mentions`; best-effort).
async fn notify_mention_push(c: &Ctx, channel_id: i64, sender_name: &str, mentions: &[i64]) {
    if mentions.is_empty() {
        return;
    }
    let sender_id = match c.user() {
        Ok(user) => user.id,
        Err(_) => return,
    };
    let mentions = mentions.to_vec();
    let recipients = match c
        .read(move |r| store::mention_push_recipients(r, channel_id, sender_id, &mentions))
        .await
    {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!("chat mention recipients failed: {error}");
            return;
        }
    };
    let (channel_name, users) = recipients;
    if users.is_empty() {
        return;
    }
    let payload = json!({
        "kind": "mention",
        "title": "You were mentioned",
        "message": format!("{sender_name} mentioned you in {channel_name}"),
        "type": "info",
        "action": {"url": format!("/chat/channels/{channel_id}"), "label": "Open Team Chat"},
    });
    for uid in users {
        if let Err(error) = twb_core::push::send_to_user(&c.app, uid, &payload).await {
            tracing::warn!("chat mention push for user {uid} failed: {error}");
        }
    }
}

pub async fn post_message(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<PostMessageInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let new = build_new_message(input, false)?;
    let sender_name = user.display_name().to_owned();
    let posted = c
        .write(move |tx| store::post_message(tx, &user, channel_id, new))
        .await?;
    if let Posted::Message(message) = &posted {
        notify_mention_push(&c, channel_id, &sender_name, &message.mentions).await;
    }
    Ok(match posted {
        Posted::Message(message) => (
            StatusCode::CREATED,
            Json(json!({ "success": true, "message": message })),
        ),
        Posted::Ephemeral(note) => (
            StatusCode::OK,
            Json(json!({ "success": true, "ephemeral": true, "message": note })),
        ),
    })
}

pub async fn post_message_v1(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<PostMessageInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    if let Some(raw) = input
        .attachment_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && twb_notes::rules::sanitize_attachment_url(Some(raw)).is_none()
    {
        return Err(Error::field(
            "attachment_url",
            "Invalid or unsafe attachment path",
        ));
    }
    let new = build_new_message(input, true)?;
    let sender_name = user.display_name().to_owned();
    let posted = c
        .write(move |tx| {
            let channel = store::require_channel(tx, channel_id)?;
            if !store::can_view(tx, &user, &channel)? {
                return Err(forbidden("Access denied"));
            }
            if !store::can_post(tx, &user, &channel)? {
                return Err(forbidden("Cannot post to this channel"));
            }
            store::post_message(tx, &user, channel_id, new)
        })
        .await?;
    if let Posted::Message(message) = &posted {
        notify_mention_push(&c, channel_id, &sender_name, &message.mentions).await;
    }
    Ok(match posted {
        Posted::Message(message) => (StatusCode::CREATED, Json(json!({ "message": message }))),
        Posted::Ephemeral(note) => (
            StatusCode::OK,
            Json(json!({ "ephemeral": true, "message": note })),
        ),
    })
}

pub async fn message_thread(c: Ctx, Path(message_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let Some((channel_id, thread_root)) = store::message_location(r, message_id)? else {
                return Err(Error::not_found("Not found"));
            };
            let _ = store::require_view_id(r, &user, channel_id)?;
            let root_id = thread_root.unwrap_or(message_id);
            let messages = store::list_messages(
                r,
                channel_id,
                &ListMessages {
                    before_id: None,
                    after_id: None,
                    around_id: None,
                    thread_root_id: Some(root_id),
                    limit: 200,
                },
                user.id,
            )?;
            Ok(json!({ "thread_root_id": root_id, "messages": messages }))
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Deserialize, Default)]
pub struct EditInput {
    message: Option<String>,
    content: Option<String>,
}

pub async fn edit_message(
    c: Ctx,
    Path(message_id): Path<i64>,
    Body(input): Body<EditInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let text = input.message.or(input.content).unwrap_or_default();
    let message = c
        .write(move |tx| {
            let Some((channel_id, _)) = store::message_location(tx, message_id)? else {
                return Err(Error::not_found("Not found"));
            };
            let _ = store::require_view_id(tx, &user, channel_id)?;
            store::edit_message(tx, &user, message_id, &text)
        })
        .await?;
    Ok(Json(json!({ "success": true, "message": message })))
}

pub async fn edit_message_v1(
    c: Ctx,
    Path(message_id): Path<i64>,
    Body(input): Body<EditInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let text = input.message.or(input.content).unwrap_or_default();
    let message = c
        .write(move |tx| {
            let Some((channel_id, _)) = store::message_location(tx, message_id)? else {
                return Err(Error::not_found("Message not found"));
            };
            let channel = store::require_channel(tx, channel_id)?;
            if !store::can_view(tx, &user, &channel)? {
                return Err(forbidden("Access denied"));
            }
            store::edit_message(tx, &user, message_id, &text)
        })
        .await?;
    Ok(Json(json!({ "message": message })))
}

pub async fn delete_message(c: Ctx, Path(message_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let Some((channel_id, _)) = store::message_location(tx, message_id)? else {
            return Err(Error::not_found("Not found"));
        };
        let _ = store::require_view_id(tx, &user, channel_id)?;
        store::delete_message(tx, &user, message_id)
    })
    .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn delete_message_v1(c: Ctx, Path(message_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let Some((channel_id, _)) = store::message_location(tx, message_id)? else {
            return Err(Error::not_found("Message not found"));
        };
        let channel = store::require_channel(tx, channel_id)?;
        if !store::can_view(tx, &user, &channel)? {
            return Err(forbidden("Access denied"));
        }
        store::delete_message(tx, &user, message_id)
    })
    .await?;
    Ok(Json(json!({ "success": true })))
}

#[derive(Deserialize, Default)]
pub struct ReactInput {
    emoji: Option<String>,
}

pub async fn react_message(
    c: Ctx,
    Path(message_id): Path<i64>,
    Body(input): Body<ReactInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let emoji = input.emoji.unwrap_or_default();
    let reactions = c
        .write(move |tx| {
            let Some((channel_id, _)) = store::message_location(tx, message_id)? else {
                return Err(Error::not_found("Not found"));
            };
            let _ = store::require_view_id(tx, &user, channel_id)?;
            store::toggle_reaction(tx, &user, message_id, &emoji)
        })
        .await?;
    Ok(Json(json!({ "success": true, "reactions": reactions })))
}

pub async fn react_message_v1(
    c: Ctx,
    Path(message_id): Path<i64>,
    Body(input): Body<ReactInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let emoji = input.emoji.unwrap_or_default();
    let reactions = c
        .write(move |tx| {
            let Some((channel_id, _)) = store::message_location(tx, message_id)? else {
                return Err(Error::not_found("Message not found"));
            };
            let channel = store::require_channel(tx, channel_id)?;
            if !store::can_view(tx, &user, &channel)? {
                return Err(forbidden("Access denied"));
            }
            store::toggle_reaction(tx, &user, message_id, &emoji)
        })
        .await?;
    Ok(Json(json!({ "success": true, "reactions": reactions })))
}

#[derive(Deserialize, Default)]
pub struct PinInput {
    pinned: Option<bool>,
}

pub async fn pin_message(
    c: Ctx,
    Path(message_id): Path<i64>,
    Body(input): Body<PinInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let pinned = input.pinned.unwrap_or(true);
    let message = c
        .write(move |tx| {
            let Some((channel_id, _)) = store::message_location(tx, message_id)? else {
                return Err(Error::not_found("Not found"));
            };
            let _ = store::require_view_id(tx, &user, channel_id)?;
            store::pin_message(tx, &user, message_id, pinned)
        })
        .await?;
    Ok(Json(json!({ "success": true, "message": message })))
}

// ---------------------------------------------------------------------------
// Search, unread, users, direct messages
// ---------------------------------------------------------------------------

pub async fn unread_total(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let total = c.read(move |r| store::total_unread(r, &user)).await?;
    Ok(Json(json!({ "total": total })))
}

#[derive(Deserialize)]
pub struct UsersQuery {
    channel_id: Option<String>,
    q: Option<String>,
}

pub async fn chat_users(c: Ctx, Query(q): Query<UsersQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let channel_id = parse_opt_int(q.channel_id);
    let users = c
        .read(move |r| store::chat_users(r, &user, channel_id, q.q.as_deref()))
        .await?;
    Ok(Json(json!({ "users": users })))
}

pub async fn create_direct_message(c: Ctx, Path(user_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let channel = c
        .write(move |tx| store::get_or_create_dm(tx, &user, user_id))
        .await?;
    Ok(Json(json!({
        "success": true,
        "channel_id": channel.id,
        "channel": channel,
    })))
}

#[derive(Deserialize, Default)]
pub struct GroupDmInput {
    user_ids: Option<Vec<i64>>,
    member_ids: Option<Vec<i64>>,
    name: Option<String>,
}

pub async fn create_group_dm(
    c: Ctx,
    Body(input): Body<GroupDmInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let ids = input.user_ids.or(input.member_ids).unwrap_or_default();
    let name = input.name;
    let channel = c
        .write(move |tx| store::create_group_dm(tx, &user, &ids, name))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "channel_id": channel.id,
            "channel": channel,
        })),
    ))
}

// ---------------------------------------------------------------------------
// Read state in the v1 doors
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
pub struct V1ReadInput {
    message_id: Option<Value>,
}

pub async fn mark_read_v1(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<V1ReadInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let message_id = match input.message_id {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    let membership = c
        .write(move |tx| {
            let channel = store::require_channel(tx, channel_id)?;
            if !store::can_view(tx, &user, &channel)? {
                return Err(forbidden("Access denied"));
            }
            store::mark_read(tx, &user, channel_id, message_id)
        })
        .await?;
    Ok(Json(json!({ "success": true, "membership": membership })))
}

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

async fn save_uploads(
    c: &Ctx,
    channel_id: i64,
    upload: Upload,
    only_first: bool,
) -> Result<Vec<Value>> {
    let user = c.user()?;
    let checker = user.clone();
    c.read(move |r| {
        let channel = store::require_channel(r, channel_id)?;
        store::require_post(r, &checker, &channel)
    })
    .await?;
    let mut files: Vec<_> = upload
        .files
        .into_iter()
        .filter(|f| f.field == "files" || f.field == "file")
        .collect();
    if files.is_empty() {
        return Err(Error::invalid("No file provided"));
    }
    if only_first {
        files.truncate(1);
    }
    let mut uploaded = Vec::new();
    for file in files {
        if file.name.trim().is_empty() {
            continue;
        }
        let stored = c
            .app
            .files()
            .save(
                "chat_attachments",
                &file.name,
                &file.bytes,
                rules::CHAT_FILES,
            )
            .await?;
        let stored_path = format!("uploads/{}", stored.path);
        uploaded.push(json!({
            "url": stored_path,
            "storage_path": stored_path,
            "filename": stored.name,
            "size": stored.size,
            "mime_type": stored.mime,
        }));
    }
    Ok(uploaded)
}

pub async fn upload_attachments(
    c: Ctx,
    Path(channel_id): Path<i64>,
    upload: Upload,
) -> Result<Json<Value>> {
    let uploaded = save_uploads(&c, channel_id, upload, false).await?;
    Ok(Json(json!({ "success": true, "attachments": uploaded })))
}

pub async fn upload_attachment_legacy(
    c: Ctx,
    Path(channel_id): Path<i64>,
    upload: Upload,
) -> Result<Json<Value>> {
    let uploaded = save_uploads(&c, channel_id, upload, true).await?;
    if let Some(first) = uploaded.first() {
        Ok(Json(json!({ "success": true, "attachment": first })))
    } else {
        Ok(Json(json!({ "success": true, "attachments": uploaded })))
    }
}

async fn serve_file(
    c: &Ctx,
    storage_path: &str,
    filename: &str,
) -> Result<twb_core::axum::response::Response> {
    let files = c.app.files();
    if let Ok(reply) = files.download(storage_path, filename).await {
        return Ok(reply);
    }
    if let Some(stripped) = storage_path.strip_prefix("uploads/")
        && let Ok(reply) = files.download(stripped, filename).await
    {
        return Ok(reply);
    }
    Err(Error::not_found("File not found"))
}

pub async fn download_attachment(
    c: Ctx,
    Path((channel_id, attachment_id)): Path<(i64, i64)>,
) -> Result<twb_core::axum::response::Response> {
    let user = c.user()?;
    let att = c
        .read(move |r| store::attachment_for_download(r, &user, channel_id, attachment_id))
        .await?;
    serve_file(&c, &att.storage_path, &att.filename).await
}

pub async fn preview_attachment(
    c: Ctx,
    Path((channel_id, attachment_id)): Path<(i64, i64)>,
) -> Result<twb_core::axum::response::Response> {
    download_attachment(c, Path((channel_id, attachment_id))).await
}

pub async fn download_legacy_attachment(
    c: Ctx,
    Path((channel_id, message_id)): Path<(i64, i64)>,
) -> Result<twb_core::axum::response::Response> {
    let user = c.user()?;
    let att = c
        .read(move |r| store::legacy_attachment_for_download(r, &user, channel_id, message_id))
        .await?;
    serve_file(&c, &att.storage_path, &att.filename).await
}

// ---------------------------------------------------------------------------
// Typing and presence
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
pub struct TypingInput {
    thread_root_id: Option<i64>,
}

pub async fn typing(
    c: Ctx,
    Path(channel_id): Path<i64>,
    Body(input): Body<TypingInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let thread_root_id = input.thread_root_id;
    c.write(move |tx| store::mark_typing(tx, &user, channel_id, thread_root_id))
        .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn typing_list(c: Ctx, Path(channel_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let typing = c
        .read(move |r| store::typing_users(r, &user, channel_id))
        .await?;
    Ok(Json(json!({ "typing": typing })))
}

pub async fn heartbeat(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::heartbeat(tx, &user)).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------------------
// AI helper chat
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
pub struct AiChatInput {
    prompt: Option<String>,
    history: Option<Value>,
}

pub async fn ai_chat(c: Ctx, Body(input): Body<AiChatInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let prompt = input.prompt.unwrap_or_default();
    let history = input
        .history
        .filter(|v| v.is_array())
        .unwrap_or_else(|| json!([]));
    let mut result = ai::chat(&c, &user, &prompt, &history).await?;
    if let Some(map) = result.as_object_mut() {
        map.insert("ok".to_owned(), Value::Bool(true));
    }
    Ok(Json(result))
}

pub async fn ai_chat_v1(c: Ctx, Body(input): Body<AiChatInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    let prompt = input.prompt.unwrap_or_default();
    let history = input
        .history
        .filter(|v| v.is_array())
        .unwrap_or_else(|| json!([]));
    let mut result = ai::chat(&c, &user, &prompt, &history).await?;
    if let Some(map) = result.as_object_mut() {
        map.insert("success".to_owned(), Value::Bool(true));
    }
    Ok(Json(result))
}
