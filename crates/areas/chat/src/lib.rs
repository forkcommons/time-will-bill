//! Area `chat`: team chat channels, direct messages, threads, reactions, attachments and live
//! updates, plus the AI helper chat doors of the old program.
//!
//! Tables: `chat_channels`, `chat_channel_members`, `chat_messages`, `chat_attachments`,
//! `chat_message_reactions`, `chat_read_receipts`, `chat_typing`.
//! The old code: app/models/team_chat.py, app/services/team_chat_service.py, app/routes/team_chat.py,
//! app/routes/api_v1_team_chat.py, app/routes/team_chat_socket.py, team_chat_render.py, llm_service.py.

pub mod ai;
pub mod api;
pub mod integration;
pub mod render;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

const CHAT: Need = Need::signed_in().module("team_chat");
const READ: Need = Need::signed_in().module("team_chat").token("read:projects");
const WRITE: Need = Need::signed_in().module("team_chat").token("write:projects");

pub fn area() -> Area {
    Area::new("chat")
        .routes(|r| {
            // --- The old session doors (/api/chat/...) ---
            r.get("/api/chat/channels", CHAT, api::list_channels)
                .post("/api/chat/channels", CHAT, api::create_channel)
                .get("/api/chat/channels/browse", CHAT, api::browse_channels)
                .get("/api/chat/channels/{channel_id}", CHAT, api::get_channel)
                .patch(
                    "/api/chat/channels/{channel_id}",
                    CHAT,
                    api::update_channel,
                )
                .post(
                    "/api/chat/channels/{channel_id}/join",
                    CHAT,
                    api::join_channel,
                )
                .post(
                    "/api/chat/channels/{channel_id}/leave",
                    CHAT,
                    api::leave_channel,
                )
                .post(
                    "/api/chat/channels/{channel_id}/archive",
                    CHAT,
                    api::archive_channel,
                )
                .post(
                    "/api/chat/channels/{channel_id}/read",
                    CHAT,
                    api::mark_read,
                )
                .post(
                    "/api/chat/channels/{channel_id}/star",
                    CHAT,
                    api::star_channel,
                )
                .post(
                    "/api/chat/channels/{channel_id}/notifications",
                    CHAT,
                    api::channel_notifications,
                )
                .get(
                    "/api/chat/channels/{channel_id}/members",
                    CHAT,
                    api::list_members,
                )
                .post(
                    "/api/chat/channels/{channel_id}/members",
                    CHAT,
                    api::add_members,
                )
                .delete(
                    "/api/chat/channels/{channel_id}/members/{user_id}",
                    CHAT,
                    api::remove_member,
                )
                .get(
                    "/api/chat/channels/{channel_id}/messages",
                    CHAT,
                    api::list_messages,
                )
                .post(
                    "/api/chat/channels/{channel_id}/messages",
                    CHAT,
                    api::post_message,
                )
                .get(
                    "/api/chat/messages/{message_id}/thread",
                    CHAT,
                    api::message_thread,
                )
                .patch(
                    "/api/chat/messages/{message_id}",
                    CHAT,
                    api::edit_message,
                )
                .put("/api/chat/messages/{message_id}", CHAT, api::edit_message)
                .delete(
                    "/api/chat/messages/{message_id}",
                    CHAT,
                    api::delete_message,
                )
                .post(
                    "/api/chat/messages/{message_id}/react",
                    CHAT,
                    api::react_message,
                )
                .post(
                    "/api/chat/messages/{message_id}/pin",
                    CHAT,
                    api::pin_message,
                )
                .get("/api/chat/unread", CHAT, api::unread_total)
                .get("/api/chat/users", CHAT, api::chat_users)
                .post(
                    "/api/chat/direct-message/{user_id}",
                    CHAT,
                    api::create_direct_message,
                )
                .post("/api/chat/group-dm", CHAT, api::create_group_dm)
                .post(
                    "/api/chat/channels/{channel_id}/attachments",
                    CHAT,
                    api::upload_attachments,
                )
                // Typing and presence replace the old Socket.IO handlers.
                .post("/api/chat/channels/{channel_id}/typing", CHAT, api::typing)
                .get(
                    "/api/chat/channels/{channel_id}/typing",
                    CHAT,
                    api::typing_list,
                )
                .post("/api/chat/heartbeat", CHAT, api::heartbeat)
                // --- The old attachment doors (/chat/...) ---
                .post(
                    "/chat/channels/{channel_id}/upload-attachment",
                    CHAT,
                    api::upload_attachment_legacy,
                )
                .get(
                    "/chat/channels/{channel_id}/attachments/{attachment_id}",
                    CHAT,
                    api::download_attachment,
                )
                .get(
                    "/chat/channels/{channel_id}/attachments/{attachment_id}/preview",
                    CHAT,
                    api::preview_attachment,
                )
                .get(
                    "/chat/channels/{channel_id}/messages/{message_id}/attachments/download",
                    CHAT,
                    api::download_legacy_attachment,
                )
                // --- API v1 (/api/v1/team-chat/...) ---
                .get("/api/v1/team-chat/channels", READ, api::list_channels)
                .post(
                    "/api/v1/team-chat/channels",
                    WRITE,
                    api::create_channel_v1,
                )
                .get(
                    "/api/v1/team-chat/channels/{channel_id}/messages",
                    READ,
                    api::list_messages_v1,
                )
                .post(
                    "/api/v1/team-chat/channels/{channel_id}/messages",
                    WRITE,
                    api::post_message_v1,
                )
                .patch(
                    "/api/v1/team-chat/messages/{message_id}",
                    WRITE,
                    api::edit_message_v1,
                )
                .delete(
                    "/api/v1/team-chat/messages/{message_id}",
                    WRITE,
                    api::delete_message_v1,
                )
                .post(
                    "/api/v1/team-chat/messages/{message_id}/react",
                    WRITE,
                    api::react_message_v1,
                )
                .post(
                    "/api/v1/team-chat/channels/{channel_id}/read",
                    WRITE,
                    api::mark_read_v1,
                )
                .get(
                    "/api/v1/team-chat/channels/{channel_id}/members",
                    READ,
                    api::list_members_v1,
                )
                // --- The AI helper chat of the old program ---
                .post("/api/ai/chat", Need::signed_in(), api::ai_chat)
                .post(
                    "/api/v1/ai/chat",
                    Need::signed_in().token("write:ai"),
                    api::ai_chat_v1,
                )
        })
        .settings(&[Setting::bool(
            "ui_show_team_chat",
            true,
            "Show Team Chat in the menu",
        )
        .person()])
        .settings_page("chat", &["ui_show_team_chat"])
        .events(&[
            "chat.message.created",
            "chat.message.updated",
            "chat.message.deleted",
            "chat.message.reacted",
            "chat.message.pinned",
            "chat.channel.updated",
            "chat.member.changed",
            "chat.read",
            "chat.unread",
            "chat.mention",
            "chat.command",
            "chat.typing",
            "presence.update",
        ])
        .listen("project.created", integration::on_project_created)
        .listen("project.updated", integration::on_project_updated)
        .listen("project.archived", integration::on_project_archived)
        .listen("project.deleted", integration::on_project_archived)
        .listen("task.created", integration::on_task_event)
        .listen("task.updated", integration::on_task_event)
        .listen("task.deleted", integration::on_task_event)
}

twb_core::export_types!(
    "chat",
    store::Channel,
    store::Member,
    store::MemberSummary,
    store::Peer,
    store::Preview,
    store::Attachment,
    store::ReactionBucket,
    store::Message,
    store::UserHit,
    store::TypingUser,
    store::ChannelDetail,
    rules::NotificationLevel,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "chat");
    }
}
