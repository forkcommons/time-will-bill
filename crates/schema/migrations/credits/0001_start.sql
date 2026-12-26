CREATE TABLE credit_notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    credit_number TEXT NOT NULL UNIQUE,
    amount INTEGER NOT NULL DEFAULT 0, -- dec4
    reason TEXT,
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    status TEXT NOT NULL DEFAULT 'draft',
    issue_date TEXT, -- date
    currency_code TEXT DEFAULT 'EUR',
    subtotal INTEGER DEFAULT 0, -- dec4
    tax_amount INTEGER DEFAULT 0, -- dec4
    tax2_amount INTEGER DEFAULT 0, -- dec4
    total_amount INTEGER DEFAULT 0, -- dec4
    tax_rate INTEGER DEFAULT 0, -- dec4
    tax2_rate INTEGER, -- dec4
    tax2_compound INTEGER NOT NULL DEFAULT 0 CHECK (tax2_compound IN (0,1)), -- bool
    vat_category TEXT,
    notes TEXT
) STRICT;
CREATE UNIQUE INDEX ix_credit_notes_credit_number ON credit_notes (credit_number);
CREATE INDEX ix_credit_notes_invoice_id ON credit_notes (invoice_id);

CREATE TABLE credit_note_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    credit_note_id INTEGER NOT NULL REFERENCES credit_notes(id),
    description TEXT NOT NULL,
    quantity INTEGER NOT NULL DEFAULT 10000, -- dec4
    unit_price INTEGER NOT NULL DEFAULT 0, -- dec4
    total_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    tax_rate INTEGER, -- dec4
    tax2_applies INTEGER NOT NULL DEFAULT 1 CHECK (tax2_applies IN (0,1)), -- bool
    vat_category TEXT,
    discount_percent INTEGER DEFAULT 0, -- dec4
    discount_amount INTEGER DEFAULT 0, -- dec4
    position INTEGER DEFAULT 0,
    invoice_item_id INTEGER REFERENCES invoice_items(id),
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_credit_note_items_credit_note_id ON credit_note_items (credit_note_id);
