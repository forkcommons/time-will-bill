// For `npm run walk` against a running program: the leave type and request behind the sample addresses.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const type = await post("/api/v1/time-off/leave-types", {
    name: "Walk leave",
    code: "walk-leave",
    annual_allowance_hours: "160",
    carryover_max_hours: "40",
    carryover_expiry: "03-31",
  });
  if (![201, 400, 409].includes(type.status())) throw new Error(`timeoff: leave type seeding failed with ${type.status()}`);
  const request = await post("/api/v1/time-off/requests", {
    leave_type_id: 1,
    start_date: "2026-03-09",
    end_date: "2026-03-11",
    comment: "Made by the walk.",
  });
  if (![201, 400].includes(request.status())) throw new Error(`timeoff: request seeding failed with ${request.status()}`);
}
