import { Badge, t, type Field } from "../../kit";
import type { RecurringInvoice } from "./types/index.ts";

export const API = "/api/v1/recurring-invoices";
export const FREQUENCIES = ["daily", "weekly", "monthly", "yearly"] as const;

export function frequencyLabel(frequency: string): string {
  switch (frequency) {
    case "daily":
      return t("Daily");
    case "weekly":
      return t("Weekly");
    case "monthly":
      return t("Monthly");
    case "yearly":
      return t("Yearly");
    default:
      return frequency;
  }
}

export function frequencyOptions() {
  return FREQUENCIES.map((value) => ({ value, label: frequencyLabel(value) }));
}

export function billStatusLabel(status: string): string {
  switch (status) {
    case "draft":
      return t("Draft");
    case "issued":
      return t("Issued");
    case "sent":
      return t("Sent");
    case "overdue":
      return t("Overdue");
    case "paid":
      return t("Paid");
    case "cancelled":
      return t("Cancelled");
    case "written_off":
      return t("Written off");
    default:
      return status;
  }
}

export function StatusBadge({ active }: { active: boolean }) {
  return <Badge tone={active ? "good" : "neutral"}>{active ? t("Active") : t("Inactive")}</Badge>;
}

export function scheduleText(item: RecurringInvoice): string {
  return t("Every {interval} {frequency}", { interval: item.interval, frequency: frequencyLabel(item.frequency) });
}

export interface NamedChoice {
  id: number;
  name: string;
}

export function templateFields(projects: NamedChoice[], clients: NamedChoice[]): Field[] {
  return [
    { name: "name", label: t("Template Name"), type: "text", required: true, maxLength: 200 },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      required: true,
      options: projects.map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "client_id",
      label: t("Client"),
      type: "choice",
      required: true,
      options: clients.map((c) => ({ value: String(c.id), label: c.name })),
    },
    { name: "frequency", label: t("Frequency"), type: "choice", required: true, options: frequencyOptions() },
    {
      name: "interval",
      label: t("Interval"),
      type: "number",
      help: t("Every N periods (for example every 2 weeks)"),
      presets: ["1", "2", "3", "6", "12"].map((v) => ({ value: v, label: v })),
    },
    { name: "next_run_date", label: t("Next Run Date"), type: "date", required: true },
    { name: "end_date", label: t("End Date"), type: "date", help: t("Optional. The template stops after this day.") },
    { name: "due_date_days", label: t("Due Date (Days from Issue)"), type: "number" },
    { name: "tax_rate", label: t("Tax Rate (%)"), type: "number" },
    { name: "tax2_rate", label: t("Second tax (%)"), type: "number", help: t("Leave empty when there is only one tax.") },
    {
      name: "tax2_compound",
      label: t("How the second tax works"),
      type: "choice",
      options: [
        { value: "0", label: t("on the price") },
        { value: "1", label: t("on the price plus the first tax") },
      ],
    },
    { name: "client_name", label: t("Client Name"), type: "text", help: t("Leave empty to use the name of the chosen client.") },
    { name: "client_email", label: t("Client Email"), type: "text", help: t("Leave empty to use the email of the chosen client.") },
    { name: "client_address", label: t("Client Address"), type: "textarea" },
    { name: "notes", label: t("Notes"), type: "textarea" },
    { name: "terms", label: t("Terms"), type: "textarea" },
    { name: "auto_send", label: t("Automatically send invoices via email when generated"), type: "switch" },
    { name: "auto_include_time_entries", label: t("Automatically include unbilled time entries"), type: "switch" },
  ];
}

export function templateValues(
  item: RecurringInvoice | undefined,
  defaults: { next_run_date: string; currency_code?: string },
): Record<string, unknown> {
  if (!item) {
    return {
      frequency: "monthly",
      interval: 1,
      next_run_date: defaults.next_run_date,
      due_date_days: 30,
      tax_rate: 0,
      tax2_compound: "0",
      auto_send: false,
      auto_include_time_entries: true,
    };
  }
  return {
    name: item.name,
    project_id: String(item.project_id),
    client_id: String(item.client_id),
    frequency: item.frequency,
    interval: item.interval,
    next_run_date: item.next_run_date,
    end_date: item.end_date ?? "",
    due_date_days: item.due_date_days,
    tax_rate: item.tax_rate,
    tax2_rate: item.tax2_rate ?? "",
    tax2_compound: item.tax2_compound ? "1" : "0",
    client_name: item.client_name,
    client_email: item.client_email ?? "",
    client_address: item.client_address ?? "",
    notes: item.notes ?? "",
    terms: item.terms ?? "",
    auto_send: item.auto_send,
    auto_include_time_entries: item.auto_include_time_entries,
  };
}

/** The body the program wants: whole numbers as numbers, empty values left for the server. */
export function templateBody(values: Record<string, unknown>, extra?: Record<string, unknown>): Record<string, unknown> {
  const body: Record<string, unknown> = { ...values, ...extra };
  for (const key of ["interval", "due_date_days", "tax_rate", "tax2_rate"]) {
    if (typeof body[key] === "string" && body[key] === "") delete body[key];
  }
  return body;
}
