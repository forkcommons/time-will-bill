// The pretend program for the chat area: `npm run dev`, the walk and the screen tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Channel, ChannelDetail, Member, Message, ReactionBucket, UserHit } from "./types/index.ts";

const at = (hour: number, minute = 0) => `2026-03-04T${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}:00Z`;

const sam: UserHit = { id: 1, username: "sam", display_name: "Sam Example", avatar_url: null, status: "online" };
const bob: UserHit = { id: 2, username: "bob", display_name: "Bob Example", avatar_url: null, status: "online" };
const cara: UserHit = { id: 3, username: "cara", display_name: "Cara Example", avatar_url: null, status: "away" };

const baseChannel = (over: Partial<Channel> & Pick<Channel, "id" | "name" | "channel_type">): Channel => ({
  description: null,
  topic: null,
  created_by: 1,
  project_id: null,
  is_archived: false,
  is_default: false,
  auto_created_for: null,
  direct_key: null,
  last_message_at: at(9, 30),
  created_at: at(8),
  updated_at: at(9, 30),
  message_count: 1,
  member_count: 2,
  ...over,
});

const reactions = (entries: Record<string, number[]>): Record<string, ReactionBucket> =>
  Object.fromEntries(Object.entries(entries).map(([emoji, ids]) => [emoji, { count: ids.length, user_ids: ids, me: ids.includes(1) }]));

