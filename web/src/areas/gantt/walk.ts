// The Gantt chart needs no rows of its own: it reads the active projects and their tasks.
export async function seed(_post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  // Nothing to make; the page shows what the projects and tasks areas have.
}
