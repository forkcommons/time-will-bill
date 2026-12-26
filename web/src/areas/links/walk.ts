// For `npm run walk` against a running program: the connection behind /integrations/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/integrations/quickbooks/manage", {
    action: "update_config",
    realm_id: "123456789",
    use_sandbox: true,
    sync_invoices: true,
    sync_expenses: true,
  });
  if (reply.status() !== 200 && reply.status() !== 201) {
    throw new Error(`links: seeding failed with ${reply.status()}`);
  }
}
