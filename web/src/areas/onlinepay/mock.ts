// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { PaymentGateway } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  let gateways: PaymentGateway[] = [
    { id: 1, name: "Stripe Test", provider: "stripe", is_active: true, is_test_mode: true, created_at: now, updated_at: now },
    { id: 2, name: "PayPal Live", provider: "paypal", is_active: true, is_test_mode: false, created_at: now, updated_at: now },
    { id: 3, name: "Stripe Restored", provider: "stripe", is_active: false, is_test_mode: true, created_at: now, updated_at: now },
  ];
  const payInfo = (id: string) => ({
    invoice: {
      id: Number(id) || 1,
      invoice_number: "INV-000001",
      display_number: "INV-000001",
      total_amount: 120,
      amount_paid: 0,
      outstanding: 120,
      overpaid_amount: 0,
      currency_code: "EUR",
      due_date: "2026-03-31",
      status: "sent",
      payment_status: "unpaid",
    },
    gateway: gateways[0] ?? null,
    problem: null,
  });
  return [
    ["GET", "/api/v1/payment-gateways", ({ query }) => ok(paged(gateways, query))],
    ["POST", "/api/v1/payment-gateways", ({ body }) => {
      const input = body as { name?: string; provider?: string; is_test_mode?: boolean };
      const name = (input.name ?? "").trim();
      if (!name) return problem(400, "Enter a name for the gateway.", { code: "validation_error", fields: { name: "Enter a name for the gateway." } });
      const provider = input.provider ?? "";
      if (!["stripe", "paypal", "mollie"].includes(provider)) {
        return problem(400, "Choose stripe, paypal or mollie.", { code: "validation_error", fields: { provider: "Choose stripe, paypal or mollie." } });
      }
      if (gateways.some((gateway) => gateway.name === name)) return problem(409, "A gateway with this name already exists.");
      const gateway: PaymentGateway = {
        id: Math.max(0, ...gateways.map((entry) => entry.id)) + 1,
        name,
        provider,
        is_active: true,
        is_test_mode: Boolean(input.is_test_mode),
        created_at: now,
        updated_at: now,
      };
      gateways = [...gateways, gateway];
      return ok({ success: true, message: "Payment gateway created successfully.", gateway }, 201);
    }],
    ["GET", "/api/v1/invoices/:id/pay", ({ params }) => ok(payInfo(params.id ?? "1"))],
    ["POST", "/api/v1/invoices/:id/pay", ({ params }) => {
      const info = payInfo(params.id ?? "1");
      if (!info.gateway) {
        return ok({ success: false, url: null, gateway: null, session_id: null, message: "No payment gateway configured" });
      }
      return ok({
        success: true,
        url: "https://checkout.stripe.com/c/pay/cs_test_1",
        gateway: info.gateway,
        session_id: "cs_test_1",
        message: null,
      });
    }],
  ];
}
