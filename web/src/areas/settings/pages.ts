// The fields of the settings pages. The program keeps and checks the values; these lists say how to show them.
import type { Field } from "../../kit/form.ts";
import { t } from "../../kit/t.ts";

const choices = (pairs: [string, string][]) => pairs.map(([value, label]) => ({ value, label: t(label) }));

export const timezoneOptions = () => {
  const zones = Intl.supportedValuesOf("timeZone");
  return (zones.includes("UTC") ? zones : ["UTC", ...zones]).map((z) => ({ value: z, label: z }));
};

export const currencyOptions = () => Intl.supportedValuesOf("currency").map((c) => ({ value: c, label: c }));

export const officeFields = (currentTimezone?: string, currentCurrency?: string): Field[] => {
  const zones = timezoneOptions();
  if (currentTimezone && !zones.some((z) => z.value === currentTimezone)) zones.unshift({ value: currentTimezone, label: currentTimezone });
  const currencies = currencyOptions();
  if (currentCurrency && !currencies.some((c) => c.value === currentCurrency)) currencies.unshift({ value: currentCurrency, label: currentCurrency });
  return [
    { name: "timezone", label: t("Time zone of the office"), type: "choice", required: true, options: zones },
    { name: "app_base_url", label: t("Web address of the program"), type: "text", placeholder: t("https://time.example.com"), help: t("Used in links in mails and reminders. Leave empty on one computer.") },
    { name: "currency", label: t("Currency"), type: "choice", required: true, options: currencies },
    {
      name: "date_format", label: t("Date format"), type: "choice", required: true,
      options: choices([["YYYY-MM-DD", "Year-month-day (2026-12-31)"], ["MM/DD/YYYY", "Month/day/year (12/31/2026)"], ["DD/MM/YYYY", "Day/month/year (31/12/2026)"], ["DD.MM.YYYY", "Day.month.year (31.12.2026)"]]),
    },
    { name: "time_format", label: t("Time format"), type: "choice", required: true, options: choices([["24h", "24 hours"], ["12h", "12 hours (AM/PM)"]]) },
    { name: "company_name", label: t("Office name"), type: "text", required: true },
    { name: "portal_allowed_custom_domains", label: t("The client portal may use other domain names"), type: "switch" },
  ];
};

export const companyFields = (): Field[] => [
  { name: "company_address", label: t("Address"), type: "textarea" },
  { name: "company_email", label: t("Office e-mail"), type: "text" },
  { name: "company_phone", label: t("Office phone"), type: "text" },
  { name: "company_website", label: t("Office web site"), type: "text" },
  { name: "company_street", label: t("Street and number"), type: "text" },
  { name: "company_postcode", label: t("Postcode"), type: "text" },
  { name: "company_city", label: t("City"), type: "text" },
  { name: "company_country", label: t("Country code (two letters)"), type: "text", maxLength: 2, placeholder: t("BE") },
  { name: "company_tax_id", label: t("Tax number"), type: "text" },
  { name: "company_codice_fiscale", label: t("Codice fiscale"), type: "text", maxLength: 16 },
  {
    name: "company_regime_fiscale", label: t("Regime fiscale"), type: "choice", required: true,
    options: choices([["RF01", "RF01 — Ordinary"], ["RF02", "RF02 — Minimum taxpayers"], ["RF04", "RF04 — Farmers"], ["RF05", "RF05 — Fishermen"], ["RF15", "RF15 — Flat rate"], ["RF19", "RF19 — Flat tax"]]),
  },
  { name: "company_provincia", label: t("Provincia"), type: "text", maxLength: 2 },
  { name: "company_iban", label: t("IBAN"), type: "text" },
  { name: "company_bic", label: t("BIC"), type: "text" },
  { name: "company_bank_info", label: t("Bank details on bills"), type: "textarea" },
];

