// The groups of the side menu and the order inside them. Ids are those of the old program.
// An area's entry whose id is not listed comes after the listed ones of its group.
import { msg } from "./t.ts";

export const MENU_GROUPS = [
  { id: "time", label: msg("Time"), order: ["dashboard", "productivity", "timer", "manual_entry", "time_entries", "timesheet", "workday", "calendar", "focus", "weekly_goals", "time_approvals", "time_entry_templates"] },
  { id: "work", label: msg("Work"), order: ["clients", "contacts", "projects", "tasks", "kanban", "gantt", "team_schedule", "issues", "project_templates", "recurring_tasks", "deals", "leads"] },
  { id: "money", label: msg("Money"), order: ["expenses", "mileage", "per_diem", "expense_approvals", "quotes", "invoices", "invoice_approvals", "recurring_invoices", "payments", "payment_gateways", "budget_alerts", "inventory"] },
  { id: "reports", label: msg("Reports"), order: ["reports", "analytics", "custom_reports", "saved_views", "scheduled_reports"] },
  { id: "team", label: msg("Team"), order: ["team_chat", "workforce", "activity_feed", "gamification", "client_portal", "kiosk"] },
  { id: "more", label: msg("More"), order: ["workflows", "integrations", "import_export", "saved_filters", "harvest_move_in", "help", "about"] },
  { id: "office", label: msg("Office settings"), order: ["admin", "users", "roles", "settings", "billing_entities", "client_entities", "modules", "invoice_templates", "quote_pdf", "email", "sso", "api_tokens", "webhooks", "audit_logs", "expense_categories", "client_surveys", "custom_fields", "system_info", "backups"] },
] as const;

/** The bar at the bottom of a phone, as in the old program; the fifth place is "Menu". */
export const PHONE_BAR: readonly string[] = ["dashboard", "manual_entry", "time_entries", "projects"];

export type GroupId = (typeof MENU_GROUPS)[number]["id"];
