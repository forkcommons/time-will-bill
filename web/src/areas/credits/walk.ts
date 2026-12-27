// The credit note of the office.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/credit-notes/1", o.ids.creditNote);
}