export const timerFields = (): Field[] => [
  {
    name: "rounding_minutes", label: t("Rounding interval"), type: "choice", required: true,
    options: choices([["1", "No rounding (exact time)"], ["5", "5 minutes"], ["10", "10 minutes"], ["15", "15 minutes"], ["30", "30 minutes"], ["60", "1 hour"]]),
  },
  { name: "idle_timeout_minutes", label: t("Idle check after minutes"), type: "number", required: true, help: t("After this time without activity the program asks the person: still working?") },
  {
    name: "idle_unanswered_action", label: t("When the idle check is not answered"), type: "choice", required: true,
    options: choices([["review", "Flag for review (the timer keeps running)"], ["auto_stop", "Stop the timer and keep the idle time"]]),
  },
  { name: "idle_auto_stop_hours", label: t("Idle safety cap in hours"), type: "number", help: t("Only for review mode: stop a flagged timer after this many hours. 0 turns the cap off.") },
  {
    name: "rounding_method", label: t("Rounding method"), type: "choice", required: true,
    options: choices([["nearest", "Nearest"], ["up", "Always up"], ["down", "Always down"], ["boundary", "Boundary (start down, end up)"]]),
  },
  {
    name: "rounding_minimum_minutes", label: t("Shortest entry in minutes"), type: "choice", required: true,
    options: choices([["0", "No minimum"], ["5", "5 minutes"], ["10", "10 minutes"], ["15", "15 minutes"], ["30", "30 minutes"], ["60", "1 hour"]]),
  },
  { name: "rounding_enforce_global", label: t("Enforce rounding for all people"), type: "switch" },
  { name: "single_active_timer", label: t("One running timer for each person"), type: "switch", help: t("The database always keeps one running timer for each person.") },
];

export const timeEntryFields = (): Field[] => [
  { name: "time_entry_require_task", label: t("A time entry needs a task"), type: "switch" },
  { name: "time_entry_require_description", label: t("A time entry needs a description"), type: "switch" },
  { name: "time_entry_description_min_length", label: t("Shortest description in letters"), type: "number" },
  { name: "default_daily_working_hours", label: t("Default working hours a day"), type: "number", help: t("Hours between 0.5 and 24.") },
  { name: "hour_limits_enabled", label: t("Working time limits"), type: "switch" },
  { name: "hour_limit_email_enabled", label: t("Send a mail about a time limit"), type: "switch" },
  { name: "daily_hour_limit", label: t("Daily hour limit"), type: "number" },
  { name: "weekly_hour_limit", label: t("Weekly hour limit"), type: "number" },
  {
    name: "hour_limit_enforcement", label: t("How a time limit works"), type: "choice", required: true,
    options: choices([["soft_email", "Send a mail and keep the hours"], ["blocking", "Stop the entry"]]),
  },
  { name: "compliance_enabled", label: t("Attendance rules for compliance"), type: "switch" },
  {
    name: "compliance_jurisdiction_preset", label: t("Attendance rules preset"), type: "choice", required: true,
    options: choices([["custom", "Own rules"], ["belgium", "Belgium"], ["eu_generic", "EU general"]]),
  },
  { name: "compliance_standard_daily_hours", label: t("Standard daily hours"), type: "number" },
  { name: "compliance_standard_weekly_hours", label: t("Standard weekly hours"), type: "number" },
  { name: "compliance_break_after_hours", label: t("A break is needed after hours"), type: "number" },
  { name: "compliance_min_break_minutes", label: t("Shortest break in minutes"), type: "number" },
  { name: "compliance_min_daily_rest_hours", label: t("Daily rest in hours"), type: "number" },
  { name: "compliance_attendance_retention_years", label: t("Keep attendance records for years"), type: "number" },
  { name: "compliance_require_workday_registration", label: t("Start and end of the workday must be recorded"), type: "switch" },
  { name: "auto_break_enabled", label: t("Take a break off automatically"), type: "switch" },
  { name: "auto_break_after_hours", label: t("Automatic break after hours"), type: "number" },
  { name: "auto_break_duration_minutes", label: t("Automatic break in minutes"), type: "number" },
];

export const invoiceFields = (): Field[] => [
  { name: "invoice_pdf_template", label: t("Default bill template"), type: "text", placeholder: t("visual"), help: t("visual, builtin:simple, or html:<number> of a saved template.") },
  { name: "invoice_prefix", label: t("Bill number prefix"), type: "text" },
  { name: "invoice_number_pattern", label: t("Bill number pattern"), type: "text", placeholder: t("INV-{YYYY}{MM}{DD}-{SEQ}") },
  { name: "invoice_start_number", label: t("First bill number"), type: "number" },
  { name: "invoice_terms", label: t("Payment terms on bills"), type: "textarea" },
  { name: "invoice_notes", label: t("Notes on bills"), type: "textarea" },
  { name: "invoice_group_time_entries", label: t("Group the hours on a bill"), type: "switch" },
  { name: "pdf_credit_line", label: t("Small line at the foot of PDFs"), type: "switch" },
  { name: "quote_prefix", label: t("Quote number prefix"), type: "text" },
  { name: "quote_number_pattern", label: t("Quote number pattern"), type: "text", placeholder: t("QUO-{YYYY}{MM}{DD}-{SEQ}") },
  { name: "quote_start_number", label: t("First quote number"), type: "number" },
];

