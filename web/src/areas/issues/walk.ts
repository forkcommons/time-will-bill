// One issue of the walk client, seen by the office and by the client.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  if (!o.ids.client) return o.fail("the issue: skipped (no client)");
  const id = await o.make("the issue", "/api/v1/issues/create", {
    title: "Walk issue",
    description: "The gate sticks and the latch is loose.",
    client_id: o.ids.client,
    priority: "medium",
  }, "issue", "id");
  o.sample("/issues/1", id);
  o.sample("/issues/1/edit", id);
  o.sample("/client-portal/issues/1", id);
}
