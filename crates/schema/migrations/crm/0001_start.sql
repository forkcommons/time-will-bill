CREATE TABLE deals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER REFERENCES clients(id),
    contact_id INTEGER REFERENCES contacts(id),
    lead_id INTEGER REFERENCES leads(id),
    name TEXT NOT NULL,
    description TEXT,
    stage TEXT NOT NULL DEFAULT 'prospecting',
    value INTEGER, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    probability INTEGER DEFAULT 50,
    expected_close_date TEXT, -- date
    actual_close_date TEXT, -- date
    status TEXT NOT NULL DEFAULT 'open',
    loss_reason TEXT,
    related_quote_id INTEGER REFERENCES quotes(id),
    related_project_id INTEGER REFERENCES projects(id),
    notes TEXT,
    created_by INTEGER NOT NULL REFERENCES users(id),
    owner_id INTEGER REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    closed_at TEXT -- instant
) STRICT;
CREATE INDEX ix_deals_client_id ON deals (client_id);
CREATE INDEX ix_deals_contact_id ON deals (contact_id);
CREATE INDEX ix_deals_expected_close_date ON deals (expected_close_date);
CREATE INDEX ix_deals_lead_id ON deals (lead_id);
CREATE INDEX ix_deals_owner_id ON deals (owner_id);
CREATE INDEX ix_deals_related_project_id ON deals (related_project_id);
CREATE INDEX ix_deals_related_quote_id ON deals (related_quote_id);
CREATE INDEX ix_deals_stage ON deals (stage);

CREATE TABLE leaderboards (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    leaderboard_type TEXT NOT NULL,
    period TEXT NOT NULL DEFAULT 'all_time',
    scope TEXT,
    config TEXT, -- json
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE leads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    first_name TEXT NOT NULL,
    last_name TEXT NOT NULL,
    company_name TEXT,
    email TEXT,
    phone TEXT,
    title TEXT,
    source TEXT,
    status TEXT NOT NULL DEFAULT 'new',
    score INTEGER DEFAULT 0,
    estimated_value INTEGER, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    converted_to_client_id INTEGER REFERENCES clients(id),
    converted_to_deal_id INTEGER REFERENCES deals(id),
    converted_at TEXT, -- instant
    converted_by INTEGER REFERENCES users(id),
    notes TEXT,
    tags TEXT,
    created_by INTEGER NOT NULL REFERENCES users(id),
    owner_id INTEGER REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_leads_converted_to_client_id ON leads (converted_to_client_id);
CREATE INDEX ix_leads_converted_to_deal_id ON leads (converted_to_deal_id);
CREATE INDEX ix_leads_email ON leads (email);
CREATE INDEX ix_leads_owner_id ON leads (owner_id);
CREATE INDEX ix_leads_status ON leads (status);

CREATE TABLE crm_communication_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    type TEXT NOT NULL DEFAULT 'email',
    subject TEXT,
    content TEXT,
    direction TEXT NOT NULL DEFAULT 'outbound',
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE deal_activities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    deal_id INTEGER NOT NULL REFERENCES deals(id),
    type TEXT NOT NULL,
    subject TEXT,
    description TEXT,
    activity_date TEXT NOT NULL, -- instant
    due_date TEXT, -- instant
    status TEXT DEFAULT 'completed',
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_deal_activities_activity_date ON deal_activities (activity_date);
CREATE INDEX ix_deal_activities_deal_id ON deal_activities (deal_id);

CREATE TABLE lead_activities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    type TEXT NOT NULL,
    subject TEXT,
    description TEXT,
    activity_date TEXT NOT NULL, -- instant
    due_date TEXT, -- instant
    status TEXT DEFAULT 'completed',
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_lead_activities_activity_date ON lead_activities (activity_date);
CREATE INDEX ix_lead_activities_lead_id ON lead_activities (lead_id);

CREATE TABLE leaderboard_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    leaderboard_id INTEGER NOT NULL REFERENCES leaderboards(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    rank INTEGER NOT NULL,
    score INTEGER NOT NULL, -- dec4
    period_start TEXT NOT NULL, -- instant
    period_end TEXT NOT NULL, -- instant
    entry_metadata TEXT, -- json
    calculated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_leaderboard_entries_leaderboard_id ON leaderboard_entries (leaderboard_id);
CREATE INDEX ix_leaderboard_entries_leaderboard_period ON leaderboard_entries (leaderboard_id, period_start);
CREATE INDEX ix_leaderboard_entries_period_start ON leaderboard_entries (period_start);
CREATE INDEX ix_leaderboard_entries_user_id ON leaderboard_entries (user_id);
CREATE INDEX ix_leaderboard_entries_user_period ON leaderboard_entries (user_id, period_start);
