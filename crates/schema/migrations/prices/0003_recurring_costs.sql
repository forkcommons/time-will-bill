CREATE TABLE IF NOT EXISTS recurring_project_costs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    description TEXT NOT NULL,
    category TEXT NOT NULL,
    amount INTEGER NOT NULL, -- dec4
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    frequency TEXT NOT NULL,
    interval INTEGER NOT NULL DEFAULT 1,
    next_run_date TEXT NOT NULL, -- date
    start_date TEXT, -- date
    end_date TEXT, -- date
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    ask_amount INTEGER NOT NULL DEFAULT 0 CHECK (ask_amount IN (0,1)), -- bool
    last_generated_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    category_id INTEGER REFERENCES expense_categories(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX IF NOT EXISTS ix_recurring_project_costs_category_id ON recurring_project_costs (category_id);
CREATE INDEX IF NOT EXISTS ix_recurring_project_costs_is_active ON recurring_project_costs (is_active);
CREATE INDEX IF NOT EXISTS ix_recurring_project_costs_next_run_date ON recurring_project_costs (next_run_date);
CREATE INDEX IF NOT EXISTS ix_recurring_project_costs_project_id ON recurring_project_costs (project_id);
CREATE INDEX IF NOT EXISTS ix_recurring_project_costs_user_id ON recurring_project_costs (user_id);
