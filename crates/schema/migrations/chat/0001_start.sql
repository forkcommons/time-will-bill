CREATE TABLE chat_channels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    topic TEXT,
    channel_type TEXT NOT NULL DEFAULT 'public',
    created_by INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0,1)), -- bool
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)), -- bool
    auto_created_for TEXT,
    direct_key TEXT UNIQUE,
    last_message_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_chat_channels_direct_key ON chat_channels (direct_key);
CREATE INDEX ix_chat_channels_last_message_at ON chat_channels (last_message_at);
CREATE INDEX ix_chat_channels_project_id ON chat_channels (project_id);
CREATE INDEX ix_chat_channels_type ON chat_channels (channel_type);

CREATE TABLE chat_channel_members (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id INTEGER NOT NULL REFERENCES chat_channels(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    is_admin INTEGER NOT NULL DEFAULT 0 CHECK (is_admin IN (0,1)), -- bool
    notifications_enabled INTEGER NOT NULL DEFAULT 1 CHECK (notifications_enabled IN (0,1)), -- bool
    notification_level TEXT NOT NULL DEFAULT 'all',
    muted_until TEXT, -- instant
    is_starred INTEGER NOT NULL DEFAULT 0 CHECK (is_starred IN (0,1)), -- bool
    joined_at TEXT NOT NULL, -- instant
    last_read_at TEXT, -- instant
    last_read_message_id INTEGER,
    UNIQUE (channel_id, user_id)
) STRICT;
CREATE INDEX ix_chat_channel_members_channel_id ON chat_channel_members (channel_id);
CREATE INDEX ix_chat_channel_members_channel_user ON chat_channel_members (channel_id, user_id);
CREATE INDEX ix_chat_channel_members_user_id ON chat_channel_members (user_id);

CREATE TABLE chat_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id INTEGER NOT NULL REFERENCES chat_channels(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    message TEXT NOT NULL,
    message_type TEXT NOT NULL DEFAULT 'text',
    attachment_url TEXT,
    attachment_filename TEXT,
    attachment_size INTEGER,
    reply_to_id INTEGER REFERENCES chat_messages(id),
    thread_root_id INTEGER REFERENCES chat_messages(id),
    reply_count INTEGER NOT NULL DEFAULT 0,
    last_reply_at TEXT, -- instant
    mentions TEXT, -- json
    reactions TEXT, -- json
    meta TEXT, -- json
    is_edited INTEGER NOT NULL DEFAULT 0 CHECK (is_edited IN (0,1)), -- bool
    is_deleted INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0,1)), -- bool
    deleted_at TEXT, -- instant
    edited_at TEXT, -- instant
    is_pinned INTEGER NOT NULL DEFAULT 0 CHECK (is_pinned IN (0,1)), -- bool
    pinned_by INTEGER REFERENCES users(id),
    pinned_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_chat_messages_channel_created ON chat_messages (channel_id, created_at);
CREATE INDEX ix_chat_messages_channel_id ON chat_messages (channel_id);
CREATE INDEX ix_chat_messages_channel_thread_id ON chat_messages (channel_id, thread_root_id, id);
CREATE INDEX ix_chat_messages_created_at ON chat_messages (created_at);
CREATE INDEX ix_chat_messages_thread_root_id ON chat_messages (thread_root_id);
CREATE INDEX ix_chat_messages_user_id ON chat_messages (user_id);

CREATE TABLE chat_attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES chat_messages(id),
    storage_path TEXT NOT NULL,
    filename TEXT NOT NULL,
    size INTEGER,
    mime_type TEXT,
    width INTEGER,
    height INTEGER,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_chat_attachments_message_id ON chat_attachments (message_id);

CREATE TABLE chat_message_reactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES chat_messages(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    emoji TEXT NOT NULL,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (message_id, user_id, emoji)
) STRICT;
CREATE INDEX ix_chat_message_reactions_message_id ON chat_message_reactions (message_id);
CREATE INDEX ix_chat_message_reactions_user_id ON chat_message_reactions (user_id);

CREATE TABLE chat_read_receipts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES chat_messages(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    read_at TEXT NOT NULL, -- instant
    UNIQUE (message_id, user_id)
) STRICT;
CREATE INDEX ix_chat_read_receipts_message_id ON chat_read_receipts (message_id);
CREATE INDEX ix_chat_read_receipts_user_id ON chat_read_receipts (user_id);
