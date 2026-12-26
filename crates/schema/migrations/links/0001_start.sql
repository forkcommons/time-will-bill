CREATE TABLE integration_sync_errors (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    connector TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id INTEGER,
    error_message TEXT NOT NULL,
    retry_count INTEGER NOT NULL DEFAULT 0,
    resolved INTEGER NOT NULL DEFAULT 0 CHECK (resolved IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    last_retry_at TEXT -- instant
) STRICT;
CREATE INDEX ix_integration_sync_errors_connector ON integration_sync_errors (connector);
CREATE INDEX ix_integration_sync_errors_entity_id ON integration_sync_errors (entity_id);
CREATE INDEX ix_integration_sync_errors_entity_type ON integration_sync_errors (entity_type);
CREATE INDEX ix_integration_sync_errors_resolved ON integration_sync_errors (resolved);

CREATE TABLE payroll_export_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    columns TEXT NOT NULL, -- json
    grouping TEXT NOT NULL DEFAULT 'week',
    filters TEXT, -- json
    format TEXT NOT NULL DEFAULT 'csv',
    delimiter TEXT NOT NULL DEFAULT ',',
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)), -- bool
    is_builtin INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE integrations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    provider TEXT NOT NULL,
    user_id INTEGER REFERENCES users(id),
    is_global INTEGER NOT NULL DEFAULT 0 CHECK (is_global IN (0,1)), -- bool
    is_active INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0,1)), -- bool
    config TEXT, -- json
    last_sync_at TEXT, -- instant
    last_sync_status TEXT,
    last_error TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
    -- old check: (is_global = 0) OR (is_global = 1 AND user_id IS NULL)
) STRICT;
CREATE INDEX ix_integrations_is_global ON integrations (is_global);
CREATE INDEX ix_integrations_provider ON integrations (provider);
CREATE INDEX ix_integrations_user_id ON integrations (user_id);

CREATE TABLE email_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    thread_id INTEGER NOT NULL REFERENCES email_threads(id) ON DELETE CASCADE,
    external_message_id TEXT NOT NULL,
    from_address TEXT,
    to_addresses TEXT, -- json
    subject TEXT,
    body_text TEXT,
    body_html TEXT,
    sent_at TEXT, -- instant
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_email_messages_external_message_id ON email_messages (external_message_id);
CREATE INDEX ix_email_messages_thread_id ON email_messages (thread_id);

CREATE TABLE integration_credentials (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    integration_id INTEGER NOT NULL REFERENCES integrations(id) ON DELETE CASCADE,
    access_token TEXT,
    refresh_token TEXT,
    token_type TEXT NOT NULL DEFAULT 'Bearer',
    expires_at TEXT, -- instant
    scope TEXT,
    extra_data TEXT, -- json
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_integration_credentials_integration_id ON integration_credentials (integration_id);

CREATE TABLE integration_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    integration_id INTEGER NOT NULL REFERENCES integrations(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL,
    status TEXT NOT NULL,
    message TEXT,
    event_metadata TEXT, -- json
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_integration_events_created_at ON integration_events (created_at);
CREATE INDEX ix_integration_events_integration_id ON integration_events (integration_id);

CREATE TABLE payroll_sync_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL,
    integration_id INTEGER REFERENCES integrations(id) ON DELETE SET NULL,
    period_start TEXT NOT NULL, -- date
    period_end TEXT NOT NULL, -- date
    status TEXT NOT NULL DEFAULT 'pending',
    employee_count INTEGER NOT NULL DEFAULT 0,
    hours_total INTEGER NOT NULL DEFAULT 0, -- dec4
    external_batch_id TEXT,
    error_message TEXT,
    payload_summary TEXT, -- json
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    completed_at TEXT -- instant
) STRICT;

CREATE TABLE activitywatch_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    pattern_type TEXT NOT NULL DEFAULT 'app',
    pattern_value TEXT NOT NULL,
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id),
    tags TEXT, -- json
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    min_duration_seconds INTEGER,
    priority INTEGER NOT NULL DEFAULT 100,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_activitywatch_rules_user_id ON activitywatch_rules (user_id);

CREATE TABLE integration_external_event_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    integration_id INTEGER NOT NULL REFERENCES integrations(id) ON DELETE CASCADE,
    time_entry_id INTEGER NOT NULL REFERENCES time_entries(id) ON DELETE CASCADE,
    external_uid TEXT NOT NULL,
    external_href TEXT,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (integration_id, external_uid)
) STRICT;
CREATE INDEX ix_integration_external_event_links_external_uid ON integration_external_event_links (external_uid);
CREATE INDEX ix_integration_external_event_links_integration_id ON integration_external_event_links (integration_id);
CREATE INDEX ix_integration_external_event_links_time_entry_id ON integration_external_event_links (time_entry_id);
