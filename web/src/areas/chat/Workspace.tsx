import { useEffect, useMemo, useRef, useState, type ChangeEvent, type KeyboardEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams, useSearchParams } from "react-router";
import {
  api,
  Avatar,
  Badge,
  Button,
  ConfirmDelete,
  Data,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  tn,
  useLive,
  useMe,
  useToast,
  type Values,
} from "../../kit";
import {
  chatApi,
  channelIcon,
  channelLabel,
  dayOf,
  EMOJIS,
  isThreadReply,
  MemberRow,
  MessageAttachments,
  MessageBody,
  MessageHeader,
  statusLabel,
} from "./parts.tsx";
import type {
  Channel,
  ChannelDetail,
  Message,
  UserHit,
  TypingUser,
} from "./types/index.ts";
import "./chat.css";

interface ChannelListReply {
  channels: Channel[];
}
interface MessageListReply {
  messages: Message[];
}
interface ThreadReply {
  thread_root_id: number;
  messages: Message[];
}
interface UploadedAttachment {
  url: string;
  storage_path: string;
  filename: string;
  size: number;
  mime_type: string;
}
interface PostReply {
  success?: boolean;
  ephemeral?: boolean;
  message?: Message | { text?: string; message?: Message };
}
interface UsersReply {
  users: UserHit[];
}
interface TypingReply {
  typing: TypingUser[];
}
interface CreatedReply {
  success?: boolean;
  channel: Channel;
}
interface DmReply {
  success: boolean;
  channel_id: number;
  channel: Channel;
}
interface UploadReply {
  attachments: UploadedAttachment[];
}

const DRAFT_PREFIX = "tt-chat-draft:";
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
    // Storage may be off; the draft is a convenience only.
  }
};

type RightPanel = "thread" | "info" | "search" | null;

