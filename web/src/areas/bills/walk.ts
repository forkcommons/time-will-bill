// For `npm run walk` against a running program: the bill behind the sample address /invoices/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const client = await post("/api/v1/clients", { name: "Walk Client" });
  if (![201, 400, 409].includes(client.status())) throw new Error(`bills: seeding the client failed with ${client.status()}`);
  const bill = await post("/api/v1/invoices", { client_id: 1, lines: [{ description: "Walk line", quantity: "2", unit_price: "50" }] });
  if (bill.status() !== 201) throw new Error(`bills: seeding failed with ${bill.status()}`);
}
