// One bill look template.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the look template", "/api/v1/invoice-look-templates", {
    name: "Walk template",
    description: "Made by the walk.",
    look: { preset: "classic" },
  }, "template", "id");
  o.sample("/bill-design/templates/1", id);
}
