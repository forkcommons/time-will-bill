// For `npm run walk` against a running program: the payment behind the sample address /payments/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/payments", {
    invoice_id: 1,
    amount: "10",
    payment_date: "2026-03-04",
    method: "bank_transfer",
    status: "completed",
  });
  // 400 or 409: the invoice is cancelled or the payment could not be made on it.
  if (![201, 400, 409].includes(reply.status())) throw new Error(`payments: seeding failed with ${reply.status()}`);
}
