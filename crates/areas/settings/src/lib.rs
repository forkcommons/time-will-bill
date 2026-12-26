//! Area `settings`: the office's settings, first-start data, modules on and off, mail and mail texts,
//! the system page, health and the update check.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

const ROUNDING_METHODS: &[&str] = &["nearest", "up", "down", "boundary"];
const IDLE_ACTIONS: &[&str] = &["review", "auto_stop"];
const DELIMITERS: &[&str] = &[",", ";", "\t"];
const HOUR_ENFORCEMENT: &[&str] = &["soft_email", "blocking"];
const COMPLIANCE_PRESETS: &[&str] = &["custom", "belgium", "eu_generic"];
const TRANSPORT_MODES: &[&str] = &["generic", "native"];
const VAT_CATEGORIES: &[&str] = &["S", "Z", "E", "AE", "K", "G", "O", "L", "M"];
const REGIMI: &[&str] = &["RF01", "RF02", "RF04", "RF05", "RF15", "RF19"];
const MOVEMENT_TYPES: &[&str] = &["adjustment", "transfer", "sale", "rent", "purchase"];
const AI_PROVIDERS: &[&str] = &[
    "ollama",
    "openai",
    "anthropic",
    "gemini",
    "orcarouter",
    "atlascloud",
    "litellm",
    "openai_compatible",
];
const AI_ROUTING: &[&str] = &["", "cost", "quality", "balanced"];
const THEMES: &[&str] = &[
    "default",
    "ocean",
    "forest",
    "sunset",
    "lavender",
    "rose",
    "slate",
    "high-contrast",
];
const SIDEBAR_STYLES: &[&str] = &["default", "compact", "minimal"];
const FONT_SIZES: &[&str] = &["sm", "base", "lg"];
const BORDER_RADII: &[&str] = &["none", "default", "full"];
const LIGHT_DARK: &[&str] = &["light", "dark", "system"];

