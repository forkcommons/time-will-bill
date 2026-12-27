// This week's goal.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the weekly goal", "/api/v1/weekly-goals", { target_hours: "40", notes: "Made by the walk." }, "weekly_goal", "id");
  o.sample("/goals/1", id);
  o.sample("/goals/1/edit", id);
}
