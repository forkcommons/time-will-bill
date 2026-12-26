CREATE TABLE expense_categories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    code TEXT UNIQUE,
    color TEXT,
    icon TEXT,
    monthly_budget INTEGER, -- dec4
    quarterly_budget INTEGER, -- dec4
    yearly_budget INTEGER, -- dec4
    budget_threshold_percent INTEGER NOT NULL DEFAULT 80,
    requires_receipt INTEGER NOT NULL DEFAULT 1 CHECK (requires_receipt IN (0,1)), -- bool
    requires_approval INTEGER NOT NULL DEFAULT 1 CHECK (requires_approval IN (0,1)), -- bool
    default_tax_rate INTEGER, -- dec4
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_expense_categories_code ON expense_categories (code);
CREATE UNIQUE INDEX ix_expense_categories_name ON expense_categories (name);

CREATE TABLE expenses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    client_id INTEGER REFERENCES clients(id),
    title TEXT NOT NULL,
    description TEXT,
    category TEXT NOT NULL,
    amount INTEGER NOT NULL, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    tax_amount INTEGER DEFAULT 0, -- dec4
    tax_rate INTEGER DEFAULT 0, -- dec4
    payment_method TEXT,
    payment_date TEXT, -- date
    status TEXT NOT NULL DEFAULT 'pending',
    approved_by INTEGER REFERENCES users(id),
    approved_at TEXT, -- instant
    rejection_reason TEXT,
    billable INTEGER NOT NULL DEFAULT 0 CHECK (billable IN (0,1)), -- bool
    reimbursable INTEGER NOT NULL DEFAULT 1 CHECK (reimbursable IN (0,1)), -- bool
    invoiced INTEGER NOT NULL DEFAULT 0 CHECK (invoiced IN (0,1)), -- bool
    invoice_id INTEGER REFERENCES invoices(id) ON DELETE SET NULL,
    reimbursed INTEGER NOT NULL DEFAULT 0 CHECK (reimbursed IN (0,1)), -- bool
    reimbursed_at TEXT, -- instant
    expense_date TEXT NOT NULL, -- date
    receipt_path TEXT,
    receipt_number TEXT,
    vendor TEXT,
    notes TEXT,
    tags TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    integration_metadata TEXT -- json
) STRICT;
CREATE INDEX ix_expenses_approved_by ON expenses (approved_by);
CREATE INDEX ix_expenses_client_id ON expenses (client_id);
CREATE INDEX ix_expenses_expense_date ON expenses (expense_date);
CREATE INDEX ix_expenses_invoice_id ON expenses (invoice_id);
CREATE INDEX ix_expenses_project_date ON expenses (project_id, expense_date);
CREATE INDEX ix_expenses_project_id ON expenses (project_id);
CREATE INDEX ix_expenses_status_date ON expenses (status, expense_date);
CREATE INDEX ix_expenses_user_date ON expenses (user_id, expense_date);
CREATE INDEX ix_expenses_user_id ON expenses (user_id);
