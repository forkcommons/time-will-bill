CREATE TABLE reminder_policies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)), -- bool
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE reminder_policy_levels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    policy_id INTEGER NOT NULL REFERENCES reminder_policies(id) ON DELETE CASCADE,
    days_offset INTEGER NOT NULL,
    template_name TEXT,
    late_fee_type TEXT,
    late_fee_value INTEGER, -- dec4
    sort_order INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_reminder_policy_levels_policy_id ON reminder_policy_levels (policy_id);

CREATE TABLE invoice_reminder_schedules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    days_offset INTEGER NOT NULL,
    recipients TEXT,
    template_name TEXT,
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)), -- bool
    last_sent_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_invoice_reminder_schedules_invoice_id ON invoice_reminder_schedules (invoice_id);
