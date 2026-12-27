// One repeating task on the walk project.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  if (!o.ids.project) return o.fail("the repeating task: skipped (no project)");
  const id = await o.make("the repeating task", "/api/v1/recurring-tasks", {
    name: "Walk recurring task",
    project_id: o.ids.project,
    frequency: "weekly",
    interval: 1,
    next_run_date: "2026-03-09",
    task_name_template: "Walk task {{date}}",
    priority: "medium",
  }, "recurring_task", "id");
  o.sample("/recurring-tasks/1", id);
  o.sample("/recurring-tasks/1/edit", id);
}
