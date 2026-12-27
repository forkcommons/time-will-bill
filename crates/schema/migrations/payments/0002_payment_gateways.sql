CREATE TABLE IF NOT EXISTS payment_gateways (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    provider TEXT NOT NULL,
    config TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    is_test_mode INTEGER NOT NULL DEFAULT 0 CHECK (is_test_mode IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX IF NOT EXISTS ix_payment_gateways_is_active ON payment_gateways (is_active);
CREATE UNIQUE INDEX IF NOT EXISTS ix_payment_gateways_name ON payment_gateways (name);
