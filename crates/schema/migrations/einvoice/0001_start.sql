CREATE TABLE peppol_inbound_documents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    external_id TEXT NOT NULL UNIQUE,
    provider TEXT NOT NULL DEFAULT 'letspeppol',
    direction TEXT NOT NULL DEFAULT 'inbound',
    partner_peppol_id TEXT,
    owner_peppol_id TEXT,
    document_type TEXT,
    document_number TEXT,
    issue_date TEXT, -- date
    currency TEXT,
    total_amount INTEGER, -- dec4
    ubl_xml TEXT,
    ubl_sha256 TEXT,
    processed_status TEXT,
    raw_payload TEXT, -- json
    status TEXT NOT NULL DEFAULT 'new',
    error_message TEXT,
    matched_client_id INTEGER REFERENCES clients(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    acknowledged_at TEXT -- instant
) STRICT;
CREATE INDEX ix_peppol_inbound_documents_document_number ON peppol_inbound_documents (document_number);
CREATE UNIQUE INDEX ix_peppol_inbound_documents_external_id ON peppol_inbound_documents (external_id);
CREATE INDEX ix_peppol_inbound_documents_matched_client_id ON peppol_inbound_documents (matched_client_id);
CREATE INDEX ix_peppol_inbound_documents_partner_peppol_id ON peppol_inbound_documents (partner_peppol_id);
CREATE INDEX ix_peppol_inbound_documents_status ON peppol_inbound_documents (status);

CREATE TABLE invoice_peppol_transmissions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    provider TEXT NOT NULL DEFAULT 'generic',
    status TEXT NOT NULL DEFAULT 'pending',
    sender_endpoint_id TEXT,
    sender_scheme_id TEXT,
    recipient_endpoint_id TEXT,
    recipient_scheme_id TEXT,
    document_id TEXT,
    ubl_sha256 TEXT,
    ubl_xml TEXT,
    message_id TEXT,
    response_payload TEXT, -- json
    error_message TEXT,
    created_at TEXT NOT NULL, -- instant
    sent_at TEXT -- instant
) STRICT;
CREATE INDEX ix_invoice_peppol_transmissions_invoice_id ON invoice_peppol_transmissions (invoice_id);

CREATE TABLE invoice_sdi_transmissions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    filename TEXT,
    progressivo TEXT,
    formato TEXT,
    xml TEXT,
    xml_sha256 TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    sdi_identifier TEXT,
    message_id TEXT,
    notifications TEXT, -- json
    error_message TEXT,
    created_at TEXT NOT NULL, -- instant
    sent_at TEXT, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_invoice_sdi_transmissions_invoice_id ON invoice_sdi_transmissions (invoice_id);
CREATE INDEX ix_invoice_sdi_transmissions_status ON invoice_sdi_transmissions (status);
