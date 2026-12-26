CREATE TABLE salesman_email_mappings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    salesman_initial TEXT NOT NULL UNIQUE,
    email_address TEXT,
    email_pattern TEXT,
    domain TEXT,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_salesman_email_mappings_is_active ON salesman_email_mappings (is_active);
CREATE UNIQUE INDEX ix_salesman_email_mappings_salesman_initial ON salesman_email_mappings (salesman_initial);
