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

CREATE TABLE invoice_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    html TEXT,
    css TEXT,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_invoice_templates_name ON invoice_templates (name);
