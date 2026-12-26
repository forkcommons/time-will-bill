CREATE TABLE saved_filters (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    scope TEXT NOT NULL DEFAULT 'global',
    payload TEXT NOT NULL, -- json
    is_shared INTEGER NOT NULL DEFAULT 0 CHECK (is_shared IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, name, scope)
) STRICT;
CREATE INDEX ix_saved_filters_user_id ON saved_filters (user_id);
