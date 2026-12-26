// For `npm run walk` against a running program: one salesman email mapping to show.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/salesman-email-mappings", {
    salesman_initial: "WL",
    email_pattern: "{value}@example.test",
    notes: "Made by the walk.",
  });
  // 400: the mapping is already there.
  if (![200, 400].includes(reply.status())) throw new Error(`salesreports: seeding failed with ${reply.status()}`);
}
