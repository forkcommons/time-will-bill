// For `npm run walk` against a running program: the quote behind the sample address /quotes/1.
type Reply = { status(): number; json(): Promise<unknown> };

export async function seed(post: (path: string, body: unknown) => Promise<Reply>) {
  const clientReply = await post("/api/v1/clients", { name: `Walk Quote Client ${Date.now()}` });
  if (clientReply.status() !== 201) throw new Error(`quotes: creating the client failed with ${clientReply.status()}`);
  const clientData = (await clientReply.json()) as { client?: { id?: number } };
  const clientId = clientData.client?.id;
  if (!clientId) throw new Error("quotes: the new client has no id");
  const quoteReply = await post("/api/v1/quotes", {
    client_id: clientId,
    title: "Walk quote",
    description: "Made by the walk.",
    items: [{ description: "Consulting", quantity: 2, unit_price: 100 }],
  });
  if (![201].includes(quoteReply.status())) throw new Error(`quotes: seeding failed with ${quoteReply.status()}`);
}
