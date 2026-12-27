// One tax rule.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the tax rule", "/api/v1/tax-rules", { name: "Made by the walk", rate_percent: "21" }, "tax_rule", "id");
  o.sample("/tax-rules/1", id);
}
