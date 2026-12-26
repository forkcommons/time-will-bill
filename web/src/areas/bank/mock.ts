// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { MatchSuggestion, PaymentView, QueueItem } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

function line(id: number, over: Partial<QueueItem> = {}): QueueItem {
  return {
    id,
    account_label: "Operating account",
    booking_date: "2026-03-04",
    amount: 100,
    currency: "EUR",
    counterparty: null,
    reference: null,
    match_status: "pending",
    matched_invoice_id: null,
    matched_payment_id: null,
    created_at: now,
    updated_at: now,
    suggestions: [],
    ...over,
  };
}

export function mock(): MockRoute[] {
  const suggestion = (invoice_id: number, invoice_number: string, outstanding_amount: number, score: number): MatchSuggestion => ({
    invoice_id,
    invoice_number,
    client_name: "Example Client",
    total_amount: outstanding_amount,
    outstanding_amount,
    currency: "EUR",
    score,
  });
  let rows: QueueItem[] = [
    line(1, {
      amount: 100,
      counterparty: "Acme",
      reference: "INV-100",
      suggestions: [suggestion(10, "INV-100", 100, 7), suggestion(11, "INV-101", 100.05, 1.95)],
    }),
    line(2, {
      booking_date: "2026-03-03",
      amount: -12.5,
      counterparty: "Corner shop",
      reference: "Card payment",
    }),
    line(3, {
      booking_date: "2026-03-02",
      amount: 250,
      counterparty: "Bolt",
      reference: "INV-200",
      match_status: "matched",
      matched_invoice_id: 12,
      matched_payment_id: 501,
    }),
    line(4, {
      booking_date: "2026-03-01",
      amount: 40,
      counterparty: "Other",
      reference: "Refund",
      match_status: "ignored",
    }),
  ];

  const payment = (invoice_id: number, amount: number): PaymentView => ({
    id: 9001,
    invoice_id,
    amount,
    currency: "EUR",
    payment_date: "2026-03-04",
    method: "bank_transfer",
    reference: "INV-100",
    notes: "Bank reconciliation txn #1",
    status: "completed",
    received_by: 1,
    gateway_transaction_id: null,
    gateway_fee: null,
    net_amount: amount,
    created_at: now,
    updated_at: now,
  });

  return [
    ["GET", "/api/v1/bank/transactions", ({ query }) => {
      const status = query.get("status") ?? "pending";
      const shown = status ? rows.filter((row) => row.match_status === status) : rows;
      return ok({ transactions: shown, total: shown.length });
    }],
    ["POST", "/api/v1/bank/import", () => {
      const created = line(99, {
        amount: 75,
        counterparty: "Example Supplier",
        reference: "INV-900",
        suggestions: [suggestion(20, "INV-900", 75, 7)],
      });
      rows = [created, ...rows];
      return ok({ success: true, message: "1 transactions imported", imported: 1, transactions: [created] }, 201);
    }],
    ["POST", "/api/v1/bank/transactions/:id/confirm", ({ params, body }) => {
      const row = rows.find((item) => item.id === Number(params.id));
      if (!row) return problem(404, "Bank transaction not found", { error_code: "not_found" });
      const invoice_id = Number((body as { invoice_id?: unknown } | null)?.invoice_id ?? 0);
      if (!invoice_id) return problem(400, "Invoice is required");
      row.match_status = "matched";
      row.matched_invoice_id = invoice_id;
      row.matched_payment_id = 9001;
      row.updated_at = now;
      return ok({ success: true, message: "Matched", transaction: row, payment: payment(invoice_id, Math.abs(row.amount)) });
    }],
    ["POST", "/api/v1/bank/transactions/:id/ignore", ({ params }) => {
      const row = rows.find((item) => item.id === Number(params.id));
      if (!row) return problem(404, "Bank transaction not found", { error_code: "not_found" });
      if (row.match_status === "matched") return problem(409, "Cannot ignore a matched transaction", { error_code: "already_matched" });
      row.match_status = "ignored";
      row.updated_at = now;
      return ok({ success: true, message: "Ignored", transaction: row });
    }],
  ];
}
