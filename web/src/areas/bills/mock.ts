// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, paged, type MockRoute } from "../../../mock/handle.ts";
import type { Detail, Row, Summary } from "./types/index.ts";

const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);

export function mock(): MockRoute[] {
  const row = (id: number, client_name: string, status: string, total: number, paid: number, due: number, printed: string | null = null): Row => ({
    id, invoice_number: `INV-00000${id}`, printed_number: printed, client_id: id, client_name, project_id: id, project_name: "Harbour lease",
    issue_date: day(due - 30), due_date: day(due), status, payment_status: paid && paid > total ? "overpaid" : paid ? "fully_paid" : "unpaid", currency_code: "EUR",
    total_amount: total, amount_paid: paid, outstanding: Math.max(0, status === "draft" || status === "paid" ? 0 : total - paid), overpaid_amount: Math.max(0, paid - total),
    is_overdue: status === "overdue", days_overdue: status === "overdue" ? -due : 0,
  });
  const rows = [row(1, "Example Client", "draft", 1190, 0, 30), row(2, "Second Client with a rather long company name", "sent", 4820.5, 0, 12), row(3, "Example Client", "overdue", 260, 0, -20), row(4, "Third Client", "paid", 990, 1190, -3), row(5, "Print Client", "draft", 300, 0, 20, "2026-007")];
  const sums: Summary[] = [{ currency_code: "EUR", total_invoices: 4, total_amount: 7260.5, paid_amount: 1190, fully_paid_amount: 990, partially_paid_amount: 0, overdue_amount: 260, outstanding_amount: 5080.5, overpaid_amount: 200 }];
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
    updated_at: `${day(-1)}T08:00:00Z`, warnings: [], approval: null, approval_block: null, other_lines: [], costs: [], expenses: [], goods: [],
    items: [{
      id: 1, invoice_id: bill.id, description: "Review of the lease and its annexes", quantity: 10, unit_price: 100, total_amount: 1000, tax_rate: null,
      tax2_applies: true, vat_category: null, discount_percent: 0, discount_amount: 0, position: 0, time_entry_ids: "1", kind: "time",
      description_edited: false, quantity_edited: false, price_edited: false, stock_item_id: null, warehouse_id: null, cost_ids: [], stock_left: null,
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
  const workEntry = { id: 2, user_id: 1, person: "Sam Example", project_id: 1, project: "Harbour lease", task_id: null, task: null, client_id: null, date: day(-2), start_time: `${day(-2)}T09:00:00Z`, notes: "Call with the port office", duration_seconds: 5400 };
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
      entries: [workEntry],
      costs: [], fees: [], expenses: [], goods: [], warnings: [],
    })],
    ["GET", "/api/v1/invoices/:id/step-1", ({ params }) => {
      const bill = find(params.id);
      if (!bill) return missing();
      return ok({
        invoice_id: bill.id, client_id: bill.client_id, client_name: bill.client_name,
        projects: [{ id: 1, name: "Harbour lease" }], project_ids: [1], client_entries: false, no_project: false,
        from: day(-30), to: day(0), issue_date: bill.issue_date, due_date: bill.due_date,
        hours_layout: "task", line_template: null, costs_layout: "cost", currency_code: bill.currency_code,
        buyer_reference: null, vat_category: null, vat_exemption_reason: null, vat_exemption_code: null,
        cig: null, cup: null, tax_rate: 19, tax2_rate: null, tax2_compound: false,
        notes: null, terms: null, placeholder: false, series: false, number: bill.invoice_number,
        printed: bill.printed_number, printed_edited: false, gap_warning: null, manual_lines: [], warnings: [],
      });
    }],
    ["POST", "/api/v1/invoices/:id/step-1", ({ params }) => one(params.id)],
    ["PUT", "/api/v1/invoices/:id/step-1", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/step-1/summary", () => ok({ warnings: [] })],
    ["GET", "/api/v1/email-templates", () => ok({ items: [{ id: 1, name: "Standard mail", description: null, html: "<p>Hello</p>", css: null, is_default: true, created_at: `${day(-1)}T08:00:00Z`, updated_at: `${day(-1)}T08:00:00Z` }], templates: [], total: 1, page: 1, per_page: 50 })],
    ["GET", "/api/v1/expense-categories", () => ok({ expense_categories: [], count: 0 })],
    ["GET", "/api/v1/inventory/choices", () => ok({ categories: [], currencies: [], items: [], suppliers: [], warehouses: [], projects: [] })],
    ["GET", "/api/v1/invoices/:id/costs/not-logged", () => ok({ rows: [] })],
    ["POST", "/api/v1/invoices/:id/costs", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/costs/link", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/costs/not-logged", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/costs/not-logged/recurring", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/expenses", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/goods/:good", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/costs/:cost/bill", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/expenses/:expense/receipt", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/expenses/:expense/approve", () => one("1")],
    ["GET", "/api/v1/invoices/:id/images", () => ok({ images: [] })],
    ["POST", "/api/v1/invoices/:id/images", ({ params }) => {
      const bill = find(params.id);
      if (!bill) return missing();
      return ok({ success: true, image: { id: 1, invoice_id: bill.id, filename: "logo.png", original_filename: "logo.png", file_size: 1024, mime_type: "image/png", position_x: 10, position_y: 10, width: 40, height: null, opacity: 1, z_index: 0, uploaded_by: 1, uploaded_at: `${day(0)}T08:00:00Z`, file_extension: ".png", is_image: true, file_size_display: "1 KB", file_size_kb: 1, file_size_mb: 0 } });
    }],
    ["POST", "/api/v1/invoices/:id/images/:image/delete", () => ok({ success: true })],
    ["POST", "/api/v1/invoices/:id/images/:image", () => ok({ success: true, image: { id: 1, invoice_id: 1, filename: "logo.png", original_filename: "logo.png", file_size: 1024, mime_type: "image/png", position_x: 10, position_y: 10, width: 40, height: null, opacity: 1, z_index: 0, uploaded_by: 1, uploaded_at: `${day(0)}T08:00:00Z`, file_extension: ".png", is_image: true, file_size_display: "1 KB", file_size_kb: 1, file_size_mb: 0 } })],
    ["GET", "/api/v1/invoices/number-preview", () => ok({ series: false })],
    ["POST", "/api/v1/invoices/:id/regroup", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/apply-template", ({ params }) => one(params.id)],
    ["POST", "/api/v1/invoices/:id/regroup-costs", ({ params }) => one(params.id)],
    ["GET", "/api/v1/invoices/:id", ({ params }) => one(params.id)],
    ["GET", "/api/v1/invoices/:id/addable", ({ params }) => {
      const bill = find(params.id);
      const isDraft = bill?.status === "draft";
      return ok({ entries: isDraft ? [workEntry] : [], new_entry_ids: isDraft ? [workEntry.id] : [], costs: [], fees: [], expenses: [], goods: [] });
    }],
    ["POST", "/api/v1/invoices/:id/add", ({ params }) => one(params.id)],
    ["DELETE", "/api/v1/invoices/:id/lines/:line", ({ params }) => one(params.id)],
    ["GET", "/api/v1/invoice-approvals", () => ok({ approvals: [{ id: 1, invoice_id: 1, invoice_number: "INV-000001", client_name: "Example Client", status: "pending", stages: [{ stage_number: 1, approver_id: 1, status: "pending", comments: null, approved_at: null, rejected_at: null }], current_stage: 0, total_stages: 1, requested_by: 1, requested_at: `${day(-1)}T08:00:00Z`, approved_by: null, approved_at: null, rejected_by: null, rejected_at: null, rejection_reason: null }] })],
    ["GET", "/api/v1/invoice-approvals/approvers", () => ok({ approvers: [{ id: 1, name: "Sam Example" }] })],
    ["POST", "/api/v1/invoices", ({ body }) => ((body as { client_id?: number }).client_id ? one("1") : problem(400, "Please choose a client.", { fields: { client_id: "Please choose a client." } }))],
    ["POST", "/api/v1/invoices/from-work", ({ body }) => {
      const asked = (body as { invoice_number?: string } | null)?.invoice_number;
      if (asked === "TAKEN-1") {
        return problem(409, "Number already taken by INV-000001", {
          code: "number_taken",
          taken: { number: "INV-000001", client: "Example Client", date: day(-30) },
          next_free: "TAKEN-1-2",
        });
      }
      return ok({ invoice: detail(rows[0]!), warnings: [] }, 201);
    }],
    ["POST", "/api/v1/invoices/:id/status", ({ params, body }) => {
      const bill = find(params.id);
      if (!bill) return missing();
      const asked = body as { new_status: string; confirm_duplicate_printed_number?: string };
      if (asked.new_status === "sent" && bill.printed_number && !asked.confirm_duplicate_printed_number) {
        return problem(409, "This client already has an invoice with this number.", { reason: "duplicate_printed_number", number_error: { printed_number: bill.printed_number, duplicate_of: { invoice_number: "INV-000004" } } });
      }
      bill.status = asked.new_status;
      return one(params.id);
    }],
  ];
}
