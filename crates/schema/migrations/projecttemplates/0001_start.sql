CREATE TABLE project_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    config TEXT NOT NULL, -- json
    tasks TEXT, -- json
    category TEXT,
    tags TEXT, -- json
    is_public INTEGER NOT NULL DEFAULT 0 CHECK (is_public IN (0,1)), -- bool
    created_by INTEGER NOT NULL REFERENCES users(id),
    usage_count INTEGER NOT NULL DEFAULT 0,
    last_used_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_project_templates_category ON project_templates (category);
CREATE INDEX ix_project_templates_created_by ON project_templates (created_by);
CREATE INDEX ix_project_templates_is_public ON project_templates (is_public);
CREATE INDEX ix_project_templates_name ON project_templates (name);
