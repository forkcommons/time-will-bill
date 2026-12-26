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

CREATE TABLE invoices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_number TEXT NOT NULL UNIQUE,
    project_id INTEGER REFERENCES projects(id),
    client_name TEXT NOT NULL,
    client_email TEXT,
    client_address TEXT,
    buyer_reference TEXT,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    client_entity_id INTEGER REFERENCES client_entities(id) ON DELETE SET NULL,
    buyer_snapshot TEXT, -- json
    quote_id INTEGER REFERENCES quotes(id),
    issue_date TEXT NOT NULL, -- date
    due_date TEXT NOT NULL, -- date
    status TEXT NOT NULL DEFAULT 'draft',
    subtotal INTEGER NOT NULL DEFAULT 0, -- dec4
    tax_rate INTEGER NOT NULL DEFAULT 0, -- dec4
    tax_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    tax2_rate INTEGER, -- dec4
    tax2_compound INTEGER NOT NULL DEFAULT 0 CHECK (tax2_compound IN (0,1)), -- bool
    tax2_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    total_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    template_id INTEGER REFERENCES invoice_templates(id),
    pdf_template_ref TEXT,
    pdf_template_version_id INTEGER REFERENCES invoice_html_template_versions(id) ON DELETE SET NULL,
    recurring_invoice_id INTEGER REFERENCES recurring_invoices(id),
    notes TEXT,
    terms TEXT,
    payment_date TEXT, -- date
    payment_method TEXT,
    payment_reference TEXT,
    payment_notes TEXT,
    amount_paid INTEGER DEFAULT 0, -- dec4
    payment_status TEXT NOT NULL DEFAULT 'unpaid',
    vat_category TEXT,
    vat_exemption_reason TEXT,
    vat_exemption_code TEXT,
    discount_percent INTEGER DEFAULT 0, -- dec4
    discount_amount INTEGER DEFAULT 0, -- dec4
    cig TEXT,
    cup TEXT,
    reminder_policy_id INTEGER REFERENCES reminder_policies(id),
    late_fee_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    integration_metadata TEXT, -- json
    billing_entity_id INTEGER REFERENCES billing_entities(id) ON DELETE SET NULL,
    payment_account_id INTEGER REFERENCES payment_accounts(id) ON DELETE SET NULL,
    seller_snapshot TEXT, -- json
    payment_details_text TEXT,
    number_series_id INTEGER REFERENCES billing_entity_number_series(id) ON DELETE SET NULL,
    printed_number TEXT,
    printed_number_edited INTEGER NOT NULL DEFAULT 0 CHECK (printed_number_edited IN (0,1)), -- bool
    period_start TEXT, -- date
    period_end TEXT, -- date
    hours_layout TEXT,
    line_template TEXT,
    costs_layout TEXT,
    attach_receipts INTEGER NOT NULL DEFAULT 0 CHECK (attach_receipts IN (0,1)), -- bool
    attach_bills INTEGER NOT NULL DEFAULT 0 CHECK (attach_bills IN (0,1)) -- bool
) STRICT;
CREATE INDEX ix_invoices_billing_entity_id ON invoices (billing_entity_id);
CREATE INDEX ix_invoices_client_entity_id ON invoices (client_entity_id);
CREATE INDEX ix_invoices_client_id ON invoices (client_id);
CREATE UNIQUE INDEX ix_invoices_invoice_number ON invoices (invoice_number);
CREATE INDEX ix_invoices_number_series_id ON invoices (number_series_id);
CREATE INDEX ix_invoices_payment_account_id ON invoices (payment_account_id);
CREATE INDEX ix_invoices_payment_status ON invoices (payment_status);
CREATE INDEX ix_invoices_project_id ON invoices (project_id);
CREATE INDEX ix_invoices_quote_id ON invoices (quote_id);
CREATE INDEX ix_invoices_recurring_invoice_id ON invoices (recurring_invoice_id);
CREATE INDEX ix_invoices_status ON invoices (status);
CREATE INDEX ix_invoices_template_id ON invoices (template_id);

