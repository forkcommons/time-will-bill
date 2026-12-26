// For `npm run walk` against a running program: the template behind the sample address /templates/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/time-entry-templates", {
    name: "Walk template",
    default_duration_minutes: 60,
    default_notes: "Made by the walk.",
    tags: "walk",
  });
  // 409: a template with this name is there already.
  if (![201, 409].includes(reply.status())) throw new Error(`hourtemplates: seeding failed with ${reply.status()}`);
}
