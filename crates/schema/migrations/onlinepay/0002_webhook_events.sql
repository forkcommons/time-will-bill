-- One row per webhook event already counted, so a repeated delivery counts once.
CREATE TABLE onlinepay_webhook_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    event_key TEXT NOT NULL UNIQUE,
    gateway_id INTEGER NOT NULL REFERENCES payment_gateways(id),
    provider TEXT NOT NULL,
    event_type TEXT,
    received_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_onlinepay_webhook_events_gateway_id ON onlinepay_webhook_events (gateway_id);
