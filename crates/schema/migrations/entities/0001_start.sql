CREATE TABLE billing_entities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    short_name TEXT NOT NULL,
    legal_name TEXT NOT NULL,
    country TEXT,
    registration_number TEXT,
    vat_number TEXT,
    address TEXT,
    email TEXT,
    phone TEXT,
    website TEXT,
    logo_filename TEXT,
    pdf_template TEXT,
    number_format TEXT,
    number_counter INTEGER NOT NULL DEFAULT 0,
    default_vat_category TEXT,
    default_tax_rate INTEGER, -- dec4
    default_vat_exemption_code TEXT,
    default_vat_exemption_reason TEXT,
    default_terms TEXT,
    default_notes TEXT,
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_billing_entities_short_name ON billing_entities (short_name);
CREATE INDEX ix_billing_entities_status ON billing_entities (status);

CREATE TABLE billing_entity_number_series (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    billing_entity_id INTEGER NOT NULL REFERENCES billing_entities(id) ON DELETE CASCADE,
    client_id INTEGER REFERENCES clients(id) ON DELETE CASCADE,
    client_entity_id INTEGER,
    number_format TEXT NOT NULL,
    printed_format TEXT NOT NULL DEFAULT '{NUMBER}',
    reset_yearly INTEGER NOT NULL DEFAULT 0 CHECK (reset_yearly IN (0,1)), -- bool
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    CHECK (client_entity_id IS NULL OR client_id IS NOT NULL)
) STRICT;
CREATE INDEX ix_billing_entity_number_series_billing_entity_id ON billing_entity_number_series (billing_entity_id);
CREATE INDEX ix_billing_entity_number_series_client_id ON billing_entity_number_series (client_id);
CREATE INDEX ix_billing_entity_number_series_status ON billing_entity_number_series (status);
CREATE UNIQUE INDEX uq_number_series_client ON billing_entity_number_series (billing_entity_id, client_id) WHERE client_entity_id IS NULL AND client_id IS NOT NULL AND status = 'active';
CREATE UNIQUE INDEX uq_number_series_client_entity ON billing_entity_number_series (billing_entity_id, client_id, client_entity_id) WHERE client_entity_id IS NOT NULL AND status = 'active';
CREATE UNIQUE INDEX uq_number_series_default ON billing_entity_number_series (billing_entity_id) WHERE client_id IS NULL AND status = 'active';

CREATE TABLE client_entities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    legal_name TEXT NOT NULL,
    registration_number TEXT,
    vat_number TEXT,
    country TEXT,
    address TEXT,
    email TEXT,
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_entities_client_id ON client_entities (client_id);
CREATE INDEX ix_client_entities_status ON client_entities (status);

CREATE TABLE billing_entity_number_counters (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    series_id INTEGER NOT NULL REFERENCES billing_entity_number_series(id) ON DELETE CASCADE,
    year INTEGER NOT NULL DEFAULT 0,
    last_seq INTEGER NOT NULL DEFAULT 0,
    UNIQUE (series_id, year)
) STRICT;
CREATE INDEX ix_billing_entity_number_counters_series_id ON billing_entity_number_counters (series_id);
