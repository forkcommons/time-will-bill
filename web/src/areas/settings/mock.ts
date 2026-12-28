// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { EmailConfig, EmailStatus, EmailTemplate, JobInfo, LogoState, MessageReply, ModulesView, SystemInfo, VersionCheck } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

const defaults: Record<string, Record<string, unknown>> = {
  office: { timezone: "Europe/Amsterdam", app_base_url: "", currency: "EUR", date_format: "YYYY-MM-DD", time_format: "24h", company_name: "Example Office", portal_allowed_custom_domains: false },
  company: { company_name: "Example Office", company_address: "Main street 1", company_email: "office@example.test", company_phone: "", company_website: "", company_street: "", company_postcode: "", company_city: "Ghent", company_country: "BE", company_tax_id: "", company_codice_fiscale: "", company_regime_fiscale: "RF01", company_provincia: "", company_iban: "", company_bic: "", company_bank_info: "" },
  timers: { rounding_minutes: 1, rounding_method: "nearest", rounding_minimum_minutes: 0, rounding_enforce_global: false, single_active_timer: true, idle_timeout_minutes: 30, idle_unanswered_action: "review", idle_auto_stop_hours: 0 },
  time_entry: { time_entry_require_task: false, time_entry_require_description: false, time_entry_description_min_length: 20, default_daily_working_hours: 8, hour_limits_enabled: true, hour_limit_email_enabled: true, daily_hour_limit: 10, weekly_hour_limit: 48, hour_limit_enforcement: "soft_email", compliance_enabled: false, compliance_jurisdiction_preset: "custom", compliance_standard_daily_hours: 8, compliance_standard_weekly_hours: 38, compliance_break_after_hours: 6, compliance_min_break_minutes: 15, compliance_min_daily_rest_hours: 11, compliance_attendance_retention_years: 10, compliance_require_workday_registration: false, auto_break_enabled: false, auto_break_after_hours: 6, auto_break_duration_minutes: 30 },
  invoices: { invoice_pdf_template: "visual", invoice_prefix: "INV", invoice_number_pattern: "{PREFIX}-{YYYY}{MM}{DD}-{SEQ}", invoice_start_number: 1000, invoice_terms: "Payment is due within 30 days of invoice date.", invoice_notes: "Thank you for your business!", invoice_group_time_entries: true, pdf_credit_line: false, quote_prefix: "QUO", quote_number_pattern: "{PREFIX}-{YYYY}{MM}{DD}-{SEQ}", quote_start_number: 1 },
  einvoice: { peppol_enabled: false, peppol_sender_endpoint_id: "", peppol_sender_scheme_id: "", peppol_sender_country: "", peppol_provider: "generic", peppol_transport_mode: "generic", peppol_sml_url: "", peppol_native_cert_path: "", peppol_native_key_path: "", peppol_access_point_url: "", peppol_access_point_timeout: 30, peppol_access_point_token: "", peppol_inbox_enabled: false, invoices_peppol_compliant: false, invoices_zugferd_pdf: false, invoices_pdfa3_compliant: false, invoices_validate_export: false, invoices_verapdf_path: "", invoices_default_vat_category: "S", invoices_default_vat_exemption_reason: "", invoices_default_vat_exemption_code: "", sdi_enabled: false, sdi_transport_url: "", sdi_transport_token: "", sdi_timeout: 30, sdi_transmitter_id: "" },
  work: { kiosk_mode_enabled: false, kiosk_auto_logout_minutes: 15, kiosk_allow_camera_scanning: true, kiosk_require_reason_for_adjustments: false, kiosk_default_movement_type: "adjustment", export_delimiter: ",", ai_enabled: false, ai_provider: "ollama", ai_base_url: "", ai_model: "", ai_api_key: "", ai_routing_strategy: "", ai_timeout_seconds: 30, ai_context_limit: 40, ai_system_prompt: "", version_check_github_repo: "" },
  profile: { email: "sam@example.test" },
  notifications: { email_notifications: true, notification_remind_to_log: false },
  look: { theme_preference: "system", theme_name: "default", theme_accent_color: "", theme_sidebar_style: "default", theme_font_size: "base", theme_border_radius: "default" },
  network: { allow_private_addresses: false },
  diagnostics: { slow_query_log_ms: 0, slow_request_log_ms: 0, perf_query_profile: false },
};

