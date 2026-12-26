// For `npm run walk` against a running program: rows for /recurring-tasks/1 and /recurring-tasks/1/edit.
// A template needs a project. The projects area seeds one; 400 means there is none yet.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const template = {
    name: "Walk recurring task",
    project_id: 1,
    frequency: "weekly",
    interval: 1,
    next_run_date: "2026-03-09",
    task_name_template: "Walk task {{date}}",
    priority: "medium",
  };
  const reply = await post("/api/v1/recurring-tasks", template);
  if (![201, 400, 409].includes(reply.status())) {
    throw new Error(`repeattasks: seeding failed with ${reply.status()}`);
  }
}
