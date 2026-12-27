// The hour entry of the office.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/time-entries/1", o.ids.timeEntry);
  o.sample("/time-entries/1/edit", o.ids.timeEntry);
}
