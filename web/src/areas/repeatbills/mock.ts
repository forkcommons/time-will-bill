// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { GeneratedBill, GeneratedInvoice, RecurringInvoice } from "./types/index.ts";

const NOW = "2026-03-04T10:00:00Z";
const day = (offset: number) => new Date(Date.parse(`${NOW.slice(0, 10)}T00:00:00Z`) + offset * 86400000).toISOString().slice(0, 10);

export function mock(): MockRoute[] {
  let items: RecurringInvoice[] = [
    {
      id: 1,
      name: "Monthly retainer",
      project_id: 1,
      client_id: 1,
      frequency: "monthly",
      interval: 1,
      next_run_date: day(2),
      start_date: day(-28),
      end_date: null,
      client_name: "Example Client",
      client_email: "billing@example.test",
      client_address: "1 Main Street",
      due_date_days: 30,
      tax_rate: 21,
      tax2_rate: null,
      tax2_compound: false,
      currency_code: "EUR",
      notes: "Monthly support retainer.",
      terms: "Net 30 days.",
      template_id: null,
      auto_send: true,
      auto_include_time_entries: true,
      is_active: true,
      created_by: 1,
      created_at: NOW,
      updated_at: NOW,
      last_generated_at: "2026-02-03T08:00:00Z",
      project_name: "Website rebuild",
    },
    {
      id: 2,
      name: "Old weekly plan",
      project_id: 2,
      client_id: 1,
      frequency: "weekly",
      interval: 2,
      next_run_date: day(-10),
      start_date: day(-60),
      end_date: day(-1),
      client_name: "Example Client",
      client_email: "billing@example.test",
      client_address: null,
      due_date_days: 14,
      tax_rate: 0,
      tax2_rate: 5,
      tax2_compound: true,
      currency_code: "EUR",
      notes: null,
      terms: null,
      template_id: null,
      auto_send: false,
      auto_include_time_entries: false,
      is_active: false,
      created_by: 1,
      created_at: NOW,
      updated_at: NOW,
      last_generated_at: null,
      project_name: "Mobile app",
    },
  ];
  let nextId = 3;
  let nextInvoice = 100;
  const bills: Record<number, GeneratedBill[]> = {
    1: [
      { id: 41, invoice_number: "INV-2026-041", issue_date: day(-28), due_date: day(2), status: "sent", total_amount: 1210, currency_code: "EUR" },
      { id: 12, invoice_number: "INV-2026-012", issue_date: day(-59), due_date: day(-29), status: "paid", total_amount: 1210, currency_code: "EUR" },
    ],
  };

  const find = (id: string | undefined) => items.find((i) => i.id === Number(id));
  const missing = () => problem(404, "Recurring invoice not found");

  const nextDate = (item: RecurringInvoice): string => {
    const step = item.interval > 0 ? item.interval : 1;
    if (item.frequency === "daily") return day(step);
    if (item.frequency === "weekly") return day(step * 7);
    if (item.frequency === "yearly") {
      const date = new Date(`${item.next_run_date}T00:00:00Z`);
      date.setUTCFullYear(date.getUTCFullYear() + step);
      return date.toISOString().slice(0, 10);
    }
    const date = new Date(`${item.next_run_date}T00:00:00Z`);
    date.setUTCMonth(date.getUTCMonth() + step);
    return date.toISOString().slice(0, 10);
  };

  const make = (body: Record<string, unknown>): RecurringInvoice => {
    const projectName = Number(body.project_id) === 2 ? "Mobile app" : "Website rebuild";
    return {
      id: nextId++,
      name: String(body.name ?? "Template"),
      project_id: Number(body.project_id) || 1,
      client_id: Number(body.client_id) || 1,
      frequency: String(body.frequency ?? "monthly"),
      interval: Number(body.interval ?? 1) || 1,
      next_run_date: String(body.next_run_date ?? day(1)),
      start_date: String(body.next_run_date ?? day(1)),
      end_date: body.end_date ? String(body.end_date) : null,
      client_name: String(body.client_name) || "Example Client",
      client_email: body.client_email ? String(body.client_email) : "billing@example.test",
      client_address: body.client_address ? String(body.client_address) : "1 Main Street",
      due_date_days: Number(body.due_date_days ?? 30),
      tax_rate: Number(body.tax_rate ?? 0),
      tax2_rate: body.tax2_rate === null || body.tax2_rate === undefined || body.tax2_rate === "" ? null : Number(body.tax2_rate),
      tax2_compound: body.tax2_compound === "1" || body.tax2_compound === true,
      currency_code: "EUR",
      notes: body.notes ? String(body.notes) : null,
      terms: body.terms ? String(body.terms) : null,
      template_id: null,
      auto_send: Boolean(body.auto_send),
      auto_include_time_entries: body.auto_include_time_entries === undefined ? true : Boolean(body.auto_include_time_entries),
      is_active: body.is_active === undefined ? true : Boolean(body.is_active),
      created_by: 1,
      created_at: NOW,
      updated_at: NOW,
      last_generated_at: null,
      project_name: projectName,
    };
  };

  return [
    ["GET", "/api/v1/recurring-invoices", ({ query }) => {
      const active = query.get("is_active");
      const client = Number(query.get("client_id")) || 0;
      const project = Number(query.get("project_id")) || 0;
      const q = (query.get("q") ?? "").toLowerCase();
      const rows = items.filter((item) =>
        (active === null || active === "" || String(item.is_active) === active) &&
        (!client || item.client_id === client) &&
        (!project || item.project_id === project) &&
        (!q || item.name.toLowerCase().includes(q) || item.client_name.toLowerCase().includes(q)));
      const page = paged(rows, query);
      return ok({ ...page, recurring_invoices: page.items });
    }],
    ["POST", "/api/v1/recurring-invoices", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      if (!input.name || !input.project_id || !input.client_id || !input.frequency || !input.next_run_date) {
        return problem(400, "Missing required fields: name, project_id, client_id, frequency, next_run_date", { code: "validation_error" });
      }
      const item = make(input);
      items = [item, ...items];
      return ok({ message: "Recurring invoice created successfully", recurring_invoice: item }, 201);
    }],
    ["GET", "/api/v1/recurring-invoices/:id", ({ params }) => {
      const item = find(params.id);
      return item ? ok({ recurring_invoice: item }) : missing();
    }],
    ["GET", "/api/v1/recurring-invoices/:id/invoices", ({ params }) => {
      if (!find(params.id)) return missing();
      return ok({ invoices: bills[Number(params.id)] ?? [] });
    }],
    ["PUT", "/api/v1/recurring-invoices/:id", ({ params, body }) => {
      const item = find(params.id);
      if (!item) return missing();
      const input = (body ?? {}) as Record<string, unknown>;
      Object.assign(item, {
        name: input.name === undefined ? item.name : String(input.name),
        project_id: input.project_id === undefined ? item.project_id : Number(input.project_id),
        client_id: input.client_id === undefined ? item.client_id : Number(input.client_id),
        frequency: input.frequency === undefined ? item.frequency : String(input.frequency),
        interval: input.interval === undefined ? item.interval : Number(input.interval),
        next_run_date: input.next_run_date ? String(input.next_run_date) : item.next_run_date,
        end_date: input.end_date ? String(input.end_date) : null,
        client_name: input.client_name === undefined ? item.client_name : String(input.client_name),
        client_email: input.client_email ? String(input.client_email) : null,
        client_address: input.client_address ? String(input.client_address) : null,
        notes: input.notes ? String(input.notes) : null,
        terms: input.terms ? String(input.terms) : null,
        due_date_days: input.due_date_days === undefined ? item.due_date_days : Number(input.due_date_days),
        tax_rate: input.tax_rate === undefined ? item.tax_rate : Number(input.tax_rate),
        tax2_rate: input.tax2_rate === null || input.tax2_rate === undefined || input.tax2_rate === "" ? null : Number(input.tax2_rate),
        tax2_compound: input.tax2_compound === "1" || input.tax2_compound === true,
        auto_send: input.auto_send === undefined ? item.auto_send : Boolean(input.auto_send),
        auto_include_time_entries: input.auto_include_time_entries === undefined ? item.auto_include_time_entries : Boolean(input.auto_include_time_entries),
        is_active: input.is_active === undefined ? item.is_active : Boolean(input.is_active),
        updated_at: NOW,
      });
      return ok({ message: "Recurring invoice updated successfully", recurring_invoice: item });
    }],
    ["DELETE", "/api/v1/recurring-invoices/:id", ({ params }) => {
      const item = find(params.id);
      if (!item) return missing();
      item.is_active = false;
      return ok({ message: "Recurring invoice deactivated successfully" });
    }],
    ["POST", "/api/v1/recurring-invoices/:id/delete", ({ params }) => {
      const item = find(params.id);
      if (!item) return missing();
      items = items.filter((i) => i.id !== item.id);
      return ok({ message: "Recurring invoice deleted successfully" });
    }],
    ["POST", "/api/v1/recurring-invoices/:id/generate", ({ params, body }) => {
      const item = find(params.id);
      if (!item) return missing();
      const force = Boolean((body as { force?: boolean } | null)?.force);
      if (!force && (item.next_run_date > day(0) || !item.is_active)) {
        return ok({ message: "No invoice generated (not due yet or inactive)" });
      }
      const invoice: GeneratedInvoice = {
        id: nextInvoice,
        invoice_number: `INV-${new Date().getFullYear()}-${String(nextInvoice).padStart(4, "0")}`,
        status: "draft",
        total_amount: 0,
        currency_code: item.currency_code,
        issue_date: day(0),
        due_date: day(item.due_date_days),
        client_id: item.client_id,
        client_name: item.client_name,
        client_email: item.client_email,
        project_id: item.project_id,
        recurring_invoice_id: item.id,
        tax_rate: item.tax_rate,
      };
      nextInvoice += 1;
      item.last_generated_at = NOW;
      item.next_run_date = nextDate(item);
      const row: GeneratedBill = {
        id: invoice.id,
        invoice_number: invoice.invoice_number,
        issue_date: invoice.issue_date,
        due_date: invoice.due_date,
        status: invoice.status,
        total_amount: invoice.total_amount,
        currency_code: invoice.currency_code,
      };
      bills[item.id] = [row, ...(bills[item.id] ?? [])];
      return ok({
        message: "Invoice generated successfully",
        invoice,
        invoice_id: invoice.id,
        invoice_number: invoice.invoice_number,
        success: true,
      }, 201);
    }],
  ];
}
