// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, paged, type MockRoute } from "../../../mock/handle.ts";
import type { Detail, Row, Summary } from "./types/index.ts";

const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);

export function mock(): MockRoute[] {
  const row = (id: number, client_name: string, status: string, total: number, paid: number, due: number): Row => ({
    id, invoice_number: `INV-00000${id}`, printed_number: null, client_id: id, client_name, project_id: id, project_name: "Harbour lease",
    issue_date: day(due - 30), due_date: day(due), status, payment_status: paid ? "fully_paid" : "unpaid", currency_code: "EUR",
    total_amount: total, amount_paid: paid, outstanding: status === "draft" || status === "paid" ? 0 : total - paid,
    is_overdue: status === "overdue", days_overdue: status === "overdue" ? -due : 0,
  });
  const rows = [row(1, "Example Client", "draft", 1190, 0, 30), row(2, "Second Client with a rather long company name", "sent", 4820.5, 0, 12), row(3, "Example Client", "overdue", 260, 0, -20), row(4, "Third Client", "paid", 990, 990, -3)];
  const sums: Summary[] = [{ currency_code: "EUR", total_invoices: 4, total_amount: 7260.5, paid_amount: 990, fully_paid_amount: 990, partially_paid_amount: 0, overdue_amount: 260, outstanding_amount: 5080.5 }];
  const detail = (bill: Row): Detail => ({
    ...bill, project_name: bill.project_name, printed_number_edited: false, client_email: "billing@example.com", client_address: "1 Example Street",
    client_entity_id: null, buyer_reference: null, quote_id: null, recurring_invoice_id: null, subtotal: bill.total_amount / 1.19, tax_rate: 19,
    tax_amount: bill.total_amount - bill.total_amount / 1.19, tax2_rate: null, tax2_compound: false, tax2_amount: 0, payment_date: null,
    payment_method: null, payment_reference: null, payment_notes: null, late_fee_amount: 0, discount_percent: 0, discount_amount: 0,
    notes: "Thank you for the work together.", terms: "Payable within 30 days.", vat_category: null, vat_exemption_reason: null,
    vat_exemption_code: null, cig: null, cup: null, template_id: null, pdf_template_ref: null, reminder_policy_id: null, billing_entity_id: null,
    payment_account_id: null, payment_details_text: null, number_series_id: null, period_start: null, period_end: null, hours_layout: null,
    line_template: null, costs_layout: null, attach_receipts: false, attach_bills: false, written_off_date: null, written_off_reason: null,
    written_off_from: null, cancel_reason: null, reissue_of_id: null, reissued_as_id: null, created_by: 1, created_at: `${day(-1)}T08:00:00Z`,
    updated_at: `${day(-1)}T08:00:00Z`, warnings: [], approval: null, approval_block: null, other_lines: [],
    items: [{
      id: 1, invoice_id: bill.id, description: "Review of the lease and its annexes", quantity: 10, unit_price: 100, total_amount: 1000, tax_rate: null,
      tax2_applies: true, vat_category: null, discount_percent: 0, discount_amount: 0, position: 0, time_entry_ids: "1", kind: "time",
      description_edited: false, quantity_edited: false, price_edited: false, stock_item_id: null, warehouse_id: null, cost_ids: [],
      entries: [{ id: 1, user_id: 1, person: "Sam Example", project_id: 1, project: "Harbour lease", task_id: null, task: null, client_id: null, date: day(-4), start_time: `${day(-4)}T09:00:00Z`, notes: null, duration_seconds: 36000 }],
    }],
    tax_lines: [{ kind: "first", tax_rate: 19, compound: false, tax_amount: bill.total_amount - bill.total_amount / 1.19 }],
    link: bill.status === "draft" ? null : { token: "example", path: "/public/bills/example", created_at: `${day(-1)}T08:00:00Z` },
    emails: bill.status === "draft" ? [] : [{ id: 1, recipient_email: "billing@example.com", subject: "Invoice", sent_at: `${day(-1)}T09:00:00Z`, status: "sent", opened_count: 0 }],
    sent_copies: bill.status === "draft" ? [] : [{ id: 1, number: bill.invoice_number, total_amount: bill.total_amount, currency_code: "EUR", how: "email", created_at: `${day(-1)}T09:00:00Z` }],
  });
  const find = (id: string | undefined) => rows.find((r) => r.id === Number(id));
  const missing = () => problem(404, "Invoice not found");
  const one = (id: string | undefined) => {
    const bill = find(id);
    return bill ? ok({ invoice: detail(bill), warnings: [] }) : missing();
  };
  return [
    ["GET", "/api/v1/invoices", ({ query }) => {
      const status = query.get("status");
      return ok({ ...paged(rows.filter((r) => !status || r.status === status), query), summary: sums });
    }],
    ["GET", "/api/v1/invoices/form-context", () => ok({
      projects: [{ id: 1, name: "Harbour lease" }],
      seller: { billing_enabled: false, billing_entities: [], billing_entity_data: {} },
      bill_to: { client_entities_enabled: false, client_entity_data: null },
    })],
    ["GET", "/api/v1/invoices/work-options", () => ok({
      entries: [{ id: 2, user_id: 1, person: "Sam Example", project_id: 1, project: "Harbour lease", task_id: null, task: null, client_id: null, date: day(-2), start_time: `${day(-2)}T09:00:00Z`, notes: "Call with the port office", duration_seconds: 5400 }],
      costs: [], fees: [], expenses: [], goods: [],
    })],
    ["GET", "/api/v1/invoices/number-preview", () => ok({ series: false })],
    ["POST", "/api/v1/invoices/:id/regroup", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/apply-template", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/regroup-costs", ({ params }) => one(params.id)],
    ["GET", "/api/v1/invoices/:id", ({ params }) => one(params.id)],
    ["GET", "/api/v1/invoices/:id/addable", () => ok({ entries: [], new_entry_ids: [], costs: [], fees: [], expenses: [], goods: [] })],
    ["GET", "/api/v1/invoice-approvals", () => ok({ approvals: [{ id: 1, invoice_id: 1, invoice_number: "INV-000001", client_name: "Example Client", status: "pending", stages: [{ stage_number: 1, approver_id: 1, status: "pending", comments: null, approved_at: null, rejected_at: null }], current_stage: 1, total_stages: 1, requested_by: 1, requested_at: `${day(-1)}T08:00:00Z`, approved_by: null, approved_at: null, rejected_by: null, rejected_at: null, rejection_reason: null }] })],
    ["GET", "/api/v1/invoice-approvals/approvers", () => ok({ approvers: [{ id: 1, name: "Sam Example" }] })],
    ["POST", "/api/v1/invoices", ({ body }) => ((body as { client_id?: number }).client_id ? one("1") : problem(400, "Please choose a client.", { fields: { client_id: "Please choose a client." } }))],
    ["POST", "/api/v1/invoices/from-work", () => ok({ invoice: detail(rows[0]!), warnings: [] }, 201)],
    ["POST", "/api/v1/invoices/:id/status", ({ params, body }) => {
      const bill = find(params.id);
      if (!bill) return missing();
      bill.status = (body as { new_status: string }).new_status;
      return one(params.id);
    }],
  ];
}
