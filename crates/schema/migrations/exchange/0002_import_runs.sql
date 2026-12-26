CREATE TABLE exchange_import_uploads (
    id TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id),
    file_name TEXT NOT NULL,
    kind TEXT NOT NULL,
    headers TEXT NOT NULL, -- json array of text
    rows TEXT NOT NULL, -- json array of arrays of text
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_exchange_import_uploads_user_id ON exchange_import_uploads (user_id);

CREATE TABLE exchange_import_runs (
    import_id INTEGER PRIMARY KEY REFERENCES data_imports(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    import_type TEXT NOT NULL,
    undone_at TEXT -- instant
) STRICT;
CREATE INDEX ix_exchange_import_runs_user_id ON exchange_import_runs (user_id);

CREATE TABLE exchange_import_changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    import_id INTEGER NOT NULL REFERENCES data_imports(id) ON DELETE CASCADE,
    entity_type TEXT NOT NULL, -- client, contact, project, task, user, time_entry, expense
    entity_id INTEGER NOT NULL,
    action TEXT NOT NULL DEFAULT 'created', -- created or updated
    before_json TEXT, -- json of the old values for an update
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_exchange_import_changes_import_id ON exchange_import_changes (import_id);
