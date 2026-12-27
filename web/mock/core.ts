// The doors that the frame and the kit page use.
import { ok, paged, problem, type MockRoute } from "./handle.ts";

export function core(): MockRoute[] {
  let signedIn = true;
  let setupNeeded = false;
  let kit: Record<string, unknown> = { office_name: "Example Office", rounding_minutes: 6, idle: true };
  const settings: Record<string, unknown> = { office_name: "Example Office", currency: "EUR", timezone: "Europe/Amsterdam", week_start_day: 1, time_format: "24h", ui_show_expenses: true, ui_show_weekly_goals: true };
  return [
    ["GET", "/api/v1/me", () => (signedIn ? ok({ user: { id: 1, username: "sam", name: "Sam Example", is_admin: true }, permissions: ["see_prices","see_costs"], modules: ["activity_feed","analytics","auth","billing_entities","budget_alerts","calendar","client_entities","client_portal","clients","contacts","custom_reports","deals","expenses","gamification","gantt","import_export","integrations","inventory","invoice_approvals","invoices","issues","kanban","kiosk","leads","main","mileage","payment_gateways","payments","per_diem","project_templates","projects","quotes","recurring_invoices","recurring_tasks","reports","saved_filters","scheduled_reports","tasks","team_chat","time_approvals","time_entry_templates","timer","timesheet","weekly_goals","workday","workflows"], settings }) : problem(401, "Please sign in."))],
    ["PATCH", "/api/v1/me/settings", () => ok({ ok: true })],
    ["POST", "/api/v1/auth/login", ({ body }) => {
      const input = body as { username: string; password: string; code?: string };
      if (input.password === "wrong") return problem(401, "Invalid username or password");
      if (input.username === "two" && !input.code) return ok({ second_step: true });
      signedIn = true;
      return ok({ ok: true });
    }],
    ["POST", "/api/v1/auth/logout", () => {
      signedIn = false;
      return ok({ ok: true });
    }],
    ["POST", "/api/v1/auth/forgot", () => ok({ ok: true })],
    ["GET", "/api/v1/push/config", () => ok({ enabled: true, public_key: "BExamplePublicKeyForThePretendProgram000000000000000000000000000000000000" })],
    ["GET", "/api/v1/auth/providers", () =>
      ok({
        auth_method: "local",
        includes_local: true,
        includes_ldap: false,
        includes_oidc: false,
        includes_saml: false,
        requires_password_form: true,
        allows_passwordless_login: false,
        forgot_password_available: true,
        oidc_configured: false,
        ldap_enabled: false,
        saml_enabled: false,
      })],
    ["GET", "/api/v1/setup/state", () => ok({ needed: setupNeeded })],
    ["POST", "/api/v1/setup", () => {
      setupNeeded = false;
      return ok({ ok: true }, 201);
    }],
    // Only for the walk and tests: show the first-start page.
    ["POST", "/api/v1/mock", ({ body }) => {
      setupNeeded = Boolean((body as { setup_needed?: boolean }).setup_needed);
      return ok({ ok: true });
    }],
    ["GET", "/api/v1/kit/settings", () => ok(kit)],
    ["PUT", "/api/v1/kit/settings", ({ body }) => {
      kit = { ...(body as Record<string, unknown>) };
      return ok(kit);
    }],
    ["GET", "/api/v1/kit/rows", ({ query }) => {
      const q = (query.get("q") ?? "").toLowerCase();
      const rows = Array.from({ length: 34 }, (_, i) => ({ id: i + 1, name: `Matter ${i + 1}`, amount: 120.5 + i * 37, date: `2026-0${(i % 9) + 1}-1${i % 9}`, open: i % 3 !== 0 }));
      return ok(paged(rows.filter((r) => r.name.toLowerCase().includes(q) && (!query.get("open") || String(r.open) === query.get("open"))), query));
    }],
    ["DELETE", "/api/v1/kit/rows", () => ok({ ok: true })],
  ];
}
