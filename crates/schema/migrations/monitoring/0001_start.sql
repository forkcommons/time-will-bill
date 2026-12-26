CREATE TABLE monitoring_state (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE monitoring_counters (
    name TEXT NOT NULL,
    labels TEXT NOT NULL, -- canonical JSON object of label names to values
    value INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL, -- instant
    PRIMARY KEY (name, labels)
) STRICT;

CREATE TABLE monitoring_histograms (
    name TEXT NOT NULL,
    labels TEXT NOT NULL, -- canonical JSON object of label names to values
    buckets TEXT NOT NULL, -- JSON array of per-bucket counts, one for each bound plus the +Inf bucket
    bounds TEXT NOT NULL, -- JSON array of the upper bounds, without +Inf
    count INTEGER NOT NULL DEFAULT 0,
    sum REAL NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL, -- instant
    PRIMARY KEY (name, labels)
) STRICT;

CREATE TABLE monitoring_spans (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    trace_id TEXT NOT NULL,
    span_id TEXT NOT NULL,
    parent_span_id TEXT,
    name TEXT NOT NULL,
    start_time TEXT NOT NULL, -- instant
    end_time TEXT, -- instant (null while the span is still running)
    attributes TEXT NOT NULL, -- JSON object
    exported_at TEXT, -- instant
    given_up_at TEXT -- instant
) STRICT;
CREATE INDEX ix_monitoring_spans_open ON monitoring_spans (exported_at, given_up_at);

CREATE TABLE monitoring_errors (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL,
    payload TEXT NOT NULL, -- Sentry event JSON
    created_at TEXT NOT NULL, -- instant
    attempts INTEGER NOT NULL DEFAULT 0,
    last_try_at TEXT, -- instant
    sent_at TEXT, -- instant
    given_up_at TEXT -- instant
) STRICT;
CREATE INDEX ix_monitoring_errors_open ON monitoring_errors (sent_at, given_up_at);

CREATE TABLE monitoring_seen_webhooks (
    delivery_id INTEGER PRIMARY KEY,
    status TEXT NOT NULL
) STRICT;

CREATE TABLE monitoring_event_log (
    event_id INTEGER PRIMARY KEY
) STRICT;
