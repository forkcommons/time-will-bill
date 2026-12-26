CREATE TABLE calendar_integrations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    provider TEXT NOT NULL,
    access_token TEXT NOT NULL,
    refresh_token TEXT,
    token_expires_at TEXT, -- instant
    calendar_id TEXT,
    calendar_name TEXT,
    sync_settings TEXT NOT NULL, -- json
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    last_sync_at TEXT, -- instant
    last_sync_status TEXT,
    last_sync_error TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_calendar_integrations_is_active ON calendar_integrations (is_active);
CREATE INDEX ix_calendar_integrations_provider ON calendar_integrations (provider);
CREATE INDEX ix_calendar_integrations_user_id ON calendar_integrations (user_id);

CREATE TABLE calendar_sync_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    integration_id INTEGER NOT NULL REFERENCES calendar_integrations(id),
    event_type TEXT NOT NULL,
    time_entry_id INTEGER REFERENCES time_entries(id),
    calendar_event_id TEXT,
    direction TEXT NOT NULL,
    status TEXT NOT NULL,
    error_message TEXT,
    created_at TEXT NOT NULL, -- instant
    synced_at TEXT -- instant
) STRICT;
CREATE INDEX ix_calendar_sync_events_calendar_event_id ON calendar_sync_events (calendar_event_id);
CREATE INDEX ix_calendar_sync_events_event_type ON calendar_sync_events (event_type);
CREATE INDEX ix_calendar_sync_events_integration_id ON calendar_sync_events (integration_id);
CREATE INDEX ix_calendar_sync_events_status ON calendar_sync_events (status);
CREATE INDEX ix_calendar_sync_events_time_entry_id ON calendar_sync_events (time_entry_id);
