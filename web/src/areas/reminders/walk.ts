// One reminder policy.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the reminder policy", "/api/v1/reminder-policies", {
    name: "Walk policy",
    is_default: true,
    levels: [{ days_offset: 0, template_name: "reminder", late_fee_type: "fixed", late_fee_value: "1", sort_order: 1, active: true }],
  }, "policy", "id");
  o.sample("/admin/reminder-policies/1/edit", id);
}
