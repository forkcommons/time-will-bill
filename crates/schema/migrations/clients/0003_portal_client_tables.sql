CREATE TABLE IF NOT EXISTS client_notifications (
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
CREATE INDEX IF NOT EXISTS ix_client_notifications_client_id ON client_notifications (client_id);
CREATE INDEX IF NOT EXISTS ix_client_notifications_created_at ON client_notifications (created_at);
CREATE INDEX IF NOT EXISTS ix_client_notifications_is_read ON client_notifications (is_read);
CREATE INDEX IF NOT EXISTS ix_client_notifications_type ON client_notifications (type);

CREATE TABLE IF NOT EXISTS client_notification_preferences (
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
CREATE UNIQUE INDEX IF NOT EXISTS ix_client_notification_preferences_client_id ON client_notification_preferences (client_id);

CREATE TABLE IF NOT EXISTS client_messages (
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
CREATE INDEX IF NOT EXISTS ix_client_messages_client_created ON client_messages (client_id, created_at);
CREATE INDEX IF NOT EXISTS ix_client_messages_client_id ON client_messages (client_id);
