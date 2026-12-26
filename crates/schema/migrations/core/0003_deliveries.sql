-- What each listener made of each event. An event is done when every listener took it.
CREATE TABLE core_deliveries (
    event_id INTEGER NOT NULL REFERENCES core_events (id) ON DELETE CASCADE,
    listener TEXT NOT NULL, -- "area:pattern"
    attempts INTEGER NOT NULL DEFAULT 0,
    next_try_at TEXT, -- instant; NULL: at once
    done_at TEXT, -- instant
    given_up_at TEXT, -- instant
    last_error TEXT,
    PRIMARY KEY (event_id, listener)
) STRICT;
CREATE INDEX ix_core_deliveries_open ON core_deliveries (listener, event_id)
    WHERE done_at IS NULL AND given_up_at IS NULL;
