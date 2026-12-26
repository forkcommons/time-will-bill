// For `npm run walk` against a running program: the rows behind /legal-entities/1, its account,
// its series and the client legal entity pages. On a fresh program the first rows get id 1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const entity = await post("/api/v1/legal-entities", {
    short_name: "Walk Legal Entity",
    legal_name: "Walk Legal Entity Ltd",
    country: "GB",
  });
  if (entity.status() !== 201) throw new Error(`entities: seeding failed with ${entity.status()}`);
  const account = await post("/api/v1/legal-entities/1/accounts", {
    currency: "EUR",
    iban: "DE89370400440532013000",
    bank_name: "Walk Bank",
    details_text: "IBAN: {IBAN}",
  });
  if (![201, 400].includes(account.status())) throw new Error(`entities: account seeding failed with ${account.status()}`);
  // A client and its legal entity: the clients area makes the client; skip where it does not exist yet.
  await post("/api/v1/legal-entities/1/series", {
    client_id: 1,
    number_format: "WALK-{SEQ}",
    printed_format: "{SEQ}",
    next_seq_0: 1,
  });
  await post("/api/v1/clients/1/legal-entities", {
    legal_name: "Walk Client Entity Ltd",
    country: "GB",
    vat_number: "GB000000000",
  });
}
