CREATE TABLE invoice_pdf_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    page_size TEXT NOT NULL UNIQUE,
    template_html TEXT,
    template_css TEXT,
    design_json TEXT,
    template_json TEXT,
    date_format TEXT NOT NULL DEFAULT '%d.%m.%Y',
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE invoice_html_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    html TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT 'created',
    current_version_id INTEGER REFERENCES invoice_html_template_versions(id),
    deleted_at TEXT, -- instant
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    updated_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_invoice_html_templates_deleted_at ON invoice_html_templates (deleted_at);
CREATE INDEX ix_invoice_html_templates_name ON invoice_html_templates (name);

CREATE TABLE invoice_html_template_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    template_id INTEGER NOT NULL REFERENCES invoice_html_templates(id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    html TEXT NOT NULL,
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (template_id, number)
) STRICT;
CREATE INDEX ix_invoice_html_template_versions_template_id ON invoice_html_template_versions (template_id);