/// The office settings of the `settings` table that core does not declare itself (core declares
/// company_name, timezone, currency, date_format, time_format, app_base_url, disabled_module_ids,
/// trusted_proxies, allow_private_addresses and the mail server keys).
pub const OFFICE: &[Setting] = &[
    // Company
    Setting::text("company_address", "", "Address").public(),
    Setting::text("company_email", "", "Office e-mail").public(),
    Setting::text("company_phone", "", "Office phone").public(),
    Setting::text("company_website", "", "Office web site").public(),
    Setting::text("company_logo_filename", "", "Company logo file"),
    Setting::text("company_tax_id", "", "Tax number"),
    Setting::text("company_bank_info", "", "Bank details on bills"),
    Setting::text("company_street", "", "Street and number"),
    Setting::text("company_postcode", "", "Postcode"),
    Setting::text("company_city", "", "City"),
    Setting::text("company_country", "", "Country code (two letters)"),
    Setting::text("company_iban", "", "IBAN"),
    Setting::text("company_bic", "", "BIC"),
    Setting::text("company_codice_fiscale", "", "Codice fiscale"),
    Setting::choice("company_regime_fiscale", REGIMI, "RF01", "Regime fiscale"),
    Setting::text("company_provincia", "", "Provincia"),
    // Users
    Setting::bool(
        "allow_self_register",
        true,
        "People may make their own account",
    )
    .public(),
    Setting::bool(
        "portal_allowed_custom_domains",
        false,
        "The client portal may use other domain names",
    ),
    // Timers and rounding
    Setting::int("rounding_minutes", "1", "Rounding interval in minutes"),
    Setting::choice(
        "rounding_method",
        ROUNDING_METHODS,
        "nearest",
        "Rounding method",
    ),
    Setting::int("rounding_minimum_minutes", "0", "Minimum entry in minutes"),
    Setting::bool(
        "rounding_enforce_global",
        false,
        "Enforce rounding for all people",
    ),
    Setting::bool(
        "single_active_timer",
        true,
        "One running timer for each person",
    ),
    Setting::int("idle_timeout_minutes", "30", "Idle check after minutes"),
    Setting::choice(
        "idle_unanswered_action",
        IDLE_ACTIONS,
        "review",
        "When the idle check is not answered",
    ),
    Setting::int("idle_auto_stop_hours", "0", "Idle safety cap in hours"),
    // Time entry requirements and limits
    Setting::bool(
        "time_entry_require_task",
        false,
        "A time entry needs a task",
    ),
    Setting::bool(
        "time_entry_require_description",
        false,
        "A time entry needs a description",
    ),
    Setting::int(
        "time_entry_description_min_length",
        "20",
        "Shortest description in letters",
    ),
    Setting::dec(
        "default_daily_working_hours",
        "8",
        "Default working hours a day",
    ),
    Setting::bool("hour_limits_enabled", true, "Working time limits"),
    Setting::bool(
        "hour_limit_email_enabled",
        true,
        "Send a mail about a time limit",
    ),
    Setting::dec("daily_hour_limit", "10", "Daily hour limit"),
    Setting::dec("weekly_hour_limit", "48", "Weekly hour limit"),
    Setting::choice(
        "hour_limit_enforcement",
        HOUR_ENFORCEMENT,
        "soft_email",
        "How a time limit works",
    ),
    Setting::bool(
        "compliance_enabled",
        false,
        "Attendance rules for compliance",
    ),
    Setting::choice(
        "compliance_jurisdiction_preset",
        COMPLIANCE_PRESETS,
        "custom",
        "Attendance rules preset",
    ),
    Setting::dec(
        "compliance_standard_daily_hours",
        "8",
        "Standard daily hours",
    ),
    Setting::dec(
        "compliance_standard_weekly_hours",
        "38",
        "Standard weekly hours",
    ),
    Setting::dec(
        "compliance_break_after_hours",
        "6",
        "A break is needed after hours",
    ),
    Setting::int(
        "compliance_min_break_minutes",
        "15",
        "Shortest break in minutes",
    ),
    Setting::dec(
        "compliance_min_daily_rest_hours",
        "11",
        "Daily rest in hours",
    ),
    Setting::int(
        "compliance_attendance_retention_years",
        "10",
        "Keep attendance records for years",
    ),
    Setting::bool(
        "compliance_require_workday_registration",
        false,
        "Start and end of the workday must be recorded",
    ),
    Setting::bool(
        "auto_break_enabled",
        false,
        "Take a break off automatically",
    ),
    Setting::dec("auto_break_after_hours", "6", "Automatic break after hours"),
    Setting::int(
        "auto_break_duration_minutes",
        "30",
        "Automatic break in minutes",
    ),
    // Bills and quotes
    Setting::text("invoice_pdf_template", "visual", "Default bill template"),
    Setting::text("invoice_prefix", "INV", "Bill number prefix"),
    Setting::text(
        "invoice_number_pattern",
        "{PREFIX}-{YYYY}{MM}{DD}-{SEQ}",
        "Bill number pattern",
    ),
    Setting::int("invoice_start_number", "1000", "First bill number"),
    Setting::text(
        "invoice_terms",
        "Payment is due within 30 days of invoice date.",
        "Payment terms on bills",
    ),
    Setting::text(
        "invoice_notes",
        "Thank you for your business!",
        "Notes on bills",
    ),
    Setting::bool(
        "invoice_group_time_entries",
        true,
        "Group the hours on a bill",
    ),
    Setting::bool("pdf_credit_line", false, "Small line at the foot of PDFs"),
    Setting::text("quote_prefix", "QUO", "Quote number prefix"),
    Setting::text(
        "quote_number_pattern",
        "{PREFIX}-{YYYY}{MM}{DD}-{SEQ}",
        "Quote number pattern",
    ),
    Setting::int("quote_start_number", "1", "First quote number"),
    // E-invoices
    Setting::bool("peppol_enabled", false, "Peppol e-invoices"),
    Setting::text("peppol_sender_endpoint_id", "", "Peppol sender endpoint"),
    Setting::text("peppol_sender_scheme_id", "", "Peppol sender scheme"),
    Setting::text("peppol_sender_country", "", "Peppol sender country"),
    Setting::text("peppol_provider", "generic", "Peppol provider"),
    Setting::choice(
        "peppol_transport_mode",
        TRANSPORT_MODES,
        "generic",
        "Peppol transport",
    ),
    Setting::text("peppol_sml_url", "", "Peppol SML address"),
    Setting::text(
        "peppol_native_cert_path",
        "",
        "Certificate file for native Peppol",
    ),
    Setting::text("peppol_native_key_path", "", "Key file for native Peppol"),
    Setting::text("peppol_access_point_url", "", "Peppol access point address"),
    Setting::int(
        "peppol_access_point_timeout",
        "30",
        "Peppol access point timeout in seconds",
    ),
    Setting::secret("peppol_access_point_token", "Peppol access point token"),
    Setting::bool(
        "peppol_inbox_enabled",
        false,
        "Get incoming Peppol documents",
    ),
    Setting::bool(
        "invoices_peppol_compliant",
        false,
        "Make bills Peppol compliant",
    ),
    Setting::bool(
        "invoices_zugferd_pdf",
        false,
        "Put XML in the bill PDF (ZUGFeRD)",
    ),
    Setting::bool("invoices_pdfa3_compliant", false, "Make the PDF PDF/A-3"),
    Setting::bool(
        "invoices_validate_export",
        false,
        "Check the PDF with veraPDF",
    ),
    Setting::text("invoices_verapdf_path", "", "veraPDF program file"),
    Setting::choice(
        "invoices_default_vat_category",
        VAT_CATEGORIES,
        "S",
        "Default VAT category",
    ),
    Setting::text(
        "invoices_default_vat_exemption_reason",
        "",
        "Default VAT exemption reason",
    ),
    Setting::text(
        "invoices_default_vat_exemption_code",
        "",
        "Default VAT exemption code",
    ),
    Setting::bool("sdi_enabled", false, "Send bills to the Italian SDI"),
    Setting::text("sdi_transport_url", "", "SDI transport address"),
    Setting::secret("sdi_transport_token", "SDI transport token"),
    Setting::int("sdi_timeout", "30", "SDI timeout in seconds"),
    Setting::text("sdi_transmitter_id", "", "SDI transmitter code"),
    // Kiosk
    Setting::bool("kiosk_mode_enabled", false, "Kiosk mode"),
    Setting::int(
        "kiosk_auto_logout_minutes",
        "15",
        "Kiosk signs out after minutes",
    ),
    Setting::bool(
        "kiosk_allow_camera_scanning",
        true,
        "Kiosk may use the camera",
    ),
    Setting::bool(
        "kiosk_require_reason_for_adjustments",
        false,
        "Kiosk changes need a reason",
    ),
    Setting::choice(
        "kiosk_default_movement_type",
        MOVEMENT_TYPES,
        "adjustment",
        "Kiosk default movement",
    ),
    // Backup, export, look and help
    Setting::int("backup_retention_days", "30", "Keep backups for days"),
    Setting::text("backup_time", "02:00", "Backup time of day"),
    Setting::choice("export_delimiter", DELIMITERS, ",", "CSV export delimiter"),
    Setting::text("mail_test_recipient", "", "Address for test mails"),
    Setting::bool("ai_enabled", false, "AI helper"),
    Setting::choice("ai_provider", AI_PROVIDERS, "ollama", "AI provider"),
    Setting::text("ai_base_url", "", "AI server address"),
    Setting::text("ai_model", "", "AI model"),
    Setting::secret("ai_api_key", "AI API key"),
    Setting::choice("ai_routing_strategy", AI_ROUTING, "", "AI routing strategy"),
    Setting::int("ai_timeout_seconds", "30", "AI timeout in seconds"),
    Setting::int("ai_context_limit", "40", "AI context limit"),
    Setting::text("ai_system_prompt", "", "AI system prompt"),
    Setting::text(
        "version_check_github_repo",
        "",
        "GitHub repository for the update check (owner/name)",
    ),
    Setting::text(
        "version_check_cache",
        "",
        "Last release answer of the update check",
    ),
    Setting::int(
        "version_check_cache_at",
        "0",
        "When the update check was cached",
    ),
];

