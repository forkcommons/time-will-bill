import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useLocation } from "react-router";
import { api, Avatar, Badge, Button, Dialog, EmptyState, ErrorBox, Loading, t, tn, useLive, useToast } from "../../kit";
import { chatApi, channelIcon, channelLabel, MessageAttachments, MessageBody, MessageHeader } from "./parts.tsx";
import type { Channel, Message } from "./types/index.ts";
import "./chat.css";

interface ChannelListReply {
  channels: Channel[];
}
interface MessageListReply {
  messages: Message[];
}
const LS_KEY = "twb.chat.widget";
const DRAFT_PREFIX = "tt-chat-draft:";

function readState(): { open?: boolean; channelId?: number | null } {
  try {
    return JSON.parse(localStorage.getItem(LS_KEY) || "{}") as { open?: boolean; channelId?: number | null };
  } catch {
    return {};
  }
}
function writeState(patch: { open?: boolean; channelId?: number | null }) {
  try {
    localStorage.setItem(LS_KEY, JSON.stringify({ ...readState(), ...patch }));
  } catch {
    // Storage is only a convenience.
  }
}
const loadDraft = (id: number) => {
  try {
    return localStorage.getItem(`${DRAFT_PREFIX}${id}`) || "";
  } catch {
    return "";
  }
};
const saveDraft = (id: number, value: string) => {
  try {
    if (value) localStorage.setItem(`${DRAFT_PREFIX}${id}`, value);
    else localStorage.removeItem(`${DRAFT_PREFIX}${id}`);
  } catch {
    // Ignore storage errors.
  }
};

