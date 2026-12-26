// For `npm run walk` against a running program: the bill and gateway behind the sample addresses
// /invoices/1/pay and /payment-gateways/payment-success/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const client = await post("/api/v1/clients", { name: "Walk Client" });
  if (![201, 400, 409].includes(client.status())) throw new Error(`onlinepay: seeding the client failed with ${client.status()}`);
  const bill = await post("/api/v1/invoices", {
    client_id: 1,
    tax_rate: "0",
    lines: [{ description: "Walk line", quantity: "1", unit_price: "50" }],
  });
  if (bill.status() !== 201) throw new Error(`onlinepay: seeding the bill failed with ${bill.status()}`);
  const gateway = await post("/api/v1/payment-gateways", {
    name: `Walk Stripe ${Date.now()}`,
    provider: "stripe",
    is_test_mode: true,
    api_key: "sk_test_walk",
    publishable_key: "pk_test_walk",
    webhook_secret: "whsec_walk",
  });
  if (gateway.status() !== 201) throw new Error(`onlinepay: seeding the gateway failed with ${gateway.status()}`);
}
