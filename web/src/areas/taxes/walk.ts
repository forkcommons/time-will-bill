// For `npm run walk` against a running program: the rule behind the sample address /tax-rules/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/tax-rules", { name: "Made by the walk", rate_percent: "21" });
  if (reply.status() !== 201) throw new Error(`taxes: seeding failed with ${reply.status()}`);
}
