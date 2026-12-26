// For `npm run walk` against a running program: the bill behind the sample address /einvoice/invoice/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const client = await post("/api/v1/clients", { name: "Walk Client" });
  if (![201, 400, 409].includes(client.status())) throw new Error(`einvoice: seeding the client failed with ${client.status()}`);
  const bill = await post("/api/v1/invoices", { client_id: 1, lines: [{ description: "Walk line", quantity: "2", unit_price: "50" }] });
  if (![201, 409].includes(bill.status())) throw new Error(`einvoice: seeding failed with ${bill.status()}`);
}
