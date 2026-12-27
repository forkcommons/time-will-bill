// One repeating time block.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  if (!o.ids.project) return o.fail("the time block: skipped (no project)");
  const id = await o.make("the time block", "/api/v1/recurring-blocks", {
    name: "Walk block",
    project_id: o.ids.project,
    weekdays: "mon",
    start_time_local: "09:00",
    end_time_local: "10:00",
  }, "recurring_block", "id");
  o.sample("/recurring-blocks/1/edit", id);
}
