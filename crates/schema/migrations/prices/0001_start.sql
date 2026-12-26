CREATE TABLE currencies (
    code TEXT NOT NULL,
    name TEXT NOT NULL,
    symbol TEXT,
    decimal_places INTEGER NOT NULL DEFAULT 2,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    PRIMARY KEY (code)
) STRICT;

CREATE TABLE exchange_rates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    base_code TEXT NOT NULL REFERENCES currencies(code),
    quote_code TEXT NOT NULL REFERENCES currencies(code),
    rate INTEGER NOT NULL, -- dec8
    date TEXT NOT NULL, -- date
    source TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (base_code, quote_code, date)
) STRICT;
CREATE INDEX ix_exchange_rates_base_code ON exchange_rates (base_code);
CREATE INDEX ix_exchange_rates_date ON exchange_rates (date);
CREATE INDEX ix_exchange_rates_quote_code ON exchange_rates (quote_code);

CREATE TABLE rate_overrides (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    user_id INTEGER REFERENCES users(id),
    hourly_rate INTEGER NOT NULL, -- dec4
    effective_from TEXT, -- date
    effective_to TEXT, -- date
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (project_id, user_id, effective_from)
) STRICT;
CREATE INDEX ix_rate_overrides_project_id ON rate_overrides (project_id);
CREATE INDEX ix_rate_overrides_user_id ON rate_overrides (user_id);

CREATE TABLE user_cost_rates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    cost_rate INTEGER NOT NULL, -- dec4
    start_date TEXT, -- date
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, start_date)
) STRICT;
CREATE INDEX ix_user_cost_rate_user_start ON user_cost_rates (user_id, start_date);
CREATE INDEX ix_user_cost_rates_user_id ON user_cost_rates (user_id);
CREATE UNIQUE INDEX ux_user_cost_rate_user_undated ON user_cost_rates (user_id) WHERE start_date IS NULL;

CREATE TABLE client_prepaid_consumptions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    time_entry_id INTEGER NOT NULL UNIQUE REFERENCES time_entries(id),
    invoice_id INTEGER REFERENCES invoices(id),
    allocation_month TEXT NOT NULL, -- date
    seconds_consumed INTEGER NOT NULL,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_prepaid_consumptions_allocation_month ON client_prepaid_consumptions (allocation_month);
CREATE INDEX ix_client_prepaid_consumptions_client_id ON client_prepaid_consumptions (client_id);
CREATE INDEX ix_client_prepaid_consumptions_invoice_id ON client_prepaid_consumptions (invoice_id);
CREATE UNIQUE INDEX ix_client_prepaid_consumptions_time_entry_id ON client_prepaid_consumptions (time_entry_id);

CREATE TABLE extra_goods (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER REFERENCES projects(id),
    invoice_id INTEGER REFERENCES invoices(id),
    name TEXT NOT NULL,
    description TEXT,
    category TEXT NOT NULL,
    quantity INTEGER NOT NULL DEFAULT 10000, -- dec4
    unit_price INTEGER NOT NULL, -- dec4
    total_amount INTEGER NOT NULL, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    sku TEXT,
    stock_item_id INTEGER REFERENCES stock_items(id),
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_extra_goods_created_by ON extra_goods (created_by);
CREATE INDEX ix_extra_goods_invoice_id ON extra_goods (invoice_id);
CREATE INDEX ix_extra_goods_project_id ON extra_goods (project_id);
CREATE INDEX ix_extra_goods_stock_item_id ON extra_goods (stock_item_id);

CREATE TABLE project_costs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    description TEXT NOT NULL,
    category TEXT NOT NULL,
    amount INTEGER NOT NULL, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    invoiced INTEGER NOT NULL DEFAULT 0 CHECK (invoiced IN (0,1)), -- bool
    invoice_id INTEGER REFERENCES invoices(id) ON DELETE SET NULL,
    invoice_item_id INTEGER REFERENCES invoice_items(id) ON DELETE SET NULL,
    recurring_cost_id INTEGER REFERENCES recurring_project_costs(id) ON DELETE SET NULL,
    cost_date TEXT NOT NULL, -- date
    notes TEXT,
    receipt_path TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    category_id INTEGER REFERENCES expense_categories(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX ix_project_costs_category_id ON project_costs (category_id);
CREATE INDEX ix_project_costs_cost_date ON project_costs (cost_date);
CREATE INDEX ix_project_costs_invoice_id ON project_costs (invoice_id);
CREATE INDEX ix_project_costs_invoice_item_id ON project_costs (invoice_item_id);
CREATE INDEX ix_project_costs_project_id ON project_costs (project_id);
CREATE INDEX ix_project_costs_recurring_cost_id ON project_costs (recurring_cost_id);
CREATE INDEX ix_project_costs_user_id ON project_costs (user_id);

CREATE TABLE project_fees (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    fee_date TEXT NOT NULL, -- date
    amount INTEGER NOT NULL, -- dec4
    invoice_id INTEGER REFERENCES invoices(id) ON DELETE SET NULL,
    invoice_item_id INTEGER REFERENCES invoice_items(id) ON DELETE SET NULL,
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    CHECK (amount >= 0)
) STRICT;
CREATE INDEX ix_project_fees_fee_date ON project_fees (fee_date);
CREATE INDEX ix_project_fees_invoice_id ON project_fees (invoice_id);
CREATE INDEX ix_project_fees_invoice_item_id ON project_fees (invoice_item_id);
CREATE INDEX ix_project_fees_project_id ON project_fees (project_id);
