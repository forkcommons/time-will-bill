CREATE TABLE chat_typing (
    channel_id INTEGER NOT NULL REFERENCES chat_channels(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    thread_root_id INTEGER,
    updated_at TEXT NOT NULL, -- instant
    PRIMARY KEY (channel_id, user_id)
) STRICT;
CREATE INDEX ix_chat_typing_channel_id ON chat_typing (channel_id);