export const einvoiceFields = (): Field[] => [
  { name: "peppol_enabled", label: t("Peppol e-invoices"), type: "switch" },
  { name: "peppol_sender_endpoint_id", label: t("Peppol sender endpoint"), type: "text" },
  { name: "peppol_sender_scheme_id", label: t("Peppol sender scheme"), type: "text" },
  { name: "peppol_sender_country", label: t("Peppol sender country"), type: "text", maxLength: 2 },
  { name: "peppol_provider", label: t("Peppol provider"), type: "text" },
  { name: "peppol_transport_mode", label: t("Peppol transport"), type: "choice", required: true, options: choices([["generic", "Access point (generic)"], ["native", "Direct (native)"]]) },
  { name: "peppol_sml_url", label: t("Peppol SML address"), type: "text" },
  { name: "peppol_native_cert_path", label: t("Certificate file for native Peppol"), type: "text" },
  { name: "peppol_native_key_path", label: t("Key file for native Peppol"), type: "password", help: t("Stored sealed and never shown again. Leave empty to keep the saved key file.") },
  { name: "peppol_access_point_url", label: t("Peppol access point address"), type: "text" },
  { name: "peppol_access_point_timeout", label: t("Peppol access point timeout in seconds"), type: "number" },
  { name: "peppol_access_point_token", label: t("Peppol access point token"), type: "password" },
  { name: "peppol_inbox_enabled", label: t("Get incoming Peppol documents"), type: "switch" },
  { name: "invoices_peppol_compliant", label: t("Make bills Peppol compliant"), type: "switch" },
  { name: "invoices_zugferd_pdf", label: t("Put XML in the bill PDF (ZUGFeRD)"), type: "switch" },
  { name: "invoices_pdfa3_compliant", label: t("Make the PDF PDF/A-3"), type: "switch" },
  { name: "invoices_validate_export", label: t("Check the PDF with veraPDF"), type: "switch" },
  { name: "invoices_verapdf_path", label: t("veraPDF program file"), type: "text" },
  {
    name: "invoices_default_vat_category", label: t("Default VAT category"), type: "choice", required: true,
    options: choices([["S", "S — Standard rate"], ["Z", "Z — Zero rated"], ["E", "E — Exempt"], ["AE", "AE — Reverse charge"], ["K", "K — Intra-Community"], ["G", "G — Export outside EU"], ["O", "O — Not subject to VAT"]]),
  },
  { name: "invoices_default_vat_exemption_reason", label: t("Default VAT exemption reason"), type: "text" },
  { name: "invoices_default_vat_exemption_code", label: t("Default VAT exemption code"), type: "text" },
  { name: "sdi_enabled", label: t("Send bills to the Italian SDI"), type: "switch" },
  { name: "sdi_transport_url", label: t("SDI transport address"), type: "text" },
  { name: "sdi_transport_token", label: t("SDI transport token"), type: "password" },
  { name: "sdi_timeout", label: t("SDI timeout in seconds"), type: "number" },
  { name: "sdi_transmitter_id", label: t("SDI transmitter code"), type: "text", maxLength: 16 },
];

