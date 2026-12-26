CREATE TABLE custom_report_configs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    owner_id INTEGER NOT NULL REFERENCES users(id),
    report_type TEXT NOT NULL,
    builder_config TEXT NOT NULL, -- json
    layout_config TEXT, -- json
    scope TEXT NOT NULL DEFAULT 'private',
    shared_with TEXT, -- json
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_custom_report_configs_owner_id ON custom_report_configs (owner_id);

CREATE TABLE saved_report_views (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    owner_id INTEGER NOT NULL REFERENCES users(id),
    scope TEXT NOT NULL DEFAULT 'private',
    config_json TEXT NOT NULL,
    iterative_report_generation INTEGER NOT NULL DEFAULT 0 CHECK (iterative_report_generation IN (0,1)), -- bool
    iterative_custom_field_name TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_saved_report_views_owner_id ON saved_report_views (owner_id);

CREATE TABLE shared_report_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    token TEXT NOT NULL UNIQUE,
    saved_view_id INTEGER NOT NULL REFERENCES saved_report_views(id),
    report_name TEXT,
    report_config_snapshot TEXT NOT NULL,
    created_by_id INTEGER NOT NULL REFERENCES users(id),
    expires_at TEXT, -- instant
    password_hash TEXT,
    view_count INTEGER NOT NULL DEFAULT 0,
    last_accessed_at TEXT, -- instant
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_shared_report_links_created_by_id ON shared_report_links (created_by_id);
CREATE INDEX ix_shared_report_links_expires_at ON shared_report_links (expires_at);
CREATE INDEX ix_shared_report_links_is_active ON shared_report_links (is_active);
CREATE INDEX ix_shared_report_links_saved_view_id ON shared_report_links (saved_view_id);
CREATE UNIQUE INDEX ix_shared_report_links_token ON shared_report_links (token);
