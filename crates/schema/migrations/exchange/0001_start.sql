CREATE TABLE data_exports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    export_type TEXT NOT NULL,
    export_format TEXT NOT NULL,
    file_path TEXT,
    file_size INTEGER,
    status TEXT NOT NULL DEFAULT 'pending',
    filters TEXT,
    record_count INTEGER DEFAULT 0,
    error_message TEXT,
    created_at TEXT NOT NULL, -- instant
    completed_at TEXT, -- instant
    expires_at TEXT -- instant
) STRICT;
CREATE INDEX ix_data_exports_user_id ON data_exports (user_id);

CREATE TABLE data_imports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    import_type TEXT NOT NULL,
    source_file TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    total_records INTEGER DEFAULT 0,
    successful_records INTEGER DEFAULT 0,
    failed_records INTEGER DEFAULT 0,
    error_log TEXT,
    import_summary TEXT,
    started_at TEXT NOT NULL, -- instant
    completed_at TEXT -- instant
) STRICT;
CREATE INDEX ix_data_imports_user_id ON data_imports (user_id);
