CREATE TABLE payment_accounts (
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
CREATE INDEX ix_payment_accounts_billing_entity_id ON payment_accounts (billing_entity_id);
CREATE INDEX ix_payment_accounts_status ON payment_accounts (status);

CREATE TABLE payment_transactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    gateway_id INTEGER NOT NULL REFERENCES payment_gateways(id),
    transaction_id TEXT NOT NULL UNIQUE,
    amount INTEGER NOT NULL, -- dec4
    currency TEXT NOT NULL DEFAULT 'EUR',
    gateway_fee INTEGER, -- dec4
    net_amount INTEGER, -- dec4
    status TEXT NOT NULL,
    payment_method TEXT,
    gateway_response TEXT, -- json
    error_message TEXT,
    error_code TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    processed_at TEXT -- instant
) STRICT;
CREATE INDEX ix_payment_transactions_gateway_id ON payment_transactions (gateway_id);
CREATE INDEX ix_payment_transactions_invoice_id ON payment_transactions (invoice_id);
CREATE INDEX ix_payment_transactions_status ON payment_transactions (status);
CREATE UNIQUE INDEX ix_payment_transactions_transaction_id ON payment_transactions (transaction_id);

CREATE TABLE payments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    amount INTEGER NOT NULL, -- dec4
    currency TEXT,
    payment_date TEXT NOT NULL, -- date
    method TEXT,
    reference TEXT,
    notes TEXT,
    status TEXT NOT NULL DEFAULT 'completed',
    received_by INTEGER REFERENCES users(id),
    gateway_transaction_id TEXT,
    gateway_fee INTEGER, -- dec4
    net_amount INTEGER, -- dec4
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_payments_invoice_id ON payments (invoice_id);
