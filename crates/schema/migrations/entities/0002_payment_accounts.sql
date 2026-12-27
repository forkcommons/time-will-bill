CREATE TABLE IF NOT EXISTS payment_accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    billing_entity_id INTEGER NOT NULL REFERENCES billing_entities(id) ON DELETE CASCADE,
    currency TEXT NOT NULL,
    iban TEXT NOT NULL,
    bank_name TEXT,
    status TEXT NOT NULL DEFAULT 'active',
    details_text TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (iban, currency)
) STRICT;
CREATE INDEX IF NOT EXISTS ix_payment_accounts_billing_entity_id ON payment_accounts (billing_entity_id);
CREATE INDEX IF NOT EXISTS ix_payment_accounts_status ON payment_accounts (status);
