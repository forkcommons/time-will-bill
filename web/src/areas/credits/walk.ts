// For `npm run walk` against a running program: the credit note behind the sample address /credit-notes/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/credit-notes", {
    invoice_id: 1,
    kind: "amount",
    amount: "10",
    reason: "Made by the walk",
    auto_issue: false,
  });
  // 400 or 409: the invoice is not there yet or already has this credit note.
  if (![201, 400, 409].includes(reply.status())) throw new Error(`credits: seeding failed with ${reply.status()}`);
}
