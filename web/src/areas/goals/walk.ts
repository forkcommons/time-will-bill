// For `npm run walk` against a running program: the goal behind the sample address /goals/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/weekly-goals", { target_hours: "40", notes: "Made by the walk." });
  // 409: this week has its goal already.
  if (![201, 409].includes(reply.status())) throw new Error(`goals: seeding failed with ${reply.status()}`);
}