export default function ChatWidget() {
  const location = useLocation();
  const client = useQueryClient();
  const toast = useToast();
  const onWorkspace = location.pathname === "/chat" || location.pathname.startsWith("/chat/");
  const saved = readState();
  const [open, setOpen] = useState(Boolean(saved.open));
  const [channelId, setChannelId] = useState<number | null>(saved.channelId ?? null);
  const [text, setText] = useState("");
  const [initialised, setInitialised] = useState(false);

  const unread = useQuery({
    queryKey: ["chat", "unread"],
    queryFn: () => api.get<{ total: number }>(`${chatApi}/unread`),
    refetchInterval: 30_000,
    enabled: !onWorkspace,
  });
  const channels = useQuery({
    queryKey: ["chat", "channels"],
    queryFn: () => api.get<ChannelListReply>(`${chatApi}/channels`),
    enabled: open,
  });
  const messages = useQuery({
    queryKey: ["chat", "messages", channelId],
    queryFn: () => api.get<MessageListReply>(`${chatApi}/channels/${channelId}/messages`, { limit: 60 }),
    enabled: open && channelId !== null,
  });

  useLive("chat.", (event) => {
    if (event.event === "chat.read") return;
    if (event.event === "chat.unread") {
      void client.invalidateQueries({ queryKey: ["chat", "unread"] });
      void client.invalidateQueries({ queryKey: ["chat", "channels"] });
      return;
    }
    void client.invalidateQueries({ queryKey: ["chat"] });
  });

  useEffect(() => {
    if (onWorkspace) return;
    const beat = () => void api.post(`${chatApi}/heartbeat`).catch(() => {});
    beat();
    const timer = window.setInterval(beat, 60_000);
    return () => window.clearInterval(timer);
  }, [onWorkspace]);

  useEffect(() => {
    if (!initialised) {
      setInitialised(true);
      const state = readState();
      if (state.open) {
        setOpen(true);
        if (state.channelId) setChannelId(state.channelId);
      }
    }
  }, [initialised]);

  useEffect(() => {
    if (messages.data) {
      void client.invalidateQueries({ queryKey: ["chat", "unread"] });
      void client.invalidateQueries({ queryKey: ["chat", "channels"] });
    }
  }, [messages.data, client]);

  useEffect(() => {
    if (channelId !== null) setText(open ? loadDraft(channelId) : "");
  }, [channelId, open]);

  if (onWorkspace) return null;

  const total = unread.data?.total ?? 0;
  const list = channels.data?.channels ?? [];
  const regular = list.filter((c) => c.channel_type !== "direct" && c.channel_type !== "group_dm");
  const dms = list.filter((c) => c.channel_type === "direct" || c.channel_type === "group_dm");
  const active = list.find((c) => c.id === channelId) ?? null;

  const openConversation = (id: number) => {
    setChannelId(id);
    writeState({ open: true, channelId: id });
  };
  const showList = () => {
    setChannelId(null);
    writeState({ channelId: null });
  };
  const openPanel = () => {
    setOpen(true);
    writeState({ open: true });
  };
  const closePanel = () => {
    setOpen(false);
    writeState({ open: false });
  };

  const send = async () => {
    if (channelId === null) return;
    const trimmed = text.trim();
    if (!trimmed) return;
    setText("");
    saveDraft(channelId, "");
    try {
      await api.post(`${chatApi}/channels/${channelId}/messages`, { message: trimmed });
      await client.invalidateQueries({ queryKey: ["chat", "messages", channelId] });
      await client.invalidateQueries({ queryKey: ["chat", "channels"] });
    } catch (e) {
      setText(trimmed);
      saveDraft(channelId, trimmed);
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const row = (channel: Channel) => {
    const unreadCount = channel.unread_count ?? 0;
    const mentions = channel.mention_count ?? 0;
    return (
      <button key={channel.id} type="button" className="chat-row" onClick={() => openConversation(channel.id)}>
        <span className="chat-icon" aria-hidden="true">{channelIcon(channel)}</span>
        <span className="grow chat-ellipsis" data-raw="">{channelLabel(channel)}</span>
        {mentions > 0 ? (
          <Badge tone="bad">{`@${mentions}`}</Badge>
        ) : unreadCount > 0 ? (
          <Badge tone="info">{unreadCount > 99 ? "99+" : String(unreadCount)}</Badge>
        ) : null}
      </button>
    );
  };

  return (
    <>
      <button
        type="button"
        className="icon-btn chat-widget-button"
        aria-label={total > 0 ? t("Chat, {count} unread", { count: total }) : t("Chat")}
        title={t("Chat")}
        aria-haspopup="dialog"
        onClick={openPanel}
      >
        <span aria-hidden="true">💬</span>
        {total > 0 && <span className="badge bad chat-widget-count" aria-hidden="true">{total > 99 ? "99+" : total}</span>}
      </button>
      <Dialog open={open} title={channelId !== null && active ? channelLabel(active) : t("Chat")} onClose={closePanel}>
        {channelId === null ? (
          <div className="stack small">
            <ErrorBox error={channels.error} retry={() => void channels.refetch()} />
            {channels.isPending && <Loading />}
            {channels.data && list.length === 0 && (
              <EmptyState title={t("No conversations yet")} text={t("Open the Team Chat to start one.")}>
                <Link className="btn primary small" to="/chat">{t("Open full workspace")}</Link>
              </EmptyState>
            )}
            {regular.length > 0 && (
              <section>
                <h3 className="chat-section-title">{t("Channels")}</h3>
                <div className="stack small">{regular.map(row)}</div>
              </section>
            )}
            {dms.length > 0 && (
              <section>
                <h3 className="chat-section-title">{t("Direct Messages")}</h3>
                <div className="stack small">{dms.map(row)}</div>
              </section>
            )}
            <div>
              <Link className="btn small" to="/chat">{t("Open full workspace")}</Link>
            </div>
          </div>
        ) : (
          <div className="stack small chat-widget-convo">
            <div className="row between">
              <Button small onClick={showList}>{t("Back to list")}</Button>
              <Link className="btn small" to={`/chat/channels/${channelId}`} onClick={closePanel}>{t("Open full workspace")}</Link>
            </div>
            <ErrorBox error={messages.error} retry={() => void messages.refetch()} />
            {messages.isPending && <Loading />}
            <div className="chat-widget-messages" tabIndex={0} aria-label={t("Messages")}>
              {messages.data && messages.data.messages.length === 0 && (
                <p className="chat-empty">{t("No messages yet")}</p>
              )}
              {(messages.data?.messages ?? []).map((message) => {
                const name = message.display_name || message.username || t("User");
                return (
                  <article key={message.id} className="chat-msg">
                    <Avatar name={name} src={message.avatar_url} size={26} />
                    <div className="chat-msg-body">
                      <MessageHeader message={message} />
                      <MessageBody message={message} />
                      <MessageAttachments message={message} />
                    </div>
                  </article>
                );
              })}
            </div>
            <form
              className="row chat-widget-form"
              onSubmit={(e) => {
                e.preventDefault();
                void send();
              }}
            >
              <label className="sr-only" htmlFor="chat-widget-input">{t("Message")}</label>
              <input
                id="chat-widget-input"
                type="text"
                className="grow"
                value={text}
                placeholder={t("Type a message…")}
                onChange={(e) => {
                  setText(e.target.value);
                  if (channelId !== null) saveDraft(channelId, e.target.value);
                }}
              />
              <Button type="submit" variant="primary" small>{t("Send")}</Button>
            </form>
            <p className="muted chat-widget-hint">{tn("{count} message", "{count} messages", messages.data?.messages.length ?? 0)}</p>
          </div>
        )}
      </Dialog>
    </>
  );
}
