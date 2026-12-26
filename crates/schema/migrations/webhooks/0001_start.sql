CREATE TABLE webhooks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    url TEXT NOT NULL,
    secret TEXT,
    events TEXT NOT NULL, -- json
    http_method TEXT NOT NULL DEFAULT 'POST',
    content_type TEXT NOT NULL DEFAULT 'application/json',
    headers TEXT, -- json
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    user_id INTEGER NOT NULL REFERENCES users(id),
    max_retries INTEGER NOT NULL DEFAULT 3,
    retry_delay_seconds INTEGER NOT NULL DEFAULT 60,
    timeout_seconds INTEGER NOT NULL DEFAULT 30,
    total_deliveries INTEGER NOT NULL DEFAULT 0,
    successful_deliveries INTEGER NOT NULL DEFAULT 0,
    failed_deliveries INTEGER NOT NULL DEFAULT 0,
    last_delivery_at TEXT, -- instant
    last_success_at TEXT, -- instant
    last_failure_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_webhooks_created_at ON webhooks (created_at);
CREATE INDEX ix_webhooks_is_active ON webhooks (is_active);
CREATE INDEX ix_webhooks_user_id ON webhooks (user_id);

CREATE TABLE webhook_deliveries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    webhook_id INTEGER NOT NULL REFERENCES webhooks(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL,
    event_id TEXT,
    payload TEXT NOT NULL,
    payload_hash TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    attempt_number INTEGER NOT NULL DEFAULT 1,
    response_status_code INTEGER,
    response_body TEXT,
    response_headers TEXT, -- json
    error_message TEXT,
    error_type TEXT,
    started_at TEXT NOT NULL, -- instant
    completed_at TEXT, -- instant
    duration_ms INTEGER,
    next_retry_at TEXT, -- instant
    retry_count INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX ix_webhook_deliveries_event_type ON webhook_deliveries (event_type);
CREATE INDEX ix_webhook_deliveries_next_retry_at ON webhook_deliveries (next_retry_at);
CREATE INDEX ix_webhook_deliveries_started_at ON webhook_deliveries (started_at);
CREATE INDEX ix_webhook_deliveries_status ON webhook_deliveries (status);
CREATE INDEX ix_webhook_deliveries_webhook_id ON webhook_deliveries (webhook_id);
