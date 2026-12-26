// For `npm run walk` against a running program: the rows behind the sample addresses
// /tasks/1, /projects/1/milestones and /milestones/1/edit.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const task = await post("/api/v1/tasks", { name: "Walk sample task", project_id: 1, status: "todo" });
  if (![201, 409].includes(task.status())) {
    throw new Error(`tasks: seeding failed with ${task.status()} (project 1 must exist)`);
  }
  const milestone = await post("/api/v1/projects/1/milestones", { name: "Walk sample milestone", status: "upcoming" });
  if (![201, 409].includes(milestone.status())) {
    throw new Error(`milestones: seeding failed with ${milestone.status()} (project 1 must exist)`);
  }
}
