// The budget page of the walk project.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/budgets/1", o.ids.project);
}
