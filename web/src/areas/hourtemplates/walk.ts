// One hour template.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the hour template", "/api/v1/time-entry-templates", {
    name: "Walk template",
    default_duration_minutes: 60,
    default_notes: "Made by the walk.",
    tags: "walk",
  }, "template", "id");
  o.sample("/templates/1", id);
  o.sample("/templates/1/edit", id);
}
