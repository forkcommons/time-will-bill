// For `npm run walk` against a running program: the rule behind /workflows/1 and the template
// behind /workflows/templates/1/edit.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const rule = await post("/api/workflows", {
    name: "Walk workflow",
    description: "Made by the walk.",
    trigger_type: "task_completed",
    trigger_conditions: [{ field: "status", operator: "==", value: "done" }],
    actions: [{ type: "send_notification", title: "Task done", message: "{{task.name}} completed" }],
    enabled: true,
    priority: 1,
  });
  if (rule.status() !== 201) throw new Error(`workflows: seeding a rule failed with ${rule.status()}`);
  const template = await post("/api/v1/workflows/templates", {
    name: "Walk template",
    description: "Made by the walk.",
    category: "Walk",
    tags: ["walk"],
    trigger_type: "task_created",
    trigger_conditions: [],
    actions: [{ type: "send_notification", title: "New task", message: "{{task.name}} created" }],
    is_public: true,
  });
  if (template.status() !== 201) throw new Error(`workflows: seeding a template failed with ${template.status()}`);
}