/// The settings a person keeps: the look, profile and mail reminders.
pub const PERSON: &[Setting] = &[
    Setting::text("email", "", "E-mail address").person(),
    Setting::bool("email_notifications", true, "Send me mail").person(),
    Setting::bool("notification_remind_to_log", false, "Remind me to log time").person(),
    Setting::choice("theme_preference", LIGHT_DARK, "system", "Light or dark").person(),
    Setting::choice("theme_name", THEMES, "default", "Theme").person(),
    Setting::text("theme_accent_color", "", "Accent colour").person(),
    Setting::choice(
        "theme_sidebar_style",
        SIDEBAR_STYLES,
        "default",
        "Menu style",
    )
    .person(),
    Setting::choice("theme_font_size", FONT_SIZES, "base", "Letters").person(),
    Setting::choice(
        "theme_border_radius",
        BORDER_RADII,
        "default",
        "Corner shape",
    )
    .person(),
    Setting::text(
        "dismissed_release_version",
        "",
        "Release the update note was hidden for",
    )
    .person(),
];

pub fn area() -> Area {
    Area::new("settings")
        .settings(OFFICE)
        .settings(PERSON)
        .settings_page(
            "office",
            &[
                "timezone",
                "app_base_url",
                "currency",
                "date_format",
                "time_format",
                "company_name",
                "allow_self_register",
                "portal_allowed_custom_domains",
            ],
        )
        .settings_page(
            "company",
            &[
                "company_name",
                "company_address",
                "company_email",
                "company_phone",
                "company_website",
                "company_street",
                "company_postcode",
                "company_city",
                "company_country",
                "company_tax_id",
                "company_codice_fiscale",
                "company_regime_fiscale",
                "company_provincia",
                "company_iban",
                "company_bic",
                "company_bank_info",
            ],
        )
        .settings_page(
            "timers",
            &[
                "rounding_minutes",
                "rounding_method",
                "rounding_minimum_minutes",
                "rounding_enforce_global",
                "single_active_timer",
                "idle_timeout_minutes",
                "idle_unanswered_action",
                "idle_auto_stop_hours",
            ],
        )
        .settings_page(
            "time_entry",
            &[
                "time_entry_require_task",
                "time_entry_require_description",
                "time_entry_description_min_length",
                "default_daily_working_hours",
                "hour_limits_enabled",
                "hour_limit_email_enabled",
                "daily_hour_limit",
                "weekly_hour_limit",
                "hour_limit_enforcement",
                "compliance_enabled",
                "compliance_jurisdiction_preset",
                "compliance_standard_daily_hours",
                "compliance_standard_weekly_hours",
                "compliance_break_after_hours",
                "compliance_min_break_minutes",
                "compliance_min_daily_rest_hours",
                "compliance_attendance_retention_years",
                "compliance_require_workday_registration",
                "auto_break_enabled",
                "auto_break_after_hours",
                "auto_break_duration_minutes",
            ],
        )
        .settings_page(
            "invoices",
            &[
                "invoice_pdf_template",
                "invoice_prefix",
                "invoice_number_pattern",
                "invoice_start_number",
                "invoice_terms",
                "invoice_notes",
                "invoice_group_time_entries",
                "pdf_credit_line",
                "quote_prefix",
                "quote_number_pattern",
                "quote_start_number",
            ],
        )
        .settings_page(
            "einvoice",
            &[
                "peppol_enabled",
                "peppol_sender_endpoint_id",
                "peppol_sender_scheme_id",
                "peppol_sender_country",
                "peppol_provider",
                "peppol_transport_mode",
                "peppol_sml_url",
                "peppol_native_cert_path",
                "peppol_native_key_path",
                "peppol_access_point_url",
                "peppol_access_point_timeout",
                "peppol_access_point_token",
                "peppol_inbox_enabled",
                "invoices_peppol_compliant",
                "invoices_zugferd_pdf",
                "invoices_pdfa3_compliant",
                "invoices_validate_export",
                "invoices_verapdf_path",
                "invoices_default_vat_category",
                "invoices_default_vat_exemption_reason",
                "invoices_default_vat_exemption_code",
                "sdi_enabled",
                "sdi_transport_url",
                "sdi_transport_token",
                "sdi_timeout",
                "sdi_transmitter_id",
            ],
        )
        .settings_page(
            "work",
            &[
                "kiosk_mode_enabled",
                "kiosk_auto_logout_minutes",
                "kiosk_allow_camera_scanning",
                "kiosk_require_reason_for_adjustments",
                "kiosk_default_movement_type",
                "backup_retention_days",
                "backup_time",
                "export_delimiter",
                "mail_test_recipient",
                "ai_enabled",
                "ai_provider",
                "ai_base_url",
                "ai_model",
                "ai_api_key",
                "ai_routing_strategy",
                "ai_timeout_seconds",
                "ai_context_limit",
                "ai_system_prompt",
                "version_check_github_repo",
            ],
        )
        .settings_page(
            "mail",
            &[
                "mail_enabled",
                "mail_server",
                "mail_port",
                "mail_use_tls",
                "mail_use_ssl",
                "mail_username",
                "mail_password",
                "mail_default_sender",
                "mail_test_recipient",
            ],
        )
        .settings_page("profile", &["email"])
        .settings_page(
            "notifications",
            &["email_notifications", "notification_remind_to_log"],
        )
        .settings_page(
            "look",
            &[
                "theme_preference",
                "theme_name",
                "theme_accent_color",
                "theme_sidebar_style",
                "theme_font_size",
                "theme_border_radius",
            ],
        )
        .routes(|r| {
            r.get(
                "/_health",
                Need::public("watching that the program runs"),
                api::live_health,
            )
            .get(
                "/_ready",
                Need::public("checking that the program is ready"),
                api::ready,
            )
            .get(
                "/api/health",
                Need::public("watching that the program runs"),
                api::health_ok,
            )
            .get("/api/v1/info", Need::public("API information"), api::info)
            .get(
                "/uploads/logos/{filename}",
                Need::public("logo on the sign-in screen and in bills"),
                api::logo_file,
            )
            .post("/api/theme", Need::signed_in(), api::set_theme)
            .get(
                "/api/v1/settings/logo",
                Need::perm("manage_settings"),
                api::logo_state,
            )
            .post(
                "/api/v1/settings/logo",
                Need::perm("manage_settings"),
                api::upload_logo,
            )
            .delete(
                "/api/v1/settings/logo",
                Need::perm("manage_settings"),
                api::remove_logo,
            )
            .get(
                "/api/v1/admin/modules",
                Need::perm("manage_settings"),
                api::modules,
            )
            .put(
                "/api/v1/admin/modules",
                Need::perm("manage_settings"),
                api::save_modules,
            )
            .post(
                "/api/v1/admin/modules/preset",
                Need::perm("manage_settings"),
                api::apply_preset,
            )
            .get(
                "/api/v1/admin/email/config",
                Need::perm("manage_settings"),
                api::email_config,
            )
            .put(
                "/api/v1/admin/email/config",
                Need::perm("manage_settings"),
                api::save_email_config,
            )
            .get(
                "/api/v1/admin/email/status",
                Need::perm("manage_settings"),
                api::email_status,
            )
            .post(
                "/api/v1/admin/email/test",
                Need::perm("manage_settings"),
                api::test_email,
            )
            .get(
                "/api/v1/email-templates",
                Need::perm("manage_settings"),
                api::list_templates,
            )
            .post(
                "/api/v1/email-templates",
                Need::perm("manage_settings"),
                api::create_template,
            )
            .get(
                "/api/v1/email-templates/{id}",
                Need::perm("manage_settings"),
                api::get_template,
            )
            .put(
                "/api/v1/email-templates/{id}",
                Need::perm("manage_settings"),
                api::update_template,
            )
            .delete(
                "/api/v1/email-templates/{id}",
                Need::perm("manage_settings"),
                api::delete_template,
            )
            .post(
                "/api/v1/email-templates/{id}/send-test",
                Need::perm("manage_settings"),
                api::test_template,
            )
            .get(
                "/api/v1/system",
                Need::perm("view_system_info"),
                api::system,
            )
            .get(
                "/api/v1/system/logs",
                Need::perm("view_system_info"),
                api::logs,
            )
            .post(
                "/api/v1/system/jobs/{name}/run",
                Need::perm("manage_settings"),
                api::run_job,
            )
            .get("/api/version/check", Need::admin(), api::version_check)
            .post("/api/version/dismiss", Need::admin(), api::version_dismiss)
        })
        .job(Job::every(
            "process_remind_to_log",
            3600,
            store::process_remind_to_log,
        ))
}

twb_core::export_types!(
    "settings",
    store::ModuleInfo,
    store::PresetInfo,
    store::ClientChoice,
    store::ModulesView,
    store::EmailTemplate,
    store::EmailConfig,
    store::EmailStatus,
    store::EmailStatusSettings,
    store::SystemInfo,
    store::HealthChecks,
    store::JobInfo,
    store::VersionCheck,
    store::LogoState,
    api::ModulesInput,
    api::PresetInput,
    api::TemplateInput,
    api::TemplateTestInput,
    api::EmailConfigInput,
    api::MessageReply,
    api::Logs,
    twb_core::Page<store::EmailTemplate>,
    twb_core::ListQuery,
);
