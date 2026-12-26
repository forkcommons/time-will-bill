-- Written off: when and why, and the status to go back to.
ALTER TABLE invoices ADD COLUMN cancel_reason TEXT;
ALTER TABLE invoices ADD COLUMN reissue_of_id INTEGER REFERENCES invoices(id) ON DELETE SET NULL;
ALTER TABLE invoices ADD COLUMN written_off_date TEXT; -- date
ALTER TABLE invoices ADD COLUMN written_off_reason TEXT;
ALTER TABLE invoices ADD COLUMN written_off_from TEXT;

-- The private link of a bill: the client sees it without an account. Switched off by `active`.
CREATE TABLE invoice_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL, -- finds the link
    token_sealed TEXT NOT NULL, -- shows it again
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)), -- bool
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX uq_invoice_links_token ON invoice_links (token_hash);
CREATE INDEX ix_invoice_links_invoice_id ON invoice_links (invoice_id);

-- The PDF as it was sent, kept for good.
CREATE TABLE invoice_sent_copies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    pdf BLOB, -- the file as it was e-mailed
    doc TEXT, -- or what it said (JSON), when it was only marked sent
    number TEXT NOT NULL,
    total_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    currency_code TEXT NOT NULL,
    how TEXT NOT NULL,
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_invoice_sent_copies_invoice_id ON invoice_sent_copies (invoice_id);
