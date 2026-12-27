// A task and a milestone of the walk project.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const project = o.ids.project;
  if (!project) return o.fail("the milestone: skipped (no project)");
  const milestone = await o.make("the milestone", `/api/v1/projects/${project}/milestones`, { name: "Walk milestone", status: "upcoming" }, "milestone", "id");
  o.sample("/tasks/1", o.ids.task);
  o.sample("/tasks/1/edit", o.ids.task);
  o.sample("/projects/1/milestones", project);
  o.sample("/projects/1/milestones/new", project);
  o.sample("/milestones/1/edit", milestone);
}
