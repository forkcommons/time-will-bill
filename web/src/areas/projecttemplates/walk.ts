// For `npm run walk` against a running program: the template behind /project-templates/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/project-templates", {
    name: "Walk template",
    category: "Walk",
    tasks: [{ name: "Plan", priority: "medium", estimated_hours: "2" }],
  });
  if (![201, 409].includes(reply.status())) throw new Error(`projecttemplates: seeding failed with ${reply.status()}`);
}
