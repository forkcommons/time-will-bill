// For `npm run walk` against a running program: a column behind /kanban/columns/1/edit.
// Columns need no project; the first global column gets id 1 unless the board made its defaults first.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/kanban/columns", {
    key: "walk_review",
    label: "Walk review",
    icon: "fas fa-user-check",
    color: "info",
  });
  if (![201, 409].includes(reply.status())) {
    throw new Error(`kanban: seeding failed with ${reply.status()}`);
  }
}
