CREATE TABLE quote_pdf_templates (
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

CREATE TABLE quotes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_number TEXT NOT NULL UNIQUE,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    title TEXT NOT NULL,
    description TEXT,
    status TEXT NOT NULL DEFAULT 'draft',
    subtotal INTEGER NOT NULL DEFAULT 0, -- dec4
    tax_rate INTEGER NOT NULL DEFAULT 0, -- dec4
    tax_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    total_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    discount_type TEXT,
    discount_amount INTEGER DEFAULT 0, -- dec4
    discount_reason TEXT,
    coupon_code TEXT,
    valid_until TEXT, -- date
    sent_at TEXT, -- instant
    accepted_at TEXT, -- instant
    rejected_at TEXT, -- instant
    approval_status TEXT NOT NULL DEFAULT 'not_required',
    approved_by INTEGER REFERENCES users(id),
    approved_at TEXT, -- instant
    rejection_reason TEXT,
    rejected_by INTEGER REFERENCES users(id),
    requires_approval INTEGER NOT NULL DEFAULT 0 CHECK (requires_approval IN (0,1)), -- bool
    approval_level INTEGER NOT NULL DEFAULT 1,
    visible_to_client INTEGER NOT NULL DEFAULT 0 CHECK (visible_to_client IN (0,1)), -- bool
    template_id INTEGER REFERENCES quote_pdf_templates(id),
    project_id INTEGER REFERENCES projects(id),
    created_by INTEGER NOT NULL REFERENCES users(id),
    accepted_by INTEGER REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    notes TEXT,
    terms TEXT,
    payment_terms TEXT,
    signature_data TEXT,
    signed_at TEXT, -- instant
    signed_by_name TEXT,
    signed_by_email TEXT,
    signed_ip TEXT
) STRICT;
CREATE INDEX ix_quotes_client_id ON quotes (client_id);
CREATE INDEX ix_quotes_coupon_code ON quotes (coupon_code);
CREATE INDEX ix_quotes_project_id ON quotes (project_id);
CREATE UNIQUE INDEX ix_quotes_quote_number ON quotes (quote_number);
CREATE INDEX ix_quotes_template_id ON quotes (template_id);

CREATE TABLE quote_attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_id INTEGER NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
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
CREATE INDEX ix_quote_attachments_quote_id ON quote_attachments (quote_id);
CREATE INDEX ix_quote_attachments_uploaded_by ON quote_attachments (uploaded_by);

CREATE TABLE quote_images (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_id INTEGER NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
    filename TEXT NOT NULL,
    original_filename TEXT NOT NULL,
    file_path TEXT NOT NULL,
    file_size INTEGER NOT NULL,
    mime_type TEXT,
    position_x INTEGER NOT NULL DEFAULT 0, -- dec4
    position_y INTEGER NOT NULL DEFAULT 0, -- dec4
    width INTEGER, -- dec4
    height INTEGER, -- dec4
    opacity INTEGER NOT NULL DEFAULT 10000, -- dec4
    z_index INTEGER NOT NULL DEFAULT 0,
    uploaded_by INTEGER NOT NULL REFERENCES users(id),
    uploaded_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_quote_images_quote_id ON quote_images (quote_id);
CREATE INDEX ix_quote_images_uploaded_by ON quote_images (uploaded_by);

CREATE TABLE quote_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    template_data TEXT,
    default_tax_rate INTEGER DEFAULT 0, -- dec4
    default_currency_code TEXT DEFAULT 'EUR',
    default_payment_terms TEXT,
    default_terms TEXT,
    default_valid_until_days INTEGER DEFAULT 30,
    default_requires_approval INTEGER NOT NULL DEFAULT 0 CHECK (default_requires_approval IN (0,1)), -- bool
    default_approval_level INTEGER DEFAULT 1,
    default_items TEXT,
    created_by INTEGER NOT NULL REFERENCES users(id),
    is_public INTEGER NOT NULL DEFAULT 0 CHECK (is_public IN (0,1)), -- bool
    usage_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_quote_templates_created_by ON quote_templates (created_by);
CREATE INDEX ix_quote_templates_name ON quote_templates (name);

CREATE TABLE quote_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_id INTEGER NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
    version_number INTEGER NOT NULL,
    quote_data TEXT NOT NULL,
    changed_by INTEGER NOT NULL REFERENCES users(id),
    changed_at TEXT NOT NULL, -- instant
    change_summary TEXT,
    fields_changed TEXT
) STRICT;
CREATE INDEX ix_quote_versions_changed_by ON quote_versions (changed_by);
CREATE INDEX ix_quote_versions_quote_id ON quote_versions (quote_id);

CREATE TABLE quote_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_id INTEGER NOT NULL REFERENCES quotes(id),
    description TEXT NOT NULL,
    quantity INTEGER NOT NULL DEFAULT 10000, -- dec4
    unit_price INTEGER NOT NULL, -- dec4
    total_amount INTEGER NOT NULL, -- dec4
    unit TEXT,
    line_kind TEXT NOT NULL DEFAULT 'item',
    display_name TEXT,
    category TEXT,
    line_date TEXT, -- date
    sku TEXT,
    stock_item_id INTEGER REFERENCES stock_items(id),
    warehouse_id INTEGER REFERENCES warehouses(id),
    is_stock_item INTEGER NOT NULL DEFAULT 0 CHECK (is_stock_item IN (0,1)), -- bool
    position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_quote_items_quote_id ON quote_items (quote_id);
CREATE INDEX ix_quote_items_stock_item_id ON quote_items (stock_item_id);
