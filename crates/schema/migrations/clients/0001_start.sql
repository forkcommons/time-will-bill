CREATE TABLE clients (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    contact_person TEXT,
    email TEXT,
    phone TEXT,
    address TEXT,
    street TEXT,
    postcode TEXT,
    city TEXT,
    country TEXT,
    vat_id TEXT,
    leitweg_id TEXT,
    sdi_codice_destinatario TEXT,
    pec_email TEXT,
    codice_fiscale TEXT,
    provincia TEXT,
    default_hourly_rate INTEGER, -- dec4
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    status TEXT NOT NULL DEFAULT 'active',
    prepaid_hours_monthly INTEGER, -- dec4
    prepaid_reset_day INTEGER NOT NULL DEFAULT 1,
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    portal_enabled INTEGER NOT NULL DEFAULT 0 CHECK (portal_enabled IN (0,1)), -- bool
    portal_username TEXT UNIQUE,
    portal_password_hash TEXT,
    password_setup_token TEXT,
    password_setup_token_expires TEXT, -- instant
    portal_issues_enabled INTEGER NOT NULL DEFAULT 1 CHECK (portal_issues_enabled IN (0,1)), -- bool
    custom_domain TEXT UNIQUE,
    custom_fields TEXT, -- json
    reminder_policy_id INTEGER REFERENCES reminder_policies(id)
) STRICT;
CREATE INDEX ix_clients_created_by ON clients (created_by);
CREATE UNIQUE INDEX ix_clients_custom_domain ON clients (custom_domain);
CREATE UNIQUE INDEX ix_clients_name ON clients (name);
CREATE INDEX ix_clients_password_setup_token ON clients (password_setup_token);
CREATE UNIQUE INDEX ix_clients_portal_username ON clients (portal_username);

CREATE TABLE client_attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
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
CREATE INDEX ix_client_attachments_client_id ON client_attachments (client_id);
CREATE INDEX ix_client_attachments_uploaded_by ON client_attachments (uploaded_by);

CREATE TABLE client_notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    content TEXT NOT NULL,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    is_important INTEGER NOT NULL DEFAULT 0 CHECK (is_important IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_notes_client_id ON client_notes (client_id);
CREATE INDEX ix_client_notes_user_id ON client_notes (user_id);

CREATE TABLE contacts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    first_name TEXT NOT NULL,
    last_name TEXT NOT NULL,
    email TEXT,
    phone TEXT,
    mobile TEXT,
    title TEXT,
    department TEXT,
    role TEXT DEFAULT 'contact',
    is_primary INTEGER NOT NULL DEFAULT 0 CHECK (is_primary IN (0,1)), -- bool
    address TEXT,
    notes TEXT,
    tags TEXT,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_contacts_client_id ON contacts (client_id);
CREATE INDEX ix_contacts_email ON contacts (email);

CREATE TABLE user_clients (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, client_id)
) STRICT;
CREATE INDEX ix_user_clients_client_id ON user_clients (client_id);
CREATE INDEX ix_user_clients_user_id ON user_clients (user_id);

CREATE TABLE contact_communications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    contact_id INTEGER NOT NULL REFERENCES contacts(id),
    type TEXT NOT NULL,
    subject TEXT,
    content TEXT,
    direction TEXT NOT NULL DEFAULT 'outbound',
    communication_date TEXT NOT NULL, -- instant
    follow_up_date TEXT, -- instant
    status TEXT,
    related_project_id INTEGER REFERENCES projects(id),
    related_quote_id INTEGER REFERENCES quotes(id),
    related_deal_id INTEGER REFERENCES deals(id),
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_contact_communications_communication_date ON contact_communications (communication_date);
CREATE INDEX ix_contact_communications_contact_id ON contact_communications (contact_id);
CREATE INDEX ix_contact_communications_related_deal_id ON contact_communications (related_deal_id);
CREATE INDEX ix_contact_communications_related_project_id ON contact_communications (related_project_id);
CREATE INDEX ix_contact_communications_related_quote_id ON contact_communications (related_quote_id);
