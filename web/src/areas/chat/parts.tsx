// Pieces shared by the chat workspace and the chat widget.
import { Avatar, Badge, DateText, t } from "../../kit";
import type { Channel, Member, Message } from "./types/index.ts";

export const chatApi = "/api/chat";

export const EMOJIS = [
  "👍", "👎", "❤️", "🎉", "😂", "😮", "😢", "🙏", "🔥", "✅", "👀", "💯", "🚀", "⭐", "🤔", "😊",
];

export function channelLabel(channel: Channel | null | undefined): string {
  if (!channel) return "";
  if (channel.peer?.display_name) return channel.peer.display_name;
  if (channel.channel_type === "direct" || channel.channel_type === "group_dm") {
    return channel.name || t("Direct message");
  }
  return channel.name || t("Channel");
}

export function channelIcon(channel: Channel | null | undefined): string {
  if (!channel) return "#";
  if (channel.channel_type === "direct") return "👤";
  if (channel.channel_type === "group_dm") return "👥";
  return channel.channel_type === "private" ? "🔒" : "#";
}

export function statusLabel(status: string): string {
  if (status === "online") return t("Online");
  if (status === "away") return t("Away");
  return t("Offline");
}

export function isThreadReply(message: Message): boolean {
  return Boolean(message.thread_root_id && message.thread_root_id !== message.id);
}

/** The day of an instant, for the day lines of the message list. */
export function dayOf(instant: string): string {
  return instant.slice(0, 10);
}

export function MessageBody({ message }: { message: Message }) {
  return (
    <div
      className="richtext chat-body"
      data-raw=""
      dangerouslySetInnerHTML={{ __html: message.message_html }}
    />
  );
}

export function MessageAttachments({ message }: { message: Message }) {
  if (!message.attachments.length) return null;
  return (
    <div className="chat-attachments" data-raw="">
      {message.attachments.map((att, index) => {
        const name = att.filename || t("File");
        const isImage = (att.mime_type || "").startsWith("image/") && (att.preview_url || att.url);
        if (isImage) {
          return (
            <a key={att.id ?? index} href={att.url} target="_blank" rel="noreferrer">
              <img src={att.preview_url || att.url} alt={name} loading="lazy" />
            </a>
          );
        }
        return (
          <a key={att.id ?? index} className="chat-file" href={att.url} target="_blank" rel="noreferrer">
            📎 {name}
          </a>
        );
      })}
    </div>
  );
}

export function MessageHeader({ message }: { message: Message }) {
  const name = message.display_name || message.username || t("User");
  return (
    <header className="chat-msg-meta">
      <strong data-raw="">{name}</strong>
      <span className="muted chat-time"><DateText value={message.created_at} /></span>
      {message.is_edited && !message.is_deleted && <span className="muted">({t("edited")})</span>}
      {message.is_pinned && <Badge tone="info">{t("Pinned")}</Badge>}
    </header>
  );
}

export function MemberRow({ member }: { member: Member | MemberSummaryLike }) {
  const name = member.display_name || member.username || t("User");
  return (
    <li className="chat-member">
      <Avatar name={name} src={member.avatar_url} size={28} />
      <span className="grow" data-raw="">{name}</span>
      {member.is_admin && <Badge tone="info">{t("Admin")}</Badge>}
      <span className={`chat-dot ${member.status || "offline"}`} title={statusLabel(member.status || "offline")} aria-label={statusLabel(member.status || "offline")} />
    </li>
  );
}

type MemberSummaryLike = {
  username: string;
  display_name: string;
  avatar_url: string | null;
  is_admin: boolean;
  status: string;
};

export type { Member };