export default function ChatWorkspace() {
  const me = useMe();
  const params = useParams();
  const [searchParams] = useSearchParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const routeId = params.id ? Number(params.id) : null;
  const queryId = searchParams.get("channel") ? Number(searchParams.get("channel")) : null;
  const initialId = routeId ?? queryId;
  const [activeId, setActiveId] = useState<number | null>(initialId);
  const [rightPanel, setRightPanel] = useState<RightPanel>(null);
  const [threadRoot, setThreadRoot] = useState<number | null>(null);
  const [older, setOlder] = useState<Message[]>([]);
  const [text, setText] = useState("");
  const [editingId, setEditingId] = useState<number | null>(null);
  const [pendingFiles, setPendingFiles] = useState<File[]>([]);
  const [emojiOpen, setEmojiOpen] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [browseOpen, setBrowseOpen] = useState(false);
  const [newOpen, setNewOpen] = useState(false);
  const [archiveOpen, setArchiveOpen] = useState(false);
  const [searchText, setSearchText] = useState("");
  const [searchFor, setSearchFor] = useState("");
  const [mentionStart, setMentionStart] = useState<number | null>(null);
  const [mentionQuery, setMentionQuery] = useState<string | null>(null);
  const [mentionIndex, setMentionIndex] = useState(0);
  const [mentionUsers, setMentionUsers] = useState<UserHit[]>([]);
  const composer = useRef<HTMLTextAreaElement>(null);
  const attachInput = useRef<HTMLInputElement>(null);
  const typingTimer = useRef<number | null>(null);

  useEffect(() => {
    const next = routeId ?? queryId;
    setActiveId(next);
  }, [routeId, queryId]);

  const channels = useQuery({
    queryKey: ["chat", "channels"],
    queryFn: () => api.get<ChannelListReply>(`${chatApi}/channels`),
  });
  const detail = useQuery({
    queryKey: ["chat", "channel", activeId],
    queryFn: () => api.get<ChannelDetail>(`${chatApi}/channels/${activeId}`),
    enabled: Boolean(activeId),
  });
  const messages = useQuery({
    queryKey: ["chat", "messages", activeId],
    queryFn: () => api.get<MessageListReply>(`${chatApi}/channels/${activeId}/messages`, { limit: 50 }),
    enabled: Boolean(activeId),
  });
  const typing = useQuery({
    queryKey: ["chat", "typing", activeId],
    queryFn: () => api.get<TypingReply>(`${chatApi}/channels/${activeId}/typing`),
    enabled: Boolean(activeId),
    refetchInterval: 4000,
  });
  const thread = useQuery({
    queryKey: ["chat", "thread", threadRoot],
    queryFn: () => api.get<ThreadReply>(`${chatApi}/messages/${threadRoot}/thread`),
    enabled: threadRoot !== null,
  });
  const browse = useQuery({
    queryKey: ["chat", "browse"],
    queryFn: () => api.get<ChannelListReply>(`${chatApi}/channels/browse`),
    enabled: browseOpen,
  });
  const allUsers = useQuery({
    queryKey: ["chat", "all-users"],
    queryFn: () => api.get<UsersReply>(`${chatApi}/users`),
    enabled: newOpen,
  });
  const searchResults = useQuery({
    queryKey: ["chat", "search", activeId, searchFor],
    queryFn: () => api.get<{ results: Message[] }>(`${chatApi}/search`, { q: searchFor, channel_id: activeId }),
    enabled: searchFor.trim().length >= 2,
  });

  // Mention autocomplete.
  useEffect(() => {
    if (mentionQuery === null || !activeId) return;
    let stale = false;
    const timer = window.setTimeout(() => {
      api
        .get<UsersReply>(`${chatApi}/users`, { channel_id: activeId, q: mentionQuery })
        .then(
          (reply) => {
            if (!stale) {
              setMentionUsers((reply.users || []).slice(0, 8));
              setMentionIndex(0);
            }
          },
          () => {
            if (!stale) setMentionUsers([]);
          },
        );
    }, 150);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
  }, [mentionQuery, activeId]);

  // Load the draft and reset the panels when the channel changes.
  useEffect(() => {
    setOlder([]);
    setEditingId(null);
    setPendingFiles([]);
    setThreadRoot(null);
    setRightPanel(null);
    setEmojiOpen(false);
    setMentionQuery(null);
    setText(activeId ? loadDraft(activeId) : "");
  }, [activeId]);

  // The server marks a channel read when its messages are listed.
  useEffect(() => {
    if (messages.data) void client.invalidateQueries({ queryKey: ["chat", "channels"] });
  }, [messages.data, client]);

  useEffect(() => {
    const beat = () => void api.post(`${chatApi}/heartbeat`).catch(() => {});
    beat();
    const timer = window.setInterval(beat, 60_000);
    return () => window.clearInterval(timer);
  }, []);

  useLive("chat.", (event) => {
    if (event.event === "chat.typing") {
      void client.invalidateQueries({ queryKey: ["chat", "typing", activeId] });
      return;
    }
    if (event.event === "chat.read") return;
    if (event.event === "chat.unread") {
      void client.invalidateQueries({ queryKey: ["chat", "channels"] });
      void client.invalidateQueries({ queryKey: ["chat", "unread"] });
      return;
    }
    void client.invalidateQueries({ queryKey: ["chat"] });
  });
  useLive("presence.", () => {
    void client.invalidateQueries({ queryKey: ["chat", "channel"] });
    void client.invalidateQueries({ queryKey: ["chat", "messages"] });
  });

  const allMessages = useMemo(() => {
    const byId = new Map<number, Message>();
    for (const message of older) byId.set(message.id, message);
    for (const message of messages.data?.messages ?? []) byId.set(message.id, message);
    return [...byId.values()].sort((a, b) => a.id - b.id);
  }, [older, messages.data]);
  const mainMessages = useMemo(() => allMessages.filter((m) => !isThreadReply(m)), [allMessages]);
  const typingUsers = typing.data?.typing ?? [];

  const selectChannel = (id: number) => {
    setActiveId(id);
    navigate(`/chat/channels/${id}`, { replace: true });
  };

  const backToList = () => {
    setActiveId(null);
    navigate("/chat");
  };

  const loadOlder = async () => {
    if (!activeId || !allMessages.length) return;
    const first = allMessages[0];
    if (!first) return;
    const reply = await api.get<MessageListReply>(`${chatApi}/channels/${activeId}/messages`, {
      before_id: first.id,
      limit: 50,
    });
    setOlder((old) => [...(reply.messages || []), ...old]);
  };

  const changeText = (value: string, cursor: number) => {
    setText(value);
    if (activeId) saveDraft(activeId, editingId ? "" : value);
    if (activeId && !editingId && value.trim()) {
      if (typingTimer.current) window.clearTimeout(typingTimer.current);
      typingTimer.current = window.setTimeout(() => {
        void api.post(`${chatApi}/channels/${activeId}/typing`, { thread_root_id: threadRoot }).catch(() => {});
      }, 300);
    }
    const before = value.slice(0, cursor);
    const at = before.lastIndexOf("@");
    if (at < 0) {
      setMentionQuery(null);
      return;
    }
    const previous = at > 0 ? before.charAt(at - 1) : "";
    if (previous && /[\w.@-]/.test(previous)) {
      setMentionQuery(null);
      return;
    }
    const query = before.slice(at + 1);
    if (/\s/.test(query)) {
      setMentionQuery(null);
      return;
    }
    setMentionStart(at);
    setMentionQuery(query);
  };

  const insertMention = (user: UserHit) => {
    const el = composer.current;
    if (!el || mentionStart === null) return;
    const cursor = el.selectionStart;
    const next = `${text.slice(0, mentionStart)}@${user.username} ${text.slice(cursor)}`;
    const position = mentionStart + user.username.length + 2;
    setText(next);
    setMentionQuery(null);
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(position, position);
    });
  };

  const toggleReaction = async (messageId: number, emoji: string) => {
    try {
      await api.post(`${chatApi}/messages/${messageId}/react`, { emoji });
      await client.invalidateQueries({ queryKey: ["chat", "messages", activeId] });
      if (threadRoot) await client.invalidateQueries({ queryKey: ["chat", "thread", threadRoot] });
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const openThread = (messageId: number) => {
    setThreadRoot(messageId);
    setRightPanel("thread");
  };

  const startEdit = (message: Message) => {
    setEditingId(message.id);
    setText(message.message);
    setMentionQuery(null);
    requestAnimationFrame(() => composer.current?.focus());
  };

  const cancelEdit = () => {
    setEditingId(null);
    setText(activeId ? loadDraft(activeId) : "");
  };

  const removeMessage = async (messageId: number) => {
    await api.del(`${chatApi}/messages/${messageId}`);
    await client.invalidateQueries({ queryKey: ["chat"] });
    toast(t("Message deleted"));
  };

  const pin = async (message: Message) => {
    try {
      await api.post(`${chatApi}/messages/${message.id}/pin`, { pinned: !message.is_pinned });
      await client.invalidateQueries({ queryKey: ["chat"] });
      toast(message.is_pinned ? t("Message unpinned") : t("Message pinned"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const send = async () => {
    if (!activeId) return;
    const trimmed = text.trim();
    if (editingId) {
      try {
        await api.patch(`${chatApi}/messages/${editingId}`, { message: trimmed });
        setEditingId(null);
        setText("");
        if (activeId) saveDraft(activeId, "");
        await client.invalidateQueries({ queryKey: ["chat", "messages", activeId] });
        toast(t("Message saved"));
      } catch (e) {
        toast((e as Error).message, { tone: "bad" });
      }
      return;
    }
    if (!trimmed && pendingFiles.length === 0) return;
    try {
      let uploaded: UploadedAttachment[] = [];
      if (pendingFiles.length) {
        const form = new FormData();
        for (const file of pendingFiles) form.append("files", file);
        const reply = await api.post<UploadReply>(`${chatApi}/channels/${activeId}/attachments`, form);
        uploaded = reply.attachments || [];
      }
      const payload: Record<string, unknown> = { message: trimmed };
      if (uploaded.length) payload.attachments = uploaded;
      if (threadRoot !== null) payload.thread_root_id = threadRoot;
      const reply = await api.post<PostReply>(`${chatApi}/channels/${activeId}/messages`, payload);
      setText("");
      setPendingFiles([]);
      saveDraft(activeId, "");
      if (reply.ephemeral && reply.message && typeof reply.message === "object" && "text" in reply.message) {
        const note = reply.message.text;
        if (typeof note === "string" && note) toast(note);
      }
      await client.invalidateQueries({ queryKey: ["chat"] });
      if (threadRoot !== null) await client.invalidateQueries({ queryKey: ["chat", "thread", threadRoot] });
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const onComposerKey = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (mentionQuery !== null && mentionUsers.length > 0) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setMentionIndex((index) => Math.min(index + 1, mentionUsers.length - 1));
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setMentionIndex((index) => Math.max(index - 1, 0));
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        const picked = mentionUsers[mentionIndex];
        if (picked) insertMention(picked);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setMentionQuery(null);
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void send();
      return;
    }
    if (event.key === "ArrowUp" && !text && activeId) {
      const mine = [...mainMessages].reverse().find((m) => m.user_id === me.user.id && !m.is_deleted);
      if (mine) startEdit(mine);
    }
  };

  const addFiles = (files: File[]) => {
    setPendingFiles((old) => [...old, ...files].slice(0, 10));
  };

  const createChannel = async (values: Values) => {
    const reply = await api.post<CreatedReply>(`${chatApi}/channels`, {
      name: String(values.name || ""),
      description: values.description ? String(values.description) : null,
      is_private: Boolean(values.is_private),
    });
    setCreateOpen(false);
    await client.invalidateQueries({ queryKey: ["chat", "channels"] });
    toast(t("Channel created"));
    selectChannel(reply.channel.id);
  };

  const joinChannel = async (id: number) => {
    try {
      await api.post(`${chatApi}/channels/${id}/join`);
      await client.invalidateQueries({ queryKey: ["chat"] });
      toast(t("Joined the channel"));
      setBrowseOpen(false);
      selectChannel(id);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const startDm = async (userId: number) => {
    try {
      const reply = await api.post<DmReply>(`${chatApi}/direct-message/${userId}`);
      setNewOpen(false);
      await client.invalidateQueries({ queryKey: ["chat", "channels"] });
      selectChannel(reply.channel_id);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const activeChannel = detail.data?.channel ?? channels.data?.channels.find((c) => c.id === activeId) ?? null;
  const channelTitle = channelLabel(activeChannel);
  const grouped = useMemo(() => {
    const starred: Channel[] = [];
    const regular: Channel[] = [];
    const dms: Channel[] = [];
    for (const channel of channels.data?.channels ?? []) {
      if (channel.channel_type === "direct" || channel.channel_type === "group_dm") dms.push(channel);
      else if (channel.is_starred) starred.push(channel);
      else regular.push(channel);
    }
    return { starred, regular, dms };
  }, [channels.data]);

  const sidebarRow = (channel: Channel) => {
    const unread = channel.unread_count ?? 0;
    const mentions = channel.mention_count ?? 0;
    const name = channelLabel(channel);
    return (
      <button
        key={channel.id}
        type="button"
        className="chat-row"
        aria-current={channel.id === activeId ? "true" : undefined}
        onClick={() => selectChannel(channel.id)}
      >
        <span className="chat-icon" aria-hidden="true">{channelIcon(channel)}</span>
        {channel.channel_type === "direct" && channel.peer && (
          <span
            className={`chat-dot ${channel.peer.status}`}
            title={statusLabel(channel.peer.status)}
            aria-label={statusLabel(channel.peer.status)}
          />
        )}
        <span className="grow chat-ellipsis" data-raw="">{name}</span>
        {mentions > 0 && <Badge tone="bad">{`@${mentions}`}</Badge>}
        {mentions === 0 && unread > 0 && <Badge tone="info">{unread > 99 ? "99+" : String(unread)}</Badge>}
      </button>
    );
  };

  const channelOption = (channel: Channel) => (
    <option key={channel.id} value={channel.id} data-raw="">{channelLabel(channel)}</option>
  );

  return (
    <Stack gap="large">
      <PageHead title={t("Team Chat")} sub={t("Talk with your team in channels and direct messages")} />
      <ErrorBox error={channels.error ?? detail.error ?? messages.error} retry={() => void client.invalidateQueries({ queryKey: ["chat"] })} />
      <div className="chat-layout" data-active={activeId ? "true" : "false"} data-panel={rightPanel ? "true" : "false"}>
        <aside className="chat-sidebar" aria-label={t("Channels and direct messages")}>
          <div className="row chat-sidebar-head">
            <h2 className="grow">{t("Conversations")}</h2>
            <button type="button" className="icon-btn" aria-label={t("New message")} title={t("New message")} onClick={() => setNewOpen(true)}>✎</button>
            <button type="button" className="icon-btn" aria-label={t("Create channel")} title={t("Create channel")} onClick={() => setCreateOpen(true)}>＋</button>
            <button type="button" className="icon-btn" aria-label={t("Browse channels")} title={t("Browse channels")} onClick={() => setBrowseOpen(true)}>🧭</button>
          </div>
          <label className="field chat-quick">
            <span>{t("Quick switch channel")}</span>
            <select
              aria-label={t("Quick switch channel")}
              value={activeId ?? ""}
              onChange={(e) => {
                if (e.target.value) selectChannel(Number(e.target.value));
              }}
            >
              <option value="">{t("Quick switch…")}</option>
              {(channels.data?.channels ?? []).map(channelOption)}
            </select>
          </label>
          {channels.isPending && <Loading />}
          {channels.data && channels.data.channels.length === 0 && (
            <EmptyState title={t("No conversations yet")} text={t("Start a new message or create a channel to begin")} />
          )}
          {grouped.starred.length > 0 && (
            <section>
              <h3 className="chat-section-title">{t("Starred")}</h3>
              {grouped.starred.map(sidebarRow)}
            </section>
          )}
          <section>
            <h3 className="chat-section-title">{t("Channels")}</h3>
            {grouped.regular.length > 0 ? grouped.regular.map(sidebarRow) : <p className="muted">{t("No starred channels")}</p>}
          </section>
          <section>
            <h3 className="chat-section-title">{t("Direct Messages")}</h3>
            {grouped.dms.length > 0 ? grouped.dms.map(sidebarRow) : <p className="muted">{t("No direct messages yet")}</p>}
          </section>
        </aside>

        {activeId && activeChannel ? (
          <main
            className="chat-main"
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => {
              e.preventDefault();
              if (e.dataTransfer.files.length) addFiles([...e.dataTransfer.files]);
            }}
          >
            <header className="chat-head">
              <button type="button" className="btn quiet small chat-back" onClick={backToList}>{t("Channels")}</button>
              <div className="grow">
                <h2 className="chat-title"><span aria-hidden="true">{channelIcon(activeChannel)}</span> <span data-raw="">{channelTitle}</span></h2>
                {(activeChannel.topic || activeChannel.description) && (
                  <p className="muted chat-ellipsis" data-raw="">{activeChannel.topic || activeChannel.description}</p>
                )}
              </div>
              <button
                type="button"
                className="icon-btn"
                aria-label={t("Search")}
                title={t("Search")}
                onClick={() => setRightPanel(rightPanel === "search" ? null : "search")}
              >
                🔍
              </button>
              <button
                type="button"
                className="icon-btn"
                aria-label={t("Channel info")}
                title={t("Channel info")}
                onClick={() => setRightPanel(rightPanel === "info" ? null : "info")}
              >
                ℹ
              </button>
            </header>

            {rightPanel === "search" && (
              <div className="chat-search-box">
                <form
                  className="row"
                  onSubmit={(e) => {
                    e.preventDefault();
                    setSearchFor(searchText.trim());
                  }}
                >
                  <label className="field grow">
                    <span>{t("Search messages")}</span>
                    <input type="search" value={searchText} onChange={(e) => setSearchText(e.target.value)} aria-label={t("Search messages")} />
                  </label>
                  <Button type="submit" small variant="primary">{t("Search")}</Button>
                </form>
                {searchResults.isFetching && <Loading />}
                <ErrorBox error={searchResults.error} />
                {searchResults.data && searchResults.data.results.length === 0 && (
                  <p className="muted">{t("Nothing found")}</p>
                )}
                {searchResults.data && searchResults.data.results.length > 0 && (
                  <ul className="chat-search-results">
                    {searchResults.data.results.map((result) => (
                      <li key={result.id}>
                        <button type="button" className="chat-row" onClick={() => selectChannel(result.channel_id)}>
                          <span className="grow">
                            <MessageHeader message={result} />
                            <MessageBody message={result} />
                          </span>
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}

            <div className="chat-messages" tabIndex={0} aria-label={t("Messages")}>
              {messages.isPending && <Loading />}
              {messages.data && mainMessages.length === 0 && (
                <p className="chat-empty">{t("No messages yet — say hello!")}</p>
              )}
              {mainMessages.length > 0 && (
                <div className="row">
                  <Button small onClick={() => void loadOlder()}>{t("Load older messages")}</Button>
                </div>
              )}
              {mainMessages.map((message, index) => {
                const previous = index > 0 ? mainMessages[index - 1] : null;
                const newDay = !previous || dayOf(previous.created_at) !== dayOf(message.created_at);
                const name = message.display_name || message.username || t("User");
                const mine = message.user_id === me.user.id;
                const canManage = Boolean(activeChannel.is_admin || me.user.is_admin);
                return (
                  <div key={message.id}>
                    {newDay && (
                      <div className="chat-day" role="separator">
                        <DateText value={dayOf(message.created_at)} />
                      </div>
                    )}
                    <article className="chat-msg" data-message-id={message.id}>
                      <Avatar name={name} src={message.avatar_url} size={32} />
                      <div className="chat-msg-body">
                        <MessageHeader message={message} />
                        <MessageBody message={message} />
                        <MessageAttachments message={message} />
                        {!message.is_deleted && Object.keys(message.reactions).length > 0 && (
                          <div className="chat-reactions">
                            {Object.entries(message.reactions).map(([emoji, bucket]) => (
                              <button
                                key={emoji}
                                type="button"
                                className="chat-reaction"
                                aria-pressed={bucket.me}
                                aria-label={tn("{emoji} reaction, {count}", "{emoji} reaction, {count}", bucket.count, { emoji, count: bucket.count })}
                                onClick={() => void toggleReaction(message.id, emoji)}
                              >
                                <span data-raw="">{emoji}</span>
                                <span>{bucket.count}</span>
                              </button>
                            ))}
                          </div>
                        )}
                        {!message.is_deleted && (
                          <div className="chat-msg-actions">
                            <details className="columns chat-react-picker">
                              <summary className="icon-btn" aria-label={t("React")} title={t("React")}>😀</summary>
                              <div className="menu-list chat-emoji-menu">
                                {EMOJIS.map((emoji) => (
                                  <button
                                    key={emoji}
                                    type="button"
                                    className="icon-btn"
                                    data-raw=""
                                    onClick={() => void toggleReaction(message.id, emoji)}
                                  >
                                    {emoji}
                                  </button>
                                ))}
                              </div>
                            </details>
                            <button type="button" className="icon-btn" aria-label={t("Thread")} title={t("Thread")} onClick={() => openThread(message.id)}>💬</button>
                            {mine && (
                              <>
                                <Button small variant="quiet" onClick={() => startEdit(message)}>{t("Edit")}</Button>
                                <DeleteButton label={t("Delete")} onDelete={() => removeMessage(message.id)} />
                              </>
                            )}
                            {canManage && (
                              <Button small variant="quiet" onClick={() => void pin(message)}>
                                {message.is_pinned ? t("Unpin") : t("Pin")}
                              </Button>
                            )}
                          </div>
                        )}
                        {message.reply_count > 0 && (
                          <button type="button" className="link-btn" onClick={() => openThread(message.id)}>
                            {tn("{count} reply", "{count} replies", message.reply_count)}
                          </button>
                        )}
                      </div>
                    </article>
                  </div>
                );
              })}
            </div>

            <div className="chat-composer">
              <div className="chat-typing" aria-live="polite">
                {typingUsers.length > 0 && (
                  <>
                    <span data-raw="">{typingUsers.map((u) => u.display_name).join(", ")}</span>{" "}
                    <span>{typingUsers.length === 1 ? t("is typing…") : t("are typing…")}</span>
                  </>
                )}
              </div>
              {threadRoot !== null && (
                <div className="row chat-thread-banner">
                  <span className="grow">{t("Replying in thread")}</span>
                  <Button small onClick={() => setThreadRoot(null)}>{t("Stop replying")}</Button>
                </div>
              )}
              {editingId !== null && (
                <div className="row chat-thread-banner">
                  <span className="grow">{t("Editing a message")}</span>
                  <Button small onClick={cancelEdit}>{t("Cancel")}</Button>
                </div>
              )}
              {pendingFiles.length > 0 && (
                <div className="row chat-pending">
                  {pendingFiles.map((file, index) => (
                    <span key={`${file.name}-${index}`} className="chip" data-raw="">
                      {file.name}
                      <button
                        type="button"
                        aria-label={t("Remove {name}", { name: file.name })}
                        onClick={() => setPendingFiles((old) => old.filter((_, i) => i !== index))}
                      >
                        ✕
                      </button>
                    </span>
                  ))}
                </div>
              )}
              {mentionQuery !== null && mentionUsers.length > 0 && (
                <ul className="chat-mention-menu" role="listbox" aria-label={t("People")}>
                  {mentionUsers.map((user, index) => (
                    <li
                      key={user.id}
                      role="option"
                      aria-selected={index === mentionIndex}
                      onMouseDown={(e) => {
                        e.preventDefault();
                        insertMention(user);
                      }}
                    >
                      <Avatar name={user.display_name} src={user.avatar_url} size={22} />
                      <span data-raw="">{user.display_name}</span>
                      <span className="muted" data-raw="">@{user.username}</span>
                    </li>
                  ))}
                </ul>
              )}
              <div className="chat-composer-row">
                <label className="sr-only" htmlFor="chat-composer">{t("Message")}</label>
                <textarea
                  id="chat-composer"
                  ref={composer}
                  rows={2}
                  value={text}
                  placeholder={t("Message… (@mention, drag files)")}
                  onChange={(e: ChangeEvent<HTMLTextAreaElement>) =>
                    changeText(e.target.value, e.target.selectionStart ?? e.target.value.length)
                  }
                  onKeyDown={onComposerKey}
                />
                <input
                  ref={attachInput}
                  className="sr-only"
                  type="file"
                  multiple
                  aria-label={t("Attach files")}
                  onChange={(e) => {
                    if (e.target.files?.length) addFiles([...e.target.files]);
                    e.target.value = "";
                  }}
                />
                <div className="row chat-composer-buttons">
                  <button
                    type="button"
                    className="icon-btn"
                    aria-label={t("Attach files")}
                    title={t("Attach files")}
                    onClick={() => attachInput.current?.click()}
                  >
                    📎
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    aria-label={t("Emoji")}
                    title={t("Emoji")}
                    aria-expanded={emojiOpen}
                    onClick={() => setEmojiOpen(!emojiOpen)}
                  >
                    😊
                  </button>
                  <Button variant="primary" onClick={() => void send()}>{editingId !== null ? t("Save") : t("Send")}</Button>
                </div>
              </div>
              {emojiOpen && (
                <div className="chat-emoji-row" role="group" aria-label={t("Emoji")}>
                  {EMOJIS.map((emoji) => (
                    <button
                      key={emoji}
                      type="button"
                      className="icon-btn"
                      data-raw=""
                      onClick={() => {
                        setText((old) => old + emoji);
                        setEmojiOpen(false);
                        composer.current?.focus();
                      }}
                    >
                      {emoji}
                    </button>
                  ))}
                </div>
              )}
            </div>
          </main>
        ) : (
          <section className="chat-main">
            {!activeId && (
              <EmptyState
                title={t("Select a channel to start chatting")}
                text={t("Use the sidebar or start a new direct message.")}
              />
            )}
            {activeId && messages.isPending && <Loading />}
          </section>
        )}

        {activeId && rightPanel && (
          <aside className="chat-side" aria-label={t("Channel details")}>
            <div className="row between chat-side-head">
              <h2>
                {rightPanel === "thread" && t("Thread")}
                {rightPanel === "info" && t("Channel info")}
                {rightPanel === "search" && t("Search")}
              </h2>
              <button type="button" className="icon-btn" aria-label={t("Close")} title={t("Close")} onClick={() => setRightPanel(null)}>✕</button>
            </div>
            {rightPanel === "thread" && (
              <div className="chat-panel">
                <ErrorBox error={thread.error} />
                {thread.isPending && <Loading />}
                {(thread.data?.messages ?? []).map((message) => (
                  <article key={message.id} className="chat-thread-msg">
                    <MessageHeader message={message} />
                    <MessageBody message={message} />
                    <MessageAttachments message={message} />
                  </article>
                ))}
              </div>
            )}
            {rightPanel === "info" && detail.data && (
              <div className="chat-panel stack small">
                <Row between>
                  <span>{t("Starred")}</span>
                  <Button
                    small
                    aria-pressed={Boolean(detail.data.channel.membership?.is_starred)}
                    onClick={async () => {
                      try {
                        await api.post(`${chatApi}/channels/${activeId}/star`, {
                          starred: !detail.data?.channel.membership?.is_starred,
                        });
                        await client.invalidateQueries({ queryKey: ["chat"] });
                      } catch (e) {
                        toast((e as Error).message, { tone: "bad" });
                      }
                    }}
                  >
                    {detail.data.channel.membership?.is_starred ? t("Unstar") : t("Star")}
                  </Button>
                </Row>
                <label className="field">
                  <span>{t("Notifications")}</span>
                  <select
                    value={detail.data.channel.membership?.notification_level ?? "all"}
                    onChange={async (e) => {
                      try {
                        await api.post(`${chatApi}/channels/${activeId}/notifications`, { level: e.target.value });
                        await client.invalidateQueries({ queryKey: ["chat"] });
                      } catch (error) {
                        toast((error as Error).message, { tone: "bad" });
                      }
                    }}
                  >
                    <option value="all">{t("All messages")}</option>
                    <option value="mentions">{t("Only mentions")}</option>
                    <option value="none">{t("Nothing")}</option>
                  </select>
                </label>
                <h3>{tn("{count} member", "{count} members", detail.data.members.length)}</h3>
                <ul className="chat-members">
                  {detail.data.members.map((member) => <MemberRow key={member.user_id} member={member} />)}
                </ul>
                {detail.data.pinned.length > 0 && (
                  <>
                    <h3>{t("Pinned messages")}</h3>
                    <div className="stack small">
                      {detail.data.pinned.map((message) => (
                        <div key={message.id} className="chat-pinned">
                          <MessageHeader message={message} />
                          <MessageBody message={message} />
                        </div>
                      ))}
                    </div>
                  </>
                )}
                {activeChannel && activeChannel.channel_type !== "direct" && activeChannel.channel_type !== "group_dm" && (
                  <Row>
                    <Button
                      small
                      onClick={async () => {
                        try {
                          await api.post(`${chatApi}/channels/${activeId}/leave`);
                          await client.invalidateQueries({ queryKey: ["chat", "channels"] });
                          backToList();
                        } catch (e) {
                          toast((e as Error).message, { tone: "bad" });
                        }
                      }}
                    >
                      {t("Leave channel")}
                    </Button>
                    {(activeChannel.is_admin || me.user.is_admin) && (
                      <Button small variant="danger" onClick={() => setArchiveOpen(true)}>{t("Archive channel")}</Button>
                    )}
                  </Row>
                )}
              </div>
            )}
          </aside>
        )}
      </div>

      <Dialog open={createOpen} title={t("Create Channel")} onClose={() => setCreateOpen(false)}>
        <Form
          fields={[
            { name: "name", label: t("Channel Name"), type: "text", required: true, placeholder: "general" },
            { name: "description", label: t("Description"), type: "textarea" },
            { name: "is_private", label: t("Private channel"), type: "switch" },
          ]}
          submitLabel={t("Create")}
          cancelLabel={t("Cancel")}
          onCancel={() => setCreateOpen(false)}
          onSubmit={createChannel}
        />
      </Dialog>

      <Dialog open={browseOpen} title={t("Browse channels")} onClose={() => setBrowseOpen(false)}>
        <ErrorBox error={browse.error} retry={() => void browse.refetch()} />
        {browse.isPending && <Loading />}
        {browse.data && browse.data.channels.length === 0 && <p className="muted">{t("No public channels")}</p>}
        <ul className="chat-browse">
          {(browse.data?.channels ?? []).map((channel) => (
            <li key={channel.id} className="row between chat-browse-row">
              <div className="grow">
                <strong><span aria-hidden="true">#</span> <span data-raw="">{channel.name}</span></strong>
                {channel.description && <p className="muted" data-raw="">{channel.description}</p>}
              </div>
              {channel.is_member ? (
                <Badge tone="good">{t("Joined")}</Badge>
              ) : (
                <Button small variant="primary" onClick={() => void joinChannel(channel.id)}>{t("Join")}</Button>
              )}
            </li>
          ))}
        </ul>
      </Dialog>

      <NewMessageDialog
        open={newOpen}
        users={allUsers.data?.users ?? []}
        loading={allUsers.isPending}
        error={allUsers.error}
        onClose={() => setNewOpen(false)}
        onDirect={(id) => void startDm(id)}
        onGroup={async (ids, name) => {
          try {
            const reply = await api.post<DmReply>(`${chatApi}/group-dm`, { user_ids: ids, name });
            setNewOpen(false);
            await client.invalidateQueries({ queryKey: ["chat", "channels"] });
            selectChannel(reply.channel_id);
          } catch (e) {
            toast((e as Error).message, { tone: "bad" });
          }
        }}
      />

      <ConfirmDelete
        open={archiveOpen}
        title={t("Archive channel")}
        lost={t("The channel is closed for new messages. You can still read its messages.")}
        label={t("Archive")}
        onClose={() => setArchiveOpen(false)}
        onDelete={async () => {
          await api.post(`${chatApi}/channels/${activeId}/archive`, { archived: true });
          await client.invalidateQueries({ queryKey: ["chat"] });
          backToList();
          toast(t("Channel archived"));
        }}
      />
    </Stack>
  );
}

function DeleteButton({ label, onDelete }: { label: string; onDelete: () => Promise<void> }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button small variant="quiet" onClick={() => setOpen(true)}>{label}</Button>
      <ConfirmDelete
        open={open}
        title={t("Delete this message?")}
        lost={t("The message is removed from the channel for everyone.")}
        onClose={() => setOpen(false)}
        onDelete={onDelete}
      />
    </>
  );
}

function NewMessageDialog({
  open,
  users,
  loading,
  error,
  onClose,
  onDirect,
  onGroup,
}: {
  open: boolean;
  users: UserHit[];
  loading: boolean;
  error: unknown;
  onClose: () => void;
  onDirect: (userId: number) => void;
  onGroup: (ids: number[], name: string | null) => Promise<void> | void;
}) {
  const [search, setSearch] = useState("");
  const [chosen, setChosen] = useState<number[]>([]);
  const [groupName, setGroupName] = useState("");
  const shown = users.filter((user) => {
    const needle = search.trim().toLowerCase();
    return !needle || user.username.toLowerCase().includes(needle) || user.display_name.toLowerCase().includes(needle);
  });
  return (
    <Dialog open={open} title={t("New message")} onClose={onClose}>
      <Stack gap="small">
        <label className="field">
          <span>{t("Search people")}</span>
          <input type="search" value={search} onChange={(e) => setSearch(e.target.value)} aria-label={t("Search people")} />
        </label>
        <ErrorBox error={error} />
        {loading && <Loading />}
        {!loading && shown.length === 0 && <p className="muted">{t("No people found")}</p>}
        <ul className="chat-people">
          {shown.map((user) => (
            <li key={user.id} className="row chat-person">
              <input
                type="checkbox"
                aria-label={t("Add {name} to a group", { name: user.display_name })}
                checked={chosen.includes(user.id)}
                onChange={(e) =>
                  setChosen((old) => (e.target.checked ? [...old, user.id] : old.filter((id) => id !== user.id)))
                }
              />
              <Avatar name={user.display_name} src={user.avatar_url} size={28} />
              <span className="grow">
                <Data>{user.display_name}</Data> <span className="muted" data-raw="">@{user.username}</span>
              </span>
              <Button small onClick={() => onDirect(user.id)}>{t("Message")}</Button>
            </li>
          ))}
        </ul>
        {users.length > 0 && (
          <div className="stack small chat-group-dm">
            <label className="field">
              <span>{t("Group name")}</span>
              <input type="text" value={groupName} onChange={(e) => setGroupName(e.target.value)} aria-label={t("Group name")} />
            </label>
            <Button
              variant="primary"
              disabled={chosen.length < 2}
              onClick={() => void onGroup(chosen, groupName.trim() || null)}
            >
              {t("Create group message")}
            </Button>
          </div>
        )}
      </Stack>
    </Dialog>
  );
}
