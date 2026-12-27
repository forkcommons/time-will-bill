// One salesman e-mail mapping to show.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  await o.make("the salesman mapping", "/api/salesman-email-mappings", {
    salesman_initial: "WL",
    email_pattern: "{value}@example.test",
    notes: "Made by the walk.",
  });
}
