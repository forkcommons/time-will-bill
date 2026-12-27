-- One open checkout session per bill, so two requests cannot open two sessions for the full
-- amount. The partial unique index makes the reservation safe under concurrent requests.
CREATE TABLE onlinepay_checkout_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    gateway_id INTEGER NOT NULL REFERENCES payment_gateways(id),
    provider TEXT NOT NULL,
    amount INTEGER NOT NULL, -- dec4
    currency TEXT NOT NULL,
    success_url TEXT NOT NULL,
    cancel_url TEXT NOT NULL,
    session_id TEXT,
    url TEXT,
    status TEXT NOT NULL, -- starting, open, failed, expired, paid
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    expires_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_onlinepay_checkout_sessions_open
    ON onlinepay_checkout_sessions (invoice_id)
    WHERE status IN ('starting', 'open');
CREATE INDEX ix_onlinepay_checkout_sessions_invoice_id ON onlinepay_checkout_sessions (invoice_id);
