CREATE TABLE IF NOT EXISTS company_holidays (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    start_date TEXT NOT NULL, -- date
    end_date TEXT NOT NULL, -- date
    region TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX IF NOT EXISTS ix_company_holidays_end_date ON company_holidays (end_date);
CREATE INDEX IF NOT EXISTS ix_company_holidays_start_date ON company_holidays (start_date);
