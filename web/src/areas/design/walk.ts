// For `npm run walk` against a running program: the bill template behind /bill-design/templates/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/invoice-look-templates", { name: "Walk template", description: "Made by the walk.", look: { preset: "classic" } });
  // 400: a template with this name is there already.
  if (![201, 400].includes(reply.status())) throw new Error(`design: seeding failed with ${reply.status()}`);
}
