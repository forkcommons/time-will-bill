// Which menu entries this person sees: permission, module and the menu switch (`ui_show_*`).
import type { MenuEntry } from "../kit/area.ts";
import { allowed, type Access, type Me } from "../kit/me.ts";

/** The old `ui_show_*` key of a menu id. */
export const MENU_SWITCH: Record<string, string> = {
  calendar: "ui_show_calendar",
  project_templates: "ui_show_project_templates",
  gantt: "ui_show_gantt_chart",
  kanban: "ui_show_kanban_board",
  weekly_goals: "ui_show_weekly_goals",
  issues: "ui_show_issues",
  quotes: "ui_show_quotes",
  reports: "ui_show_reports",
  custom_reports: "ui_show_report_builder",
  scheduled_reports: "ui_show_scheduled_reports",
  invoice_approvals: "ui_show_invoice_approvals",
  payment_gateways: "ui_show_payment_gateways",
  recurring_invoices: "ui_show_recurring_invoices",
  payments: "ui_show_payments",
  mileage: "ui_show_mileage",
  per_diem: "ui_show_per_diem",
  budget_alerts: "ui_show_budget_alerts",
  inventory: "ui_show_inventory",
  analytics: "ui_show_analytics",
  integrations: "ui_show_integrations",
  import_export: "ui_show_import_export",
  saved_filters: "ui_show_saved_filters",
  contacts: "ui_show_contacts",
  deals: "ui_show_deals",
  leads: "ui_show_leads",
  invoices: "ui_show_invoices",
  expenses: "ui_show_expenses",
  time_entry_templates: "ui_show_time_entry_templates",
  workflows: "ui_show_workflows",
  time_approvals: "ui_show_time_approvals",
  activity_feed: "ui_show_activity_feed",
  recurring_tasks: "ui_show_recurring_tasks",
  team_chat: "ui_show_team_chat",
  client_portal: "ui_show_client_portal",
  kiosk: "ui_show_kiosk",
};

export function entryAllowed(me: Me, entry: Access & Pick<MenuEntry, "id">): boolean {
  if (!allowed(me, entry)) return false;
  const key = MENU_SWITCH[entry.id];
  return !key || me.settings[key] !== false;
}
