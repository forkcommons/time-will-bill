CREATE TABLE zapier_hooks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    event TEXT NOT NULL,
    target_url TEXT NOT NULL,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (event, target_url)
) STRICT;
CREATE INDEX ix_zapier_hooks_event ON zapier_hooks(event);
CREATE INDEX ix_zapier_hooks_user_id ON zapier_hooks(user_id);