CREATE TABLE invoice_approvals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    status TEXT NOT NULL DEFAULT 'pending',
    stages TEXT NOT NULL, -- json
    current_stage INTEGER NOT NULL DEFAULT 0,
    total_stages INTEGER NOT NULL DEFAULT 1,
    requested_by INTEGER NOT NULL REFERENCES users(id),
    requested_at TEXT NOT NULL, -- instant
    approved_by INTEGER REFERENCES users(id),
    approved_at TEXT, -- instant
    rejected_by INTEGER REFERENCES users(id),
    rejected_at TEXT, -- instant
    rejection_reason TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_invoice_approvals_approved_by ON invoice_approvals (approved_by);
CREATE INDEX ix_invoice_approvals_invoice_id ON invoice_approvals (invoice_id);
CREATE INDEX ix_invoice_approvals_rejected_by ON invoice_approvals (rejected_by);
CREATE INDEX ix_invoice_approvals_requested_by ON invoice_approvals (requested_by);
CREATE INDEX ix_invoice_approvals_status ON invoice_approvals (status);

CREATE TABLE invoice_emails (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    recipient_email TEXT NOT NULL,
    subject TEXT NOT NULL,
    sent_at TEXT NOT NULL, -- instant
    sent_by INTEGER NOT NULL REFERENCES users(id),
    opened_at TEXT, -- instant
    opened_count INTEGER NOT NULL DEFAULT 0,
    last_opened_at TEXT, -- instant
    paid_at TEXT, -- instant
    status TEXT NOT NULL DEFAULT 'sent',
    error_message TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_invoice_emails_invoice_id ON invoice_emails (invoice_id);

CREATE TABLE invoice_images (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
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
CREATE INDEX ix_invoice_images_invoice_id ON invoice_images (invoice_id);
CREATE INDEX ix_invoice_images_uploaded_by ON invoice_images (uploaded_by);

CREATE TABLE invoice_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    description TEXT NOT NULL,
    quantity INTEGER NOT NULL DEFAULT 10000, -- dec4
    unit_price INTEGER NOT NULL, -- dec4
    total_amount INTEGER NOT NULL, -- dec4
    tax_rate INTEGER, -- dec4
    tax2_applies INTEGER NOT NULL DEFAULT 1 CHECK (tax2_applies IN (0,1)), -- bool
    vat_category TEXT,
    discount_percent INTEGER DEFAULT 0, -- dec4
    discount_amount INTEGER DEFAULT 0, -- dec4
    position INTEGER DEFAULT 0,
    time_entry_ids TEXT,
    kind TEXT NOT NULL DEFAULT 'manual',
    description_edited INTEGER NOT NULL DEFAULT 0 CHECK (description_edited IN (0,1)), -- bool
    quantity_edited INTEGER NOT NULL DEFAULT 0 CHECK (quantity_edited IN (0,1)), -- bool
    price_edited INTEGER NOT NULL DEFAULT 0 CHECK (price_edited IN (0,1)), -- bool
    stock_item_id INTEGER REFERENCES stock_items(id),
    warehouse_id INTEGER REFERENCES warehouses(id),
    is_stock_item INTEGER NOT NULL DEFAULT 0 CHECK (is_stock_item IN (0,1)), -- bool
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_invoice_items_invoice_id ON invoice_items (invoice_id);
CREATE INDEX ix_invoice_items_stock_item_id ON invoice_items (stock_item_id);

CREATE TABLE invoice_time_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    time_entry_id INTEGER NOT NULL REFERENCES time_entries(id) ON DELETE CASCADE,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    invoice_item_id INTEGER REFERENCES invoice_items(id) ON DELETE CASCADE,
    hours INTEGER NOT NULL, -- dec4
    created_at TEXT NOT NULL, -- instant
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    released_at TEXT, -- instant
    released_reason TEXT
) STRICT;
CREATE INDEX ix_invoice_time_links_invoice_id ON invoice_time_links (invoice_id);
CREATE INDEX ix_invoice_time_links_invoice_item_id ON invoice_time_links (invoice_item_id);
CREATE INDEX ix_invoice_time_links_released_at ON invoice_time_links (released_at);
CREATE INDEX ix_invoice_time_links_time_entry_id ON invoice_time_links (time_entry_id);
CREATE UNIQUE INDEX uq_invoice_time_links_active_line ON invoice_time_links (time_entry_id) WHERE released_at IS NULL AND invoice_item_id IS NOT NULL;
CREATE UNIQUE INDEX uq_invoice_time_links_active_prepaid ON invoice_time_links (time_entry_id) WHERE released_at IS NULL AND invoice_item_id IS NULL;
