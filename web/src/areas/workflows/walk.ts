// One workflow and one template.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const rule = await o.make("the workflow", "/api/workflows", {
    name: "Walk workflow",
    description: "Made by the walk.",
    trigger_type: "task_completed",
    trigger_conditions: [{ field: "status", operator: "==", value: "done" }],
    actions: [{ type: "send_notification", title: "Task done", message: "{{task.name}} completed" }],
    enabled: true,
    priority: 1,
  }, "workflow", "id");
  const template = await o.make("the workflow template", "/api/v1/workflows/templates", {
    name: "Walk template",
    description: "Made by the walk.",
    category: "Walk",
    tags: ["walk"],
    trigger_type: "task_created",
    trigger_conditions: [],
    actions: [{ type: "send_notification", title: "New task", message: "{{task.name}} created" }],
    is_public: true,
  }, "template", "id");
  for (const page of ["", "/edit", "/builder"]) o.sample(`/workflows/1${page}`, rule);
  o.sample("/workflows/templates/1/edit", template);
}
