CREATE TABLE recurring_invoices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    client_id INTEGER NOT NULL REFERENCES clients(id),
    frequency TEXT NOT NULL,
    interval INTEGER NOT NULL DEFAULT 1,
    next_run_date TEXT NOT NULL, -- date
    start_date TEXT, -- date
    end_date TEXT, -- date
    client_name TEXT NOT NULL,
    client_email TEXT,
    client_address TEXT,
    due_date_days INTEGER NOT NULL DEFAULT 30,
    tax_rate INTEGER NOT NULL DEFAULT 0, -- dec4
    tax2_rate INTEGER, -- dec4
    tax2_compound INTEGER NOT NULL DEFAULT 0 CHECK (tax2_compound IN (0,1)), -- bool
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    notes TEXT,
    terms TEXT,
    template_id INTEGER REFERENCES invoice_templates(id),
    auto_send INTEGER NOT NULL DEFAULT 0 CHECK (auto_send IN (0,1)), -- bool
    auto_include_time_entries INTEGER NOT NULL DEFAULT 1 CHECK (auto_include_time_entries IN (0,1)), -- bool
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    last_generated_at TEXT -- instant
) STRICT;
CREATE INDEX ix_recurring_invoices_client_id ON recurring_invoices (client_id);
CREATE INDEX ix_recurring_invoices_project_id ON recurring_invoices (project_id);
CREATE INDEX ix_recurring_invoices_template_id ON recurring_invoices (template_id);
