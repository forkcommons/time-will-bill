CREATE TABLE push_subscriptions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    endpoint TEXT NOT NULL,
    keys TEXT NOT NULL, -- json
    device_token TEXT,
    platform TEXT,
    user_agent TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    last_used_at TEXT -- instant
) STRICT;
CREATE INDEX ix_push_subscriptions_device_token ON push_subscriptions (device_token);
CREATE INDEX ix_push_subscriptions_user_id ON push_subscriptions (user_id);