export function mock(): MockRoute[] {
  let channels: Channel[] = [
    baseChannel({
      id: 1,
      name: "General",
      channel_type: "public",
      description: "Team talk",
      topic: "Ship the release",
      message_count: 2,
      is_member: true,
      is_admin: true,
      unread_count: 0,
      mention_count: 0,
      is_starred: false,
      notification_level: "all",
      last_message: { id: 3, message: "Hi Sam, ready.", user_id: 2, created_at: at(9, 30) },
    }),
    baseChannel({
      id: 2,
      name: "DM: Bob Example",
      channel_type: "direct",
      direct_key: "1:2",
      created_by: 1,
      is_member: true,
      is_admin: false,
      unread_count: 1,
      mention_count: 0,
      is_starred: false,
      notification_level: "all",
      peer: bob,
      last_message: { id: 4, message: "Can we talk?", user_id: 2, created_at: at(9, 45) },
    }),
  ];
  let nextChannel = 10;
  let nextMessage = 20;
  const allMessages: Record<number, Message[]> = {
    1: [
      {
        id: 1,
        channel_id: 1,
        user_id: 1,
        username: "sam",
        display_name: "Sam Example",
        avatar_url: null,
        message: "Hello team **@bob** see #task-12",
        message_type: "text",
        attachment_url: null,
        attachment_filename: null,
        attachment_size: null,
        attachments: [
          {
            id: 1,
            filename: "plan.pdf",
            size: 1200,
            mime_type: "application/pdf",
            width: null,
            height: null,
            url: "/chat/channels/1/attachments/1",
            preview_url: null,
          },
        ],
        reply_to_id: null,
        thread_root_id: null,
        reply_count: 1,
        last_reply_at: at(9, 10),
        mentions: [2],
        reactions: reactions({ "👍": [2] }),
        meta: null,
        is_edited: false,
        is_deleted: false,
        is_pinned: false,
        pinned_by: null,
        pinned_at: null,
        created_at: at(9),
        edited_at: null,
        deleted_at: null,
        message_html:
          'Hello team <strong><span class="chat-mention" data-username="bob">@bob</span></strong> see <a class="chat-task-ref" href="/tasks/12" data-task-id="12">#task-12</a>',
      },
      {
        id: 2,
        channel_id: 1,
        user_id: 2,
        username: "bob",
        display_name: "Bob Example",
        avatar_url: null,
        message: "A thread reply",
        message_type: "text",
        attachment_url: null,
        attachment_filename: null,
        attachment_size: null,
        attachments: [],
        reply_to_id: 1,
        thread_root_id: 1,
        reply_count: 0,
        last_reply_at: null,
        mentions: [],
        reactions: {},
        meta: null,
        is_edited: false,
        is_deleted: false,
        is_pinned: false,
        pinned_by: null,
        pinned_at: null,
        created_at: at(9, 10),
        edited_at: null,
        deleted_at: null,
        message_html: "A thread reply",
      },
      {
        id: 3,
        channel_id: 1,
        user_id: 2,
        username: "bob",
        display_name: "Bob Example",
        avatar_url: null,
        message: "Hi Sam, ready.",
        message_type: "text",
        attachment_url: null,
        attachment_filename: null,
        attachment_size: null,
        attachments: [],
        reply_to_id: null,
        thread_root_id: null,
        reply_count: 0,
        last_reply_at: null,
        mentions: [],
        reactions: {},
        meta: null,
        is_edited: false,
        is_deleted: false,
        is_pinned: false,
        pinned_by: null,
        pinned_at: null,
        created_at: at(9, 30),
        edited_at: null,
        deleted_at: null,
        message_html: "Hi Sam, ready.",
      },
    ],
    2: [
      {
        id: 4,
        channel_id: 2,
        user_id: 2,
        username: "bob",
        display_name: "Bob Example",
        avatar_url: null,
        message: "Can we talk?",
        message_type: "text",
        attachment_url: null,
        attachment_filename: null,
        attachment_size: null,
        attachments: [],
        reply_to_id: null,
        thread_root_id: null,
        reply_count: 0,
        last_reply_at: null,
        mentions: [],
        reactions: {},
        meta: null,
        is_edited: false,
        is_deleted: false,
        is_pinned: false,
        pinned_by: null,
        pinned_at: null,
        created_at: at(9, 45),
        edited_at: null,
        deleted_at: null,
        message_html: "Can we talk?",
      },
    ],
  };
  const membersOf = (channelId: number): Member[] => {
    const list = channelId === 2 || channelId === 1 ? [sam, bob] : [sam];
    return list.map((user, index) => ({
      id: channelId * 10 + index,
      channel_id: channelId,
      user_id: user.id,
      is_admin: channelId === 1 && user.id === 1,
      notifications_enabled: true,
      notification_level: "all",
      muted_until: null,
      is_starred: false,
      joined_at: at(8),
      last_read_at: at(9, 30),
      last_read_message_id: 3,
      username: user.username,
      display_name: user.display_name,
      avatar_url: null,
      status: user.status,
    }));
  };
  const detailOf = (channel: Channel): ChannelDetail => ({
    channel: { ...channel, membership: membersOf(channel.id)[0] },
    members: membersOf(channel.id).map((member) => ({
      user_id: member.user_id,
      username: member.username || "sam",
      display_name: member.display_name || "Sam Example",
      avatar_url: member.avatar_url,
      is_admin: member.is_admin,
      joined_at: member.joined_at,
      notification_level: member.notification_level,
      is_starred: member.is_starred,
      status: member.status,
    })),
    pinned: [],
  });
  const findChannel = (id: number) => channels.find((c) => c.id === id);
  const missing = () => problem(404, "Channel not found");
  const users = [sam, bob, cara];

  return [
    ["GET", "/api/chat/channels", () => ok({ channels })],
    ["GET", "/api/chat/channels/browse", () =>
      ok({
        channels: [
          ...channels.filter((c) => c.channel_type === "public" && !c.is_archived),
          baseChannel({ id: 3, name: "Random", channel_type: "public", description: "Off-topic talk", is_member: false, member_count: 1 }),
        ],
      }),
    ],
    ["POST", "/api/chat/channels", ({ body }) => {
      const input = (body ?? {}) as { name?: string; description?: string | null; is_private?: boolean; channel_type?: string };
      const name = (input.name || "").trim();
      if (!name) return problem(400, "Channel name is required", { fields: { name: "Channel name is required" } });
      const channel = baseChannel({
        id: nextChannel++,
        name,
        channel_type: input.is_private ? "private" : input.channel_type || "public",
        description: input.description ?? null,
        message_count: 0,
        member_count: 1,
        is_member: true,
        is_admin: true,
        unread_count: 0,
        mention_count: 0,
        is_starred: false,
        notification_level: "all",
      });
      channels = [...channels, channel];
      allMessages[channel.id] = [];
      return ok({ success: true, channel }, 201);
    }],
    ["GET", "/api/chat/channels/:id", ({ params }) => {
      const channel = findChannel(Number(params.id));
      return channel ? ok(detailOf(channel)) : missing();
    }],
    ["PATCH", "/api/chat/channels/:id", ({ params, body }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      const change = (body ?? {}) as Partial<Channel>;
      Object.assign(channel, {
        name: change.name ?? channel.name,
        description: change.description ?? channel.description,
        topic: change.topic ?? channel.topic,
      });
      return ok({ success: true, channel });
    }],
    ["POST", "/api/chat/channels/:id/join", ({ params }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return problem(404, "Not found");
      channel.is_member = true;
      return ok({ success: true, channel });
    }],
    ["POST", "/api/chat/channels/:id/leave", ({ params }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      channels = channels.filter((c) => c.id !== channel.id);
      return ok({ success: true });
    }],
    ["POST", "/api/chat/channels/:id/archive", ({ params }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      channel.is_archived = true;
      return ok({ success: true, channel });
    }],
    ["POST", "/api/chat/channels/:id/read", ({ params, body }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      const membership = membersOf(channel.id)[0];
      membership.last_read_message_id = Number((body as { message_id?: number } | null)?.message_id ?? 3);
      return ok({ success: true, membership, unread_total: 0 });
    }],
    ["POST", "/api/chat/channels/:id/star", ({ params, body }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      const starred = Boolean((body as { starred?: boolean } | null)?.starred ?? true);
      channel.is_starred = starred;
      const membership = membersOf(channel.id)[0];
      membership.is_starred = starred;
      return ok({ success: true, membership });
    }],
    ["POST", "/api/chat/channels/:id/notifications", ({ params, body }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      const level = String((body as { level?: string } | null)?.level ?? "all");
      if (!["all", "mentions", "none"].includes(level)) return problem(400, "Invalid notification level", { code: "validation_error" });
      channel.notification_level = level;
      const membership = membersOf(channel.id)[0];
      membership.notification_level = level;
      return ok({ success: true, membership });
    }],
    ["GET", "/api/chat/channels/:id/members", ({ params }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      return ok({ members: detailOf(channel).members });
    }],
    ["POST", "/api/chat/channels/:id/members", ({ params }) => {
      const channel = findChannel(Number(params.id));
      if (!channel) return missing();
      return ok({ success: true, members: detailOf(channel).members });
    }],
    ["DELETE", "/api/chat/channels/:id/members/:userId", ({ params }) => {
      if (!findChannel(Number(params.id))) return missing();
      return ok({ success: true });
    }],
    ["GET", "/api/chat/channels/:id/messages", ({ params, query }) => {
      const id = Number(params.id);
      const channel = findChannel(id);
      if (!channel) return missing();
      const before = Number(query.get("before_id") || 0);
      const threadRoot = Number(query.get("thread_root_id") || 0);
      let list = [...(allMessages[id] ?? [])];
      if (threadRoot) list = list.filter((m) => m.thread_root_id === threadRoot || m.id === threadRoot);
      else list = list.filter((m) => !m.is_deleted);
      if (before) list = list.filter((m) => m.id < before);
      list.sort((a, b) => a.id - b.id);
      const limit = Number(query.get("limit") || 50);
      return ok({ messages: list.slice(-limit) });
    }],
    ["POST", "/api/chat/channels/:id/messages", ({ params, body }) => {
      const id = Number(params.id);
      const channel = findChannel(id);
      if (!channel) return missing();
      const input = (body ?? {}) as { message?: string; attachments?: { url?: string; filename?: string; size?: number; mime_type?: string; storage_path?: string }[]; thread_root_id?: number | null };
      const text = (input.message || "").trim();
      if (!text && !(input.attachments && input.attachments.length)) {
        return problem(400, "Message cannot be empty", { code: "validation_error" });
      }
      if (text.startsWith("/")) {
        return ok({ success: true, ephemeral: true, message: { ephemeral: true, text: "Command noted.", channel_id: id } });
      }
      const attachments = (input.attachments ?? []).map((att, index) => ({
        id: index + 100,
        filename: att.filename ?? "file",
        size: att.size ?? 0,
        mime_type: att.mime_type ?? null,
        width: null,
        height: null,
        url: `/chat/channels/${id}/attachments/${index + 100}`,
        preview_url: null,
      }));
      const message: Message = {
        id: nextMessage++,
        channel_id: id,
        user_id: 1,
        username: sam.username,
        display_name: sam.display_name,
        avatar_url: null,
        message: text || attachments[0]?.filename || "",
        message_type: attachments.length ? "file" : "text",
        attachment_url: null,
        attachment_filename: null,
        attachment_size: null,
        attachments,
        reply_to_id: null,
        thread_root_id: input.thread_root_id ?? null,
        reply_count: 0,
        last_reply_at: null,
        mentions: [],
        reactions: {},
        meta: null,
        is_edited: false,
        is_deleted: false,
        is_pinned: false,
        pinned_by: null,
        pinned_at: null,
        created_at: at(10),
        edited_at: null,
        deleted_at: null,
        message_html: text.replace(/[<>&]/g, ""),
      };
      allMessages[id] = [...(allMessages[id] ?? []), message];
      channel.message_count = (channel.message_count ?? 0) + 1;
      channel.last_message = { id: message.id, message: message.message, user_id: 1, created_at: message.created_at };
      return ok({ success: true, message }, 201);
    }],
    ["POST", "/api/chat/channels/:id/attachments", ({ params }) => {
      if (!findChannel(Number(params.id))) return missing();
      return ok({
        success: true,
        attachments: [
          {
            url: "uploads/chat_attachments/mock.png",
            storage_path: "uploads/chat_attachments/mock.png",
            filename: "mock.png",
            size: 12,
            mime_type: "image/png",
          },
        ],
      });
    }],
    ["POST", "/api/chat/channels/:id/typing", ({ params }) => (findChannel(Number(params.id)) ? ok({ ok: true }) : missing())],
    ["GET", "/api/chat/channels/:id/typing", ({ params }) => (findChannel(Number(params.id)) ? ok({ typing: [] }) : missing())],
    ["GET", "/api/chat/messages/:id/thread", ({ params }) => {
      const id = Number(params.id);
      const rootId = (() => {
        for (const list of Object.values(allMessages)) {
          const found = list.find((m) => m.id === id);
          if (found) return found.thread_root_id ?? found.id;
        }
        return id;
      })();
      const list = Object.values(allMessages)
        .flat()
        .filter((m) => m.thread_root_id === rootId || m.id === rootId)
        .sort((a, b) => a.id - b.id);
      return ok({ thread_root_id: rootId, messages: list });
    }],
    ["PATCH", "/api/chat/messages/:id", ({ params, body }) => {
      const id = Number(params.id);
      for (const list of Object.values(allMessages)) {
        const found = list.find((m) => m.id === id);
        if (found) {
          found.message = String((body as { message?: string } | null)?.message ?? "");
          found.message_html = found.message;
          found.is_edited = true;
          return ok({ success: true, message: found });
        }
      }
      return problem(404, "Not found");
    }],
    ["PUT", "/api/chat/messages/:id", ({ params, body }) => {
      const id = Number(params.id);
      for (const list of Object.values(allMessages)) {
        const found = list.find((m) => m.id === id);
        if (found) {
          found.message = String((body as { message?: string } | null)?.message ?? "");
          found.message_html = found.message;
          found.is_edited = true;
          return ok({ success: true, message: found });
        }
      }
      return problem(404, "Not found");
    }],
    ["DELETE", "/api/chat/messages/:id", ({ params }) => {
      const id = Number(params.id);
      for (const list of Object.values(allMessages)) {
        const found = list.find((m) => m.id === id);
        if (found) {
          found.is_deleted = true;
          found.message = "";
          found.message_html = '<span class="chat-msg-deleted">Message deleted</span>';
        }
      }
      return ok({ success: true });
    }],
    ["POST", "/api/chat/messages/:id/react", ({ params, body }) => {
      const id = Number(params.id);
      const emoji = String((body as { emoji?: string } | null)?.emoji ?? "");
      if (!emoji) return problem(400, "Emoji required", { code: "validation_error" });
      for (const list of Object.values(allMessages)) {
        const found = list.find((m) => m.id === id);
        if (!found) continue;
        const bucket = found.reactions[emoji];
        if (bucket?.me) {
          bucket.user_ids = bucket.user_ids.filter((uid) => uid !== 1);
          bucket.count = bucket.user_ids.length;
          bucket.me = false;
          if (bucket.count === 0) delete found.reactions[emoji];
        } else {
          const next = bucket ?? { count: 0, user_ids: [], me: false };
          next.count += 1;
          next.user_ids = [...next.user_ids, 1];
          next.me = true;
          found.reactions[emoji] = next;
        }
        return ok({ success: true, reactions: found.reactions });
      }
      return problem(404, "Not found");
    }],
    ["POST", "/api/chat/messages/:id/pin", ({ params, body }) => {
      const id = Number(params.id);
      const pinned = Boolean((body as { pinned?: boolean } | null)?.pinned ?? true);
      for (const list of Object.values(allMessages)) {
        const found = list.find((m) => m.id === id);
        if (found) {
          found.is_pinned = pinned;
          return ok({ success: true, message: found });
        }
      }
      return problem(404, "Not found");
    }],
    ["GET", "/api/chat/search", ({ query }) => {
      const q = (query.get("q") || "").toLowerCase();
      if (q.length < 2) return ok({ results: [] });
      const results = Object.values(allMessages)
        .flat()
        .filter((m) => !m.is_deleted && m.message.toLowerCase().includes(q));
      return ok({ results });
    }],
    ["GET", "/api/chat/unread", () => ok({ total: channels.reduce((sum, c) => sum + (c.unread_count ?? 0), 0) })],
    ["GET", "/api/chat/users", ({ query }) => {
      const channelId = Number(query.get("channel_id") || 0);
      const q = (query.get("q") || "").toLowerCase();
      const pool = channelId === 1 || channelId === 2 ? [bob] : [bob, cara];
      return ok({
        users: pool.filter((u) => !q || u.username.toLowerCase().includes(q) || u.display_name.toLowerCase().includes(q)),
      });
    }],
    ["POST", "/api/chat/direct-message/:userId", ({ params }) => {
      const userId = Number(params.userId);
      if (userId === 1) return problem(400, "Cannot DM yourself", { code: "validation_error" });
      const peer = users.find((u) => u.id === userId) ?? bob;
      let channel = channels.find((c) => c.channel_type === "direct" && c.peer?.id === userId);
      if (!channel) {
        channel = baseChannel({
          id: nextChannel++,
          name: `DM: ${peer.display_name}`,
          channel_type: "direct",
          direct_key: `1:${userId}`,
          peer,
          is_member: true,
          is_admin: false,
          unread_count: 0,
          mention_count: 0,
          is_starred: false,
          notification_level: "all",
        });
        channels = [...channels, channel];
        allMessages[channel.id] = [];
      }
      return ok({ success: true, channel_id: channel.id, channel });
    }],
    ["POST", "/api/chat/group-dm", ({ body }) => {
      const input = (body ?? {}) as { user_ids?: number[]; name?: string };
      const ids = input.user_ids ?? [];
      if (ids.length < 2) return problem(400, "Group DM requires at least 3 participants", { code: "validation_error" });
      const channel = baseChannel({
        id: nextChannel++,
        name: input.name || "Group conversation",
        channel_type: "group_dm",
        is_member: true,
        is_admin: true,
        unread_count: 0,
        mention_count: 0,
        is_starred: false,
        notification_level: "all",
        member_count: ids.length + 1,
      });
      channels = [...channels, channel];
      allMessages[channel.id] = [];
      return ok({ success: true, channel_id: channel.id, channel }, 201);
    }],
    ["POST", "/api/chat/heartbeat", () => ok({ ok: true })],
    ["GET", "/api/v1/settings/chat", () => ok({ ui_show_team_chat: true })],
    ["PUT", "/api/v1/settings/chat", () => ok({ ui_show_team_chat: true })],
  ];
}
