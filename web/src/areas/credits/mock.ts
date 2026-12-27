// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { CreditNoteItem, CreditNoteView } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

const item = (id: number, note: number, description: string, quantity: number, price: number, total: number, discount: number, position: number): CreditNoteItem => ({
  id, credit_note_id: note, description, quantity, unit_price: price, total_amount: total, tax_rate: null,
  tax2_applies: true, vat_category: null, discount_percent: 0, discount_amount: discount, position,
  invoice_item_id: null, created_at: now,
});

export function mock(): MockRoute[] {
  const notes: CreditNoteView[] = [
    {
      id: 1, invoice_id: 2, credit_number: "CN-2026-001", amount: 108.9, reason: "Goodwill", created_by: 1,
      created_at: now, updated_at: now, status: "issued", issue_date: "2026-03-04", currency_code: "EUR",
      subtotal: 90, tax_amount: 18.9, tax2_amount: 0, total_amount: 108.9, tax_rate: 21, tax2_rate: null,
      tax2_compound: false, vat_category: null, notes: "Goodwill", invoice_number: "INV-000002",
      client_name: "Example Client",
      items: [item(1, 1, "Review of the lease", 1, 100, 90, 10, 0)],
      tax_lines: [{ kind: "first", rate: 21, compound: false, taxable: 90, amount: 18.9 }],
    },
    {
      id: 2, invoice_id: 1, credit_number: "CN-2026-002", amount: 20, reason: "Small credit", created_by: 1,
      created_at: now, updated_at: now, status: "draft", issue_date: null, currency_code: "EUR",
      subtotal: 20, tax_amount: 0, tax2_amount: 0, total_amount: 20, tax_rate: 0, tax2_rate: null,
      tax2_compound: false, vat_category: null, notes: "Small credit", invoice_number: "INV-000001",
      client_name: "Example Client",
      items: [item(2, 2, "Small credit", 1, 20, 20, 0, 0)],
      tax_lines: [{ kind: "first", rate: 0, compound: false, taxable: 20, amount: 0 }],
    },
  ];
  const find = (id: string | undefined) => notes.find((n) => n.id === Number(id));
  const missing = () => problem(404, "Credit note not found");
  return [
    ["GET", "/api/v1/credit-notes", ({ query }) => {
      const invoice = query.get("invoice_id");
      const shown = notes.filter((n) => !invoice || n.invoice_id === Number(invoice));
      return ok({ ...paged(shown, query), credit_notes: paged(shown, query).items });
    }],
    ["GET", "/api/v1/credit-notes/:id", ({ params }) => {
      const note = find(params.id);
      return note ? ok({ credit_note: note }) : missing();
    }],
    ["POST", "/api/v1/credit-notes", ({ body }) => {
      const input = body as { invoice_id: number; kind?: string; amount?: number; reason?: string; description?: string };
      const kind = input.kind ?? "amount";
      const amount = kind === "amount" ? Number(input.amount ?? 0) : 100;
      const nextId = Math.max(0, ...notes.map((n) => n.id)) + 1;
      const note: CreditNoteView = {
        id: nextId, invoice_id: Number(input.invoice_id), credit_number: `CN-2026-${String(nextId).padStart(3, "0")}`,
        amount, reason: input.reason ?? "", created_by: 1, created_at: now, updated_at: now,
        status: kind === "full" ? "issued" : "draft", issue_date: kind === "full" ? "2026-03-04" : null,
        currency_code: "EUR", subtotal: amount, tax_amount: 0, tax2_amount: 0, total_amount: amount,
        tax_rate: 0, tax2_rate: null, tax2_compound: false, vat_category: null, notes: input.reason ?? "",
        invoice_number: "INV-000002", client_name: "Example Client",
        items: [item(nextId * 10, nextId, kind === "amount" ? (input.description || input.reason || "Credit") : "Credit line", 1, amount, amount, 0, 0)],
        tax_lines: [{ kind: "first", rate: 0, compound: false, taxable: amount, amount: 0 }],
      };
      notes.unshift(note);
      return ok({ message: "Credit note created successfully", credit_note: note }, 201);
    }],
    ["POST", "/api/v1/credit-notes/:id/issue", ({ params }) => {
      const note = find(params.id);
      if (!note) return missing();
      note.status = "issued";
      note.issue_date = "2026-03-04";
      return ok({ message: `Credit note ${note.credit_number} issued.`, credit_note: note });
    }],
    ["GET", "/api/v1/credit-notes/:id/pdf", () => ok({})],
    ["GET", "/api/v1/credit-notes/:id/ubl", () => ok({})],
    ["GET", "/api/v1/credit-notes/:id/fatturapa", () => ok({})],
    ["DELETE", "/api/v1/credit-notes/:id", ({ params }) => {
      const at = notes.findIndex((n) => n.id === Number(params.id));
      if (at < 0) return missing();
      notes.splice(at, 1);
      return ok({ message: "Credit note deleted successfully" });
    }],
  ];
}
