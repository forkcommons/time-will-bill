CREATE TABLE bank_transactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_label TEXT,
    booking_date TEXT NOT NULL, -- date
    amount INTEGER NOT NULL, -- dec4
    currency TEXT NOT NULL DEFAULT 'EUR',
    counterparty TEXT,
    reference TEXT,
    raw_payload TEXT, -- json
    match_status TEXT NOT NULL DEFAULT 'pending',
    matched_invoice_id INTEGER REFERENCES invoices(id),
    matched_payment_id INTEGER REFERENCES payments(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_bank_transactions_booking_date ON bank_transactions (booking_date);
CREATE INDEX ix_bank_transactions_match_status ON bank_transactions (match_status);
CREATE INDEX ix_bank_transactions_matched_invoice_id ON bank_transactions (matched_invoice_id);
CREATE INDEX ix_bank_transactions_matched_payment_id ON bank_transactions (matched_payment_id);