export const workFields = (): Field[] => [
  { name: "kiosk_mode_enabled", label: t("Kiosk mode"), type: "switch" },
  { name: "kiosk_auto_logout_minutes", label: t("Kiosk signs out after minutes"), type: "number" },
  { name: "kiosk_allow_camera_scanning", label: t("Kiosk may use the camera"), type: "switch" },
  { name: "kiosk_require_reason_for_adjustments", label: t("Kiosk changes need a reason"), type: "switch" },
  {
    name: "kiosk_default_movement_type", label: t("Kiosk default movement"), type: "choice", required: true,
    options: choices([["adjustment", "Adjustment"], ["transfer", "Transfer"], ["sale", "Sale"], ["rent", "Rent"], ["purchase", "Purchase"]]),
  },
  { name: "export_delimiter", label: t("CSV export delimiter"), type: "choice", required: true, options: choices([[",", "Comma (,)"], [";", "Semicolon (;)"], ["\t", "Tab"]]) },
  { name: "ai_enabled", label: t("AI helper"), type: "switch" },
  {
    name: "ai_provider", label: t("AI provider"), type: "choice", required: true,
    options: choices([["ollama", "Ollama"], ["openai", "OpenAI"], ["anthropic", "Anthropic"], ["gemini", "Gemini"], ["orcarouter", "Orca Router"], ["atlascloud", "Atlas Cloud"], ["litellm", "LiteLLM"], ["openai_compatible", "OpenAI compatible"]]),
  },
  { name: "ai_base_url", label: t("AI server address"), type: "text", placeholder: t("http://127.0.0.1:11434") },
  { name: "ai_model", label: t("AI model"), type: "text" },
  { name: "ai_api_key", label: t("AI API key"), type: "password" },
  { name: "ai_routing_strategy", label: t("AI routing strategy"), type: "choice", options: choices([["cost", "Lowest cost"], ["quality", "Best quality"], ["balanced", "Balanced"]]) },
  { name: "ai_timeout_seconds", label: t("AI timeout in seconds"), type: "number" },
  { name: "ai_context_limit", label: t("AI context limit"), type: "number" },
  { name: "ai_system_prompt", label: t("AI system prompt"), type: "textarea" },
  { name: "version_check_github_repo", label: t("Update check repository (owner/name)"), type: "text", placeholder: t("owner/repo"), help: t("Empty means that the program does not look for a newer release.") },
];

export const profileFields = (): Field[] => [
  { name: "email", label: t("E-mail address"), type: "text", autoComplete: "email" },
];

export const notificationFields = (): Field[] => [
  { name: "email_notifications", label: t("Send me mail"), type: "switch" },
  { name: "notification_remind_to_log", label: t("Remind me to log time"), type: "switch", help: t("A mail in the hour of the reminder when no hours are logged that day.") },
];

export const networkFields = (): Field[] => [
  {
    name: "allow_private_addresses",
    label: t("Allow calls to addresses in your own network"),
    type: "switch",
    help: t("This lets the program call servers on your own computer or office network, such as an AI server, a calendar server, a webhook receiver, an error report server or a metrics collector. Without it, the program refuses such addresses. Turn it on only when you trust those servers. Administrators only. Off by default."),
  },
];

export const diagnosticsFields = (): Field[] => [
  {
    name: "slow_query_log_ms",
    label: t("Log SQL statements slower than milliseconds (0 = off)"),
    type: "number",
    help: t("Only the SQL text goes into the log, never the values. 0 turns the log off."),
  },
  {
    name: "slow_request_log_ms",
    label: t("Log requests slower than milliseconds (0 = off)"),
    type: "number",
    help: t("The log names the method, the route pattern, the status and the time. Never the full address, the query or the body. 0 turns the log off."),
  },
  {
    name: "perf_query_profile",
    label: t("Count SQL statements for the slow request log"),
    type: "switch",
    help: t("When it is on, the slow request line also shows how many SQL statements the request ran."),
  },
];

export const lookFields = (): Field[] => [
  { name: "theme_preference", label: t("Light or dark"), type: "choice", required: true, options: choices([["light", "Light"], ["dark", "Dark"], ["system", "Like the system"]]) },
  {
    name: "theme_name", label: t("Theme"), type: "choice", required: true,
    options: choices([["default", "Default"], ["ocean", "Ocean"], ["forest", "Forest"], ["sunset", "Sunset"], ["lavender", "Lavender"], ["rose", "Rose"], ["slate", "Slate"], ["high-contrast", "High contrast"]]),
  },
  { name: "theme_accent_color", label: t("Accent colour"), type: "text", placeholder: t("#1b4d89"), help: t("Six hex digits, like #1b4d89. Leave empty for the theme colour.") },
  { name: "theme_sidebar_style", label: t("Menu style"), type: "choice", required: true, options: choices([["default", "Default"], ["compact", "Compact"], ["minimal", "Minimal"]]) },
  { name: "theme_font_size", label: t("Letters"), type: "choice", required: true, options: choices([["sm", "Small"], ["base", "Normal"], ["lg", "Large"]]) },
  { name: "theme_border_radius", label: t("Corner shape"), type: "choice", required: true, options: choices([["none", "Square"], ["default", "Soft"], ["full", "Full"]]) },
];
