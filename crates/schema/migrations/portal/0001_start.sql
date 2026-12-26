CREATE TABLE client_approval_policies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    project_id INTEGER REFERENCES projects(id),
    requires_approval INTEGER NOT NULL DEFAULT 1 CHECK (requires_approval IN (0,1)), -- bool
    auto_approve_after_days INTEGER,
    min_hours INTEGER, -- dec4
    billable_only INTEGER NOT NULL DEFAULT 0 CHECK (billable_only IN (0,1)), -- bool
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_approval_policies_client_id ON client_approval_policies (client_id);
CREATE INDEX ix_client_approval_policies_project_id ON client_approval_policies (project_id);

CREATE TABLE client_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    sender_type TEXT NOT NULL,
    sender_id INTEGER,
    sender_name TEXT,
    body TEXT NOT NULL,
    attachments TEXT, -- json
    read_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_messages_client_created ON client_messages (client_id, created_at);
CREATE INDEX ix_client_messages_client_id ON client_messages (client_id);

CREATE TABLE client_notification_preferences (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL UNIQUE REFERENCES clients(id) ON DELETE CASCADE,
    email_enabled INTEGER NOT NULL DEFAULT 1 CHECK (email_enabled IN (0,1)), -- bool
    email_invoice_created INTEGER NOT NULL DEFAULT 1 CHECK (email_invoice_created IN (0,1)), -- bool
    email_invoice_paid INTEGER NOT NULL DEFAULT 1 CHECK (email_invoice_paid IN (0,1)), -- bool
    email_invoice_overdue INTEGER NOT NULL DEFAULT 1 CHECK (email_invoice_overdue IN (0,1)), -- bool
    email_project_milestone INTEGER NOT NULL DEFAULT 1 CHECK (email_project_milestone IN (0,1)), -- bool
    email_budget_alert INTEGER NOT NULL DEFAULT 1 CHECK (email_budget_alert IN (0,1)), -- bool
    email_time_entry_approval INTEGER NOT NULL DEFAULT 1 CHECK (email_time_entry_approval IN (0,1)), -- bool
    email_project_status_change INTEGER NOT NULL DEFAULT 0 CHECK (email_project_status_change IN (0,1)), -- bool
    email_quote_available INTEGER NOT NULL DEFAULT 1 CHECK (email_quote_available IN (0,1)), -- bool
    in_app_enabled INTEGER NOT NULL DEFAULT 1 CHECK (in_app_enabled IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_client_notification_preferences_client_id ON client_notification_preferences (client_id);

CREATE TABLE client_notifications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    type TEXT NOT NULL,
    title TEXT NOT NULL,
    message TEXT NOT NULL,
    link_url TEXT,
    link_text TEXT,
    is_read INTEGER NOT NULL DEFAULT 0 CHECK (is_read IN (0,1)), -- bool
    read_at TEXT, -- instant
    extra_data TEXT, -- json
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_notifications_client_id ON client_notifications (client_id);
CREATE INDEX ix_client_notifications_created_at ON client_notifications (created_at);
CREATE INDEX ix_client_notifications_is_read ON client_notifications (is_read);
CREATE INDEX ix_client_notifications_type ON client_notifications (type);

CREATE TABLE client_portal_customizations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL UNIQUE REFERENCES clients(id),
    logo_url TEXT,
    logo_upload_path TEXT,
    favicon_url TEXT,
    primary_color TEXT,
    secondary_color TEXT,
    accent_color TEXT,
    font_family TEXT,
    heading_font TEXT,
    custom_css TEXT,
    custom_header_html TEXT,
    custom_footer_html TEXT,
    portal_title TEXT,
    portal_description TEXT,
    welcome_message TEXT,
    show_projects INTEGER NOT NULL DEFAULT 1 CHECK (show_projects IN (0,1)), -- bool
    show_invoices INTEGER NOT NULL DEFAULT 1 CHECK (show_invoices IN (0,1)), -- bool
    show_time_entries INTEGER NOT NULL DEFAULT 1 CHECK (show_time_entries IN (0,1)), -- bool
    show_quotes INTEGER NOT NULL DEFAULT 1 CHECK (show_quotes IN (0,1)), -- bool
    custom_navigation_items TEXT, -- json
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_client_portal_customizations_client_id ON client_portal_customizations (client_id);

CREATE TABLE client_portal_dashboard_preferences (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
    widget_ids TEXT NOT NULL, -- json
    widget_order TEXT, -- json
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (client_id, user_id)
) STRICT;
CREATE INDEX ix_client_portal_dashboard_preferences_client_id ON client_portal_dashboard_preferences (client_id);
CREATE INDEX ix_client_portal_dashboard_preferences_user_id ON client_portal_dashboard_preferences (user_id);

CREATE TABLE client_surveys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
    invoice_id INTEGER REFERENCES invoices(id) ON DELETE SET NULL,
    trigger TEXT NOT NULL,
    token TEXT NOT NULL UNIQUE,
    nps_score INTEGER,
    comment TEXT,
    sent_at TEXT NOT NULL, -- instant
    responded_at TEXT, -- instant
    expires_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_surveys_client_id ON client_surveys (client_id);
CREATE INDEX ix_client_surveys_invoice_id ON client_surveys (invoice_id);
CREATE INDEX ix_client_surveys_project_id ON client_surveys (project_id);
CREATE UNIQUE INDEX ix_client_surveys_token ON client_surveys (token);
CREATE INDEX ix_client_surveys_trigger ON client_surveys (trigger);