export function mock(): MockRoute[] {
  const pages: Record<string, Record<string, unknown>> = JSON.parse(JSON.stringify(defaults)) as Record<string, Record<string, unknown>>;
  let logo: LogoState = { has_logo: false, logo_url: null };
  const moduleList: ModulesView["modules"] = [
    { id: "projects", name: "Projects", description: "Project management", category: "core", default_enabled: true, requires_admin: false, admin_only_when_disabled: false, depends_on: [], enabled: true },
    { id: "timer", name: "Time Tracking", description: "Time entry and timer management", category: "core", default_enabled: true, requires_admin: false, admin_only_when_disabled: false, depends_on: [], enabled: true },
    { id: "weekly_goals", name: "Weekly Goals", description: "Weekly time goals tracking", category: "time_tracking", default_enabled: true, requires_admin: false, admin_only_when_disabled: false, depends_on: [], enabled: true },
    { id: "clients", name: "Clients", description: "Client management", category: "crm", default_enabled: true, requires_admin: false, admin_only_when_disabled: true, depends_on: [], enabled: true },
    { id: "leads", name: "Leads", description: "Sales leads", category: "crm", default_enabled: true, requires_admin: false, admin_only_when_disabled: false, depends_on: ["clients"], enabled: true },
    { id: "invoices", name: "Bills", description: "Bills and invoices", category: "finance", default_enabled: true, requires_admin: false, admin_only_when_disabled: false, depends_on: ["clients"], enabled: true },
    { id: "quotes", name: "Quotes", description: "Quotes", category: "finance", default_enabled: true, requires_admin: false, admin_only_when_disabled: false, depends_on: ["clients"], enabled: true },
    { id: "client_portal", name: "Client Portal", description: "Client-facing portal", category: "advanced", default_enabled: true, requires_admin: false, admin_only_when_disabled: false, depends_on: ["clients"], enabled: true },
  ];
  const presetDefs: [string, string, string][] = [
    ["office", "A small office", "Time, clients, projects, estimates, invoices, expenses, approvals and reports. No warehouse or sales tools."],
    ["solo", "Focus mode (just me)", "Timer-first: track time, Focus/Pomodoro sessions, weekly goals, projects, clients, and invoices. Hides CRM, inventory, and team tools."],
    ["team", "A team or agency", "Adds planning, collaboration and approvals: calendar, Kanban, Gantt, chat and quotes."],
    ["compliance", "We have compliance or audit needs", "Adds approval chains, scheduled and custom reports, mileage, per diem and workflows."],
    ["everything", "Show me everything", "Enable every module, including CRM, inventory and kiosk. You can switch things off later."],
  ];
  let disabled: string[] = [];
  let locked: number | null = null;
  const view = (): ModulesView => ({
    modules: moduleList.map((m) => ({ ...m, enabled: m.category === "core" || !disabled.includes(m.id) })),
    categories: ["core", "time_tracking", "crm", "finance", "advanced"],
    disabled_module_ids: [...disabled],
    presets: presetDefs.map(([value, label, description]) => ({ value, label, description, enabled_count: value === "everything" ? moduleList.length : 5, total_count: moduleList.length })),
    locked_client_id: locked,
    clients: [{ id: 1, name: "Example Client" }],
  });


  const lookVars = (look: Record<string, unknown>) => {
    const accents: Record<string, string> = { ocean: "#0ea5e9", forest: "#16a34a", sunset: "#ea580c", lavender: "#7c3aed", rose: "#e11d48", slate: "#475569", "high-contrast": "#000000" };
    const own = String(look.theme_accent_color ?? "");
    const accent = /^#[0-9a-fA-F]{6}$/.test(own) ? own : accents[String(look.theme_name ?? "default")] ?? "#1B4D89";
    const rgb = [1, 3, 5].map((i) => parseInt(accent.slice(i, i + 2), 16));
    const toward = (target: number, f: number) => rgb.map((c) => Math.round(c + (target - c) * f));
    const hex = (c: number[]) => `#${c.map((v) => v.toString(16).padStart(2, "0")).join("")}`;
    const lum = (c: number[]) => {
      const lin = (v: number) => { const x = v / 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; };
      return 0.2126 * lin(c[0]!) + 0.7152 * lin(c[1]!) + 0.0722 * lin(c[2]!);
    };
    let light = accent;
    for (let i = 0; i <= 40; i += 1) { const c = toward(0, i / 40 * 0.9); if (lum(c) <= 0.13) { light = hex(c); break; } }
    let dark = accent;
    for (let i = 0; i <= 40; i += 1) { const c = toward(255, i / 40 * 0.9); if (lum(c) >= 0.30) { dark = hex(c); break; } }
    const sidebar = String(look.theme_sidebar_style ?? "default");
    return [
      { name: "--twb-accent-light", value: light },
      { name: "--twb-accent-dark", value: dark },
      { name: "--twb-accent-strong-light", value: hex(toward(0, 0.2)) },
      { name: "--twb-accent-strong-dark", value: hex(toward(255, 0.2)) },
      { name: "--twb-on-accent-light", value: "#ffffff" },
      { name: "--twb-on-accent-dark", value: "#0b1626" },
      { name: "--radius", value: look.theme_border_radius === "none" ? "0px" : look.theme_border_radius === "full" ? "999px" : "8px" },
      { name: "--twb-font-size", value: look.theme_font_size === "sm" ? "14px" : look.theme_font_size === "lg" ? "18px" : "16px" },
      { name: "--twb-sidebar-width", value: sidebar === "compact" ? "12rem" : sidebar === "minimal" ? "8rem" : "15rem" },
    ];
  };
  const lookReply = () => ({ ...pages.look, theme_vars: lookVars(pages.look ?? {}) });

  let config: EmailConfig = { enabled: false, server: "", port: 587, use_tls: true, use_ssl: false, username: "", password_set: false, default_sender: "", test_recipient: "" };
  const status = (): EmailStatus => ({
    configured: Boolean(config.server && config.server !== "localhost" && !(config.use_tls && config.use_ssl)),
    settings: { server: config.server || "Not configured", port: config.port ? String(config.port) : "Not configured", username: config.username || "Not configured", password_set: config.password_set, use_tls: config.use_tls, use_ssl: config.use_ssl, default_sender: config.default_sender || "Not configured" },
    errors: config.server && config.server !== "localhost" ? [] : ["Mail server not configured or set to localhost"],
    warnings: config.default_sender ? [] : ["Default sender email should be configured with a real email address"],
    source: "database",
  });

  let templates: EmailTemplate[] = [
    { id: 1, name: "Welcome", description: "Sent with bills", html: "<p>Hello {{ invoice.client_name }}</p>", css: "p { color: #1b4d89; }", is_default: true, created_at: now, updated_at: now },
  ];
  const jobs: JobInfo[] = [
    { name: "core.mail", schedule: "every 30 seconds", last_started_at: "2026-03-04T09:59:00Z", last_finished_at: "2026-03-04T09:59:00Z", ok: true, error: null },
    { name: "core.cleanup", schedule: "daily at 03:10", last_started_at: null, last_finished_at: null, ok: null, error: null },
    { name: "process_remind_to_log", schedule: "every 60 minutes", last_started_at: null, last_finished_at: null, ok: null, error: null },
  ];
  const system = (): SystemInfo => ({
    version: "0.1.1", data_folder: "/data/time-will-bill", database_size_bytes: 262144, database_size_mb: 0.25,
    total_users: 3, total_projects: 4, total_entries: 120, active_timers: 1,
    health: { status: "healthy", database: "healthy", disk: "ok" },
    jobs,
  });
  const version: VersionCheck = { update_available: false, current_version: "0.1.1", latest_version: null, release_notes: null, published_at: null, release_url: null };

  return [
    ["GET", "/api/v1/settings/look", () => ok(lookReply())],
    ["PUT", "/api/v1/settings/look", ({ body }) => {
      pages.look = { ...pages.look, ...(body as Record<string, unknown>) };
      return ok(lookReply());
    }],
    ["GET", "/api/v1/settings/logo", () => ok(logo)],
    ["POST", "/api/v1/settings/logo", () => { logo = { has_logo: true, logo_url: "/mark.svg" }; return ok(logo); }],
    ["DELETE", "/api/v1/settings/logo", () => { logo = { has_logo: false, logo_url: null }; return ok(logo); }],
    ["GET", "/api/v1/settings/:page", ({ params }) => {
      const page = pages[params.page ?? ""];
      return page ? ok(page) : problem(404, "There is no such settings page.");
    }],
    ["PUT", "/api/v1/settings/:page", ({ params, body }) => {
      const page = pages[params.page ?? ""];
      if (!page) return problem(404, "There is no such settings page.");
      const next = { ...page, ...(body as Record<string, unknown>) };
      for (const key of Object.keys(next)) if (key.endsWith("_token") || key.endsWith("_key") || key === "password") next[key] = "";
      pages[params.page ?? ""] = next;
      return ok(next);
    }],
    ["GET", "/api/v1/admin/modules", () => ok(view())],
    ["PUT", "/api/v1/admin/modules", ({ body }) => {
      const input = body as { disabled_module_ids?: string[]; locked_client_id?: number };
      disabled = input.disabled_module_ids ?? [];
      locked = input.locked_client_id ?? null;
      return ok(view());
    }],
    ["POST", "/api/v1/admin/modules/preset", ({ body }) => {
      const preset = (body as { preset?: string }).preset ?? "";
      disabled = preset === "everything" ? [] : ["leads", "quotes", "client_portal"];
      return ok(view());
    }],
    ["GET", "/api/v1/admin/email/config", () => ok(config)],
    ["PUT", "/api/v1/admin/email/config", ({ body }) => {
      const input = body as Partial<EmailConfig> & { password?: string };
      config = {
        enabled: Boolean(input.enabled), server: String(input.server ?? ""), port: Number(input.port ?? 587),
        use_tls: Boolean(input.use_tls), use_ssl: Boolean(input.use_ssl), username: String(input.username ?? ""),
        password_set: config.password_set || Boolean(input.password), default_sender: String(input.default_sender ?? ""),
        test_recipient: String(input.test_recipient ?? ""),
      };
      const reply: MessageReply = { success: true, message: "Email configuration saved successfully" };
      return ok(reply);
    }],
    ["GET", "/api/v1/admin/email/status", () => ok(status())],
    ["POST", "/api/v1/admin/email/test", () => ok({ success: true, message: "Test email sent successfully" })],
    ["GET", "/api/v1/email-templates", ({ query }) => ok(paged(templates, query))],
    ["POST", "/api/v1/email-templates", ({ body }) => {
      const input = body as { name: string; description?: string; html: string; css?: string; is_default: boolean };
      const tpl: EmailTemplate = {
        id: Math.max(0, ...templates.map((t) => t.id)) + 1, name: input.name, description: input.description || null,
        html: input.html || null, css: input.css || null, is_default: Boolean(input.is_default), created_at: now, updated_at: now,
      };
      if (tpl.is_default) templates = templates.map((t) => ({ ...t, is_default: false }));
      templates = [...templates, tpl];
      return ok({ email_template: tpl }, 201);
    }],
    ["GET", "/api/v1/email-templates/:id", ({ params }) => {
      const tpl = templates.find((t) => t.id === Number(params.id));
      return tpl ? ok({ email_template: tpl }) : problem(404, "Email template not found");
    }],
    ["PUT", "/api/v1/email-templates/:id", ({ params, body }) => {
      const found = templates.find((t) => t.id === Number(params.id));
      if (!found) return problem(404, "Email template not found");
      const input = body as { name: string; description?: string; html: string; css?: string; is_default: boolean };
      const updated: EmailTemplate = {
        ...found, name: input.name, description: input.description || null, html: input.html || null, css: input.css || null,
        is_default: Boolean(input.is_default), updated_at: now,
      };
      if (updated.is_default) templates = templates.map((t) => ({ ...t, is_default: t.id === updated.id }));
      templates = templates.map((t) => (t.id === updated.id ? updated : t));
      return ok({ email_template: updated });
    }],
    ["DELETE", "/api/v1/email-templates/:id", ({ params }) => {
      templates = templates.filter((t) => t.id !== Number(params.id));
      return ok({ ok: true });
    }],
    ["POST", "/api/v1/email-templates/:id/send-test", () => ok({ success: true, message: "Test email sent successfully to test@example.test" })],
    ["GET", "/api/v1/system", () => ok(system())],
    ["GET", "/api/v1/system/status", () => ok({ warnings: [], failed_events: [] })],
    ["POST", "/api/v1/system/events/:id/retry", () => ok({ ok: true })],
    ["GET", "/api/v1/system/logs", () => ok({ file: "twb.2026-03-04.log", items: ["10:00:00 INFO Time Will Bill runs", "09:59:00 INFO job core.mail ran"] })],
    ["POST", "/api/v1/system/jobs/:name/run", ({ params }) => {
      const job = jobs.find((j) => j.name === params.name);
      if (!job) return problem(404, "No such job.");
      job.last_started_at = now;
      job.last_finished_at = now;
      job.ok = true;
      return ok({ ok: true, name: job.name });
    }],
    ["GET", "/api/version/check", () => ok(version)],
    ["POST", "/api/version/dismiss", () => ok({ ok: true })],
    ["POST", "/api/theme", ({ body }) => {
      const theme = (body as { theme?: string }).theme ?? "system";
      return ok({ success: true, theme: theme === "system" || !theme ? "system" : theme });
    }],
    ["GET", "/api/v1/info", () => ok({ app_version: "0.1.1", api_version: "v1", setup_required: false, enabled_modules: [], documentation_url: "/api/v1/openapi.json", authentication: "API Token", endpoints: {}, timezone: "Europe/Amsterdam", default_locale: "en" })],
  ];
}
