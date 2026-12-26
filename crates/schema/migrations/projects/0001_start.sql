CREATE TABLE projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    quote_id INTEGER REFERENCES quotes(id),
    description TEXT,
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    is_fixed_fee INTEGER NOT NULL DEFAULT 0 CHECK (is_fixed_fee IN (0,1)), -- bool
    hourly_rate INTEGER, -- dec4
    billing_ref TEXT,
    last_hours_layout TEXT,
    last_line_template TEXT,
    code TEXT UNIQUE,
    status TEXT NOT NULL DEFAULT 'active',
    estimated_hours INTEGER, -- dec4
    budget_amount INTEGER, -- dec4
    budget_threshold_percent INTEGER NOT NULL DEFAULT 80,
    custom_fields TEXT, -- json
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    last_used_at TEXT, -- instant
    archived_at TEXT, -- instant
    archived_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    archived_reason TEXT,
    color TEXT
) STRICT;
CREATE INDEX ix_projects_archived_at ON projects (archived_at);
CREATE INDEX ix_projects_client_id ON projects (client_id);
CREATE UNIQUE INDEX ix_projects_code ON projects (code);
CREATE INDEX ix_projects_created_by ON projects (created_by);
CREATE INDEX ix_projects_last_used_at ON projects (last_used_at);
CREATE INDEX ix_projects_name ON projects (name);
CREATE INDEX ix_projects_quote_id ON projects (quote_id);

CREATE TABLE project_attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    filename TEXT NOT NULL,
    original_filename TEXT NOT NULL,
    file_path TEXT NOT NULL,
    file_size INTEGER NOT NULL,
    mime_type TEXT,
    description TEXT,
    is_visible_to_client INTEGER NOT NULL DEFAULT 0 CHECK (is_visible_to_client IN (0,1)), -- bool
    uploaded_by INTEGER NOT NULL REFERENCES users(id),
    uploaded_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_project_attachments_project_id ON project_attachments (project_id);
CREATE INDEX ix_project_attachments_uploaded_by ON project_attachments (uploaded_by);
