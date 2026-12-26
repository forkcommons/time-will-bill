// For `npm run walk` against a running program: the issue behind /issues/1.
// A client with id 1 is made by the clients area walk first; a project is not needed.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/issues/create", {
    title: "Walk issue",
    description: "The gate sticks and the latch is loose.",
    client_id: 1,
    priority: "medium",
  });
  if (![201, 400, 409].includes(reply.status())) {
    throw new Error(`issues: seeding failed with ${reply.status()} (client 1 must exist)`);
  }
}
