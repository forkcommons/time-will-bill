// One project template.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the project template", "/api/v1/project-templates", {
    name: "Walk template",
    category: "Walk",
    tasks: [{ name: "Plan", priority: "medium", estimated_hours: "2" }],
  }, "template", "id");
  for (const page of ["", "/edit", "/create-project"]) o.sample(`/project-templates/1${page}`, id);
}
