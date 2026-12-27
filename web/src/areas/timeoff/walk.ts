// A leave type and a request.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const type = await o.make("the leave type", "/api/v1/time-off/leave-types", {
    name: "Walk leave",
    code: "walk-leave",
    annual_allowance_hours: "160",
    carryover_max_hours: "40",
    carryover_expiry: "03-31",
  }, "leave_type", "id");
  if (!type) return;
  const request = await o.make("the leave request", "/api/v1/time-off/requests", {
    leave_type_id: type,
    start_date: "2026-03-09",
    end_date: "2026-03-11",
    comment: "Made by the walk.",
  }, "time_off_request", "id");
  o.sample("/time-off/1", request);
  o.sample("/time-off/leave-types/1/edit", type);
}
