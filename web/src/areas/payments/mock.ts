// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Payment, PaymentStats } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  let payments: Payment[] = [
    {
      id: 1, invoice_id: 2, amount: 100, currency: "EUR", payment_date: "2026-03-04", method: "bank_transfer",
      reference: "TX-100", notes: "First part", status: "completed", received_by: 1, gateway_transaction_id: null,
      gateway_fee: null, net_amount: 100, created_at: now, updated_at: now, invoice_number: "INV-000002",
      client_name: "Example Client",
    },
    {
      id: 2, invoice_id: 4, amount: 50, currency: "EUR", payment_date: "2026-03-03", method: "cash",
      reference: null, notes: null, status: "pending", received_by: 1, gateway_transaction_id: null,
      gateway_fee: null, net_amount: 50, created_at: now, updated_at: now, invoice_number: "INV-000004",
      client_name: "Third Client",
    },
  ];
  const find = (id: string | undefined) => payments.find((p) => p.id === Number(id));
  const missing = () => problem(404, "Payment not found");
  const stats = (): PaymentStats => ({
    total_payments: payments.length,
    total_amount: payments.reduce((sum, p) => sum + p.amount, 0),
    total_fees: 0,
    total_net: payments.reduce((sum, p) => sum + (p.net_amount ?? p.amount), 0),
    by_method: {
      bank_transfer: { count: 1, amount: 100 },
      cash: { count: 1, amount: 50 },
    },
    by_status: {
      completed: { count: 1, amount: 100 },
      pending: { count: 1, amount: 50 },
    },
    by_month: { "2026-03": { count: payments.length, amount: 150 } },
  });
  const one = (id: string | undefined) => {
    const payment = find(id);
    return payment ? ok({ payment }) : missing();
  };
  return [
    ["GET", "/api/v1/payments", ({ query }) => {
      const status = query.get("status");
      const method = query.get("method");
      const shown = payments.filter((p) => (!status || p.status === status) && (!method || p.method === method));
      const page = paged(shown, query);
      return ok({ ...page, payments: page.items });
    }],
    ["GET", "/api/v1/payments/stats", () => ok(stats())],
    ["GET", "/api/v1/payments/export", () => ok({})],
    ["GET", "/api/v1/payments/:id", ({ params }) => one(params.id)],
    ["POST", "/api/v1/payments", ({ body }) => {
      const input = body as { invoice_id: number; amount: number | string; currency?: string; payment_date?: string; method?: string; reference?: string; notes?: string; status?: string; gateway_fee?: number | string | null };
      const amount = Number(input.amount);
      const nextId = Math.max(0, ...payments.map((p) => p.id)) + 1;
      const fee = input.gateway_fee === null || input.gateway_fee === undefined || input.gateway_fee === "" ? null : Number(input.gateway_fee);
      const payment: Payment = {
        id: nextId, invoice_id: Number(input.invoice_id), amount, currency: input.currency || "EUR",
        payment_date: input.payment_date || "2026-03-04", method: input.method || null, reference: input.reference || null,
        notes: input.notes || null, status: input.status || "completed", received_by: 1, gateway_transaction_id: null,
        gateway_fee: fee, net_amount: fee === null ? amount : amount - fee, created_at: now, updated_at: now,
        invoice_number: "INV-000002", client_name: "Example Client",
      };
      payments = [payment, ...payments];
      return ok({ message: "Payment created successfully", payment }, 201);
    }],
    ["PUT", "/api/v1/payments/:id", ({ params, body }) => {
      const payment = find(params.id);
      if (!payment) return missing();
      const input = body as Record<string, unknown>;
      Object.assign(payment, {
        amount: input.amount !== undefined ? Number(input.amount) : payment.amount,
        currency: input.currency || payment.currency,
        payment_date: input.payment_date || payment.payment_date,
        method: input.method || null,
        status: input.status || payment.status,
        reference: input.reference || null,
        gateway_transaction_id: input.gateway_transaction_id || null,
        gateway_fee: input.gateway_fee === null || input.gateway_fee === "" || input.gateway_fee === undefined ? null : Number(input.gateway_fee),
        notes: input.notes || null,
        updated_at: now,
      });
      payment.net_amount = payment.gateway_fee === null ? payment.amount : payment.amount - payment.gateway_fee;
      return ok({ message: "Payment updated successfully", payment });
    }],
    ["PATCH", "/api/v1/payments/:id", ({ params, body }) => {
      const payment = find(params.id);
      if (!payment) return missing();
      Object.assign(payment, body as Partial<Payment>);
      return ok({ message: "Payment updated successfully", payment });
    }],
    ["DELETE", "/api/v1/payments/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      payments = payments.filter((p) => p.id !== Number(params.id));
      return ok({ message: "Payment deleted successfully" });
    }],
    ["POST", "/api/v1/payments/:id/refund", ({ params }) => {
      const payment = find(params.id);
      if (!payment) return missing();
      if (payment.status !== "completed") return problem(409, "Only completed payments can be refunded");
      payment.status = "refunded";
      return ok({ success: true, message: "Payment refunded successfully", payment });
    }],
    ["POST", "/api/v1/payments/bulk-status", ({ body }) => {
      const input = body as { payment_ids: number[]; status: string };
      let done = 0;
      for (const payment of payments) {
        if (input.payment_ids.includes(payment.id)) {
          payment.status = input.status;
          done += 1;
        }
      }
      return ok({ success: true, updated_count: done, skipped_count: 0, errors: [], message: `Successfully updated ${done} payments` });
    }],
    ["POST", "/api/v1/payments/bulk-delete", ({ body }) => {
      const input = body as { payment_ids: number[] };
      const before = payments.length;
      payments = payments.filter((p) => !input.payment_ids.includes(p.id));
      const done = before - payments.length;
      return ok({ success: true, deleted_count: done, skipped_count: 0, errors: [], message: `Successfully deleted ${done} payments` });
    }],
  ];
}
