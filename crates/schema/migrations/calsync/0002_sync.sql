CREATE TABLE calendar_proposals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    integration_id INTEGER NOT NULL REFERENCES calendar_integrations(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    provider TEXT NOT NULL,
    external_id TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT,
    location TEXT,
    start_time TEXT NOT NULL, -- instant
    end_time TEXT NOT NULL, -- instant
    all_day INTEGER NOT NULL DEFAULT 0 CHECK (all_day IN (0,1)), -- bool
    status TEXT NOT NULL DEFAULT 'proposed',
    time_entry_id INTEGER REFERENCES time_entries(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (integration_id, external_id)
) STRICT;
CREATE INDEX ix_calendar_proposals_integration_id ON calendar_proposals (integration_id);
CREATE INDEX ix_calendar_proposals_status ON calendar_proposals (status);
CREATE INDEX ix_calendar_proposals_user_id ON calendar_proposals (user_id);
CREATE INDEX ix_calendar_proposals_time_entry_id ON calendar_proposals (time_entry_id);

CREATE TABLE calendar_event_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    integration_id INTEGER NOT NULL REFERENCES calendar_integrations(id) ON DELETE CASCADE,
    kind TEXT NOT NULL, -- time_entry | leave | calendar_event
    local_id INTEGER NOT NULL,
    external_id TEXT NOT NULL,
    external_href TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (integration_id, kind, local_id)
) STRICT;
CREATE INDEX ix_calendar_event_links_integration_id ON calendar_event_links (integration_id);

CREATE TABLE calendar_oauth_states (
    state TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id),
    provider TEXT NOT NULL,
    expires_at TEXT NOT NULL, -- instant
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_calendar_oauth_states_user_id ON calendar_oauth_states (user_id);
