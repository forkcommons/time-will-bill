CREATE TABLE company_holidays (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    start_date TEXT NOT NULL, -- date
    end_date TEXT NOT NULL, -- date
    region TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_company_holidays_end_date ON company_holidays (end_date);
CREATE INDEX ix_company_holidays_start_date ON company_holidays (start_date);

CREATE TABLE settings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timezone TEXT NOT NULL DEFAULT 'Europe/Rome',
    app_base_url TEXT DEFAULT '',
    date_format TEXT NOT NULL DEFAULT 'YYYY-MM-DD',
    time_format TEXT NOT NULL DEFAULT '24h',
    currency TEXT NOT NULL DEFAULT 'EUR',
    rounding_minutes INTEGER NOT NULL DEFAULT 1,
    rounding_method TEXT NOT NULL DEFAULT 'nearest',
    rounding_minimum_minutes INTEGER NOT NULL DEFAULT 0,
    rounding_enforce_global INTEGER NOT NULL DEFAULT 0 CHECK (rounding_enforce_global IN (0,1)), -- bool
    single_active_timer INTEGER NOT NULL DEFAULT 1 CHECK (single_active_timer IN (0,1)), -- bool
    allow_self_register INTEGER NOT NULL DEFAULT 1 CHECK (allow_self_register IN (0,1)), -- bool
    idle_timeout_minutes INTEGER NOT NULL DEFAULT 30,
    idle_unanswered_action TEXT NOT NULL DEFAULT 'review',
    idle_auto_stop_hours INTEGER NOT NULL DEFAULT 0,
    backup_retention_days INTEGER NOT NULL DEFAULT 30,
    backup_time TEXT NOT NULL DEFAULT '02:00',
    export_delimiter TEXT NOT NULL DEFAULT ',',
    company_name TEXT NOT NULL DEFAULT 'Your Company Name',
    company_address TEXT NOT NULL DEFAULT '',
    company_email TEXT NOT NULL DEFAULT '',
    company_phone TEXT NOT NULL DEFAULT '',
    company_website TEXT NOT NULL DEFAULT '',
    company_logo_filename TEXT DEFAULT '',
    company_tax_id TEXT DEFAULT '',
    company_bank_info TEXT DEFAULT '',
    company_street TEXT DEFAULT '',
    company_postcode TEXT DEFAULT '',
    company_city TEXT DEFAULT '',
    company_country TEXT DEFAULT '',
    company_iban TEXT DEFAULT '',
    company_bic TEXT DEFAULT '',
    company_codice_fiscale TEXT DEFAULT '',
    company_regime_fiscale TEXT DEFAULT 'RF01',
    company_provincia TEXT DEFAULT '',
    sdi_enabled INTEGER NOT NULL DEFAULT 0 CHECK (sdi_enabled IN (0,1)), -- bool
    sdi_transport_url TEXT DEFAULT '',
    sdi_transport_token TEXT DEFAULT '',
    sdi_transmitter_id TEXT DEFAULT '',
    sdi_timeout INTEGER DEFAULT 30,
    invoice_pdf_template_html TEXT DEFAULT '',
    invoice_pdf_template_css TEXT DEFAULT '',
    invoice_pdf_design_json TEXT DEFAULT '',
    invoice_prefix TEXT NOT NULL DEFAULT 'INV',
    invoice_number_pattern TEXT NOT NULL DEFAULT '{PREFIX}-{YYYY}{MM}{DD}-{SEQ}',
    invoice_start_number INTEGER NOT NULL DEFAULT 1000,
    invoice_terms TEXT NOT NULL DEFAULT 'Payment is due within 30 days of invoice date.',
    invoice_pdf_template TEXT NOT NULL DEFAULT 'visual',
    invoice_notes TEXT NOT NULL DEFAULT 'Thank you for your business!',
    invoice_group_time_entries INTEGER NOT NULL DEFAULT 1 CHECK (invoice_group_time_entries IN (0,1)), -- bool
    pdf_credit_line INTEGER NOT NULL DEFAULT 0 CHECK (pdf_credit_line IN (0,1)), -- bool
    quote_prefix TEXT NOT NULL DEFAULT 'QUO',
    quote_number_pattern TEXT NOT NULL DEFAULT '{PREFIX}-{YYYY}{MM}{DD}-{SEQ}',
    quote_start_number INTEGER NOT NULL DEFAULT 1,
    peppol_enabled INTEGER CHECK (peppol_enabled IN (0,1)), -- bool
    peppol_sender_endpoint_id TEXT DEFAULT '',
    peppol_sender_scheme_id TEXT DEFAULT '',
    peppol_sender_country TEXT DEFAULT '',
    peppol_access_point_url TEXT DEFAULT '',
    peppol_access_point_token TEXT DEFAULT '',
    peppol_access_point_timeout INTEGER DEFAULT 30,
    peppol_provider TEXT DEFAULT 'generic',
    peppol_transport_mode TEXT DEFAULT 'generic',
    peppol_sml_url TEXT DEFAULT '',
    peppol_native_cert_path TEXT DEFAULT '',
    peppol_native_key_path TEXT DEFAULT '',
    peppol_inbox_enabled INTEGER NOT NULL DEFAULT 0 CHECK (peppol_inbox_enabled IN (0,1)), -- bool
    invoices_peppol_compliant INTEGER NOT NULL DEFAULT 0 CHECK (invoices_peppol_compliant IN (0,1)), -- bool
    invoices_zugferd_pdf INTEGER NOT NULL DEFAULT 0 CHECK (invoices_zugferd_pdf IN (0,1)), -- bool
    invoices_pdfa3_compliant INTEGER NOT NULL DEFAULT 0 CHECK (invoices_pdfa3_compliant IN (0,1)), -- bool
    invoices_validate_export INTEGER NOT NULL DEFAULT 0 CHECK (invoices_validate_export IN (0,1)), -- bool
    invoices_verapdf_path TEXT DEFAULT '',
    invoices_default_vat_category TEXT NOT NULL DEFAULT 'S',
    invoices_default_vat_exemption_reason TEXT DEFAULT '',
    invoices_default_vat_exemption_code TEXT DEFAULT '',
    disabled_module_ids TEXT, -- json
    locked_client_id INTEGER,
    system_instance_id TEXT,
    kiosk_mode_enabled INTEGER NOT NULL DEFAULT 0 CHECK (kiosk_mode_enabled IN (0,1)), -- bool
    kiosk_auto_logout_minutes INTEGER NOT NULL DEFAULT 15,
    kiosk_allow_camera_scanning INTEGER NOT NULL DEFAULT 1 CHECK (kiosk_allow_camera_scanning IN (0,1)), -- bool
    kiosk_require_reason_for_adjustments INTEGER NOT NULL DEFAULT 0 CHECK (kiosk_require_reason_for_adjustments IN (0,1)), -- bool
    kiosk_default_movement_type TEXT NOT NULL DEFAULT 'adjustment',
    time_entry_require_task INTEGER NOT NULL DEFAULT 0 CHECK (time_entry_require_task IN (0,1)), -- bool
    time_entry_require_description INTEGER NOT NULL DEFAULT 0 CHECK (time_entry_require_description IN (0,1)), -- bool
    time_entry_description_min_length INTEGER NOT NULL DEFAULT 20,
    ai_enabled INTEGER CHECK (ai_enabled IN (0,1)), -- bool
    ai_provider TEXT DEFAULT '',
    ai_base_url TEXT DEFAULT '',
    ai_model TEXT DEFAULT '',
    ai_api_key TEXT DEFAULT '',
    ai_routing_strategy TEXT DEFAULT '',
    portal_allowed_custom_domains INTEGER DEFAULT 0 CHECK (portal_allowed_custom_domains IN (0,1)), -- bool
    ai_timeout_seconds INTEGER,
    ai_context_limit INTEGER,
    ai_system_prompt TEXT DEFAULT '',
    default_daily_working_hours INTEGER NOT NULL DEFAULT 80000, -- dec4
    hour_limits_enabled INTEGER NOT NULL DEFAULT 1 CHECK (hour_limits_enabled IN (0,1)), -- bool
    daily_hour_limit INTEGER NOT NULL DEFAULT 100000, -- dec4
    weekly_hour_limit INTEGER NOT NULL DEFAULT 480000, -- dec4
    hour_limit_enforcement TEXT NOT NULL DEFAULT 'soft_email',
    hour_limit_email_enabled INTEGER NOT NULL DEFAULT 1 CHECK (hour_limit_email_enabled IN (0,1)), -- bool
    compliance_enabled INTEGER NOT NULL DEFAULT 0 CHECK (compliance_enabled IN (0,1)), -- bool
    compliance_jurisdiction_preset TEXT NOT NULL DEFAULT 'custom',
    compliance_standard_daily_hours INTEGER NOT NULL DEFAULT 80000, -- dec4
    compliance_standard_weekly_hours INTEGER NOT NULL DEFAULT 380000, -- dec4
    compliance_break_after_hours INTEGER NOT NULL DEFAULT 60000, -- dec4
    compliance_min_break_minutes INTEGER NOT NULL DEFAULT 15,
    auto_break_enabled INTEGER NOT NULL DEFAULT 0 CHECK (auto_break_enabled IN (0,1)), -- bool
    auto_break_after_hours INTEGER NOT NULL DEFAULT 60000, -- dec4
    auto_break_duration_minutes INTEGER NOT NULL DEFAULT 30,
    compliance_min_daily_rest_hours INTEGER NOT NULL DEFAULT 110000, -- dec4
    compliance_attendance_retention_years INTEGER NOT NULL DEFAULT 10,
    compliance_require_workday_registration INTEGER NOT NULL DEFAULT 0 CHECK (compliance_require_workday_registration IN (0,1)), -- bool
    compliance_royal_decree_config TEXT, -- json
    break_after_hours_1 INTEGER, -- dec4
    break_minutes_1 INTEGER,
    break_after_hours_2 INTEGER, -- dec4
    break_minutes_2 INTEGER,
    mail_enabled INTEGER NOT NULL DEFAULT 0 CHECK (mail_enabled IN (0,1)), -- bool
    mail_server TEXT DEFAULT '',
    mail_port INTEGER DEFAULT 587,
    mail_use_tls INTEGER DEFAULT 1 CHECK (mail_use_tls IN (0,1)), -- bool
    mail_use_ssl INTEGER DEFAULT 0 CHECK (mail_use_ssl IN (0,1)), -- bool
    mail_username TEXT DEFAULT '',
    mail_password TEXT DEFAULT '',
    mail_default_sender TEXT DEFAULT '',
    mail_test_recipient TEXT DEFAULT '',
    jira_client_id TEXT DEFAULT '',
    jira_client_secret TEXT DEFAULT '',
    slack_client_id TEXT DEFAULT '',
    slack_client_secret TEXT DEFAULT '',
    github_client_id TEXT DEFAULT '',
    github_client_secret TEXT DEFAULT '',
    google_calendar_client_id TEXT DEFAULT '',
    google_calendar_client_secret TEXT DEFAULT '',
    outlook_calendar_client_id TEXT DEFAULT '',
    outlook_calendar_client_secret TEXT DEFAULT '',
    outlook_calendar_tenant_id TEXT DEFAULT '',
    microsoft_teams_client_id TEXT DEFAULT '',
    microsoft_teams_client_secret TEXT DEFAULT '',
    microsoft_teams_tenant_id TEXT DEFAULT '',
    asana_client_id TEXT DEFAULT '',
    asana_client_secret TEXT DEFAULT '',
    trello_api_key TEXT DEFAULT '',
    trello_api_secret TEXT DEFAULT '',
    gitlab_client_id TEXT DEFAULT '',
    gitlab_client_secret TEXT DEFAULT '',
    gitlab_instance_url TEXT DEFAULT '',
    quickbooks_client_id TEXT DEFAULT '',
    quickbooks_client_secret TEXT DEFAULT '',
    xero_client_id TEXT DEFAULT '',
    xero_client_secret TEXT DEFAULT '',
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE email_threads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL,
    external_thread_id TEXT NOT NULL,
    subject TEXT,
    snippet TEXT,
    participants TEXT, -- json
    client_id INTEGER REFERENCES clients(id) ON DELETE SET NULL,
    lead_id INTEGER REFERENCES leads(id) ON DELETE SET NULL,
    deal_id INTEGER REFERENCES deals(id) ON DELETE SET NULL,
    last_message_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_email_threads_client_id ON email_threads (client_id);
CREATE INDEX ix_email_threads_deal_id ON email_threads (deal_id);
CREATE INDEX ix_email_threads_external_thread_id ON email_threads (external_thread_id);
CREATE INDEX ix_email_threads_lead_id ON email_threads (lead_id);
