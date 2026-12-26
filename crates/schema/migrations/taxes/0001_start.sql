CREATE TABLE tax_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    country TEXT,
    region TEXT,
    client_id INTEGER REFERENCES clients(id),
    project_id INTEGER REFERENCES projects(id),
    tax_code TEXT,
    rate_percent INTEGER NOT NULL DEFAULT 0, -- dec4
    compound INTEGER NOT NULL DEFAULT 0 CHECK (compound IN (0,1)), -- bool
    inclusive INTEGER NOT NULL DEFAULT 0 CHECK (inclusive IN (0,1)), -- bool
    start_date TEXT, -- date
    end_date TEXT, -- date
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_tax_rules_client_id ON tax_rules (client_id);
CREATE INDEX ix_tax_rules_project_id ON tax_rules (project_id);
