// The time entry of the office that waits for approval.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  if (!o.ids.timeEntry2) return o.fail("the approval: skipped (no time entry)");
  await o.need(await o.post(`/api/v1/time-entries/${o.ids.timeEntry2}/request-approval`, {
    comment: "Made by the walk.",
    ...(o.ids.approver ? { approver_ids: [o.ids.approver] } : {}),
  }), "asking for approval");
  const body = await o.need(await o.get("/api/v1/approvals/pending"), "reading the approvals");
  const list = body && typeof body === "object" && !Array.isArray(body) ? (body.approvals ?? body.items) : body;
  let id = Array.isArray(list) ? o.pick(list[0] ?? null, "id") : null;
  if (id === null) {
    const mine = await o.need(await o.get("/api/v1/approvals/mine"), "reading my approvals");
    const rows = mine && typeof mine === "object" && !Array.isArray(mine) ? (mine.approvals ?? mine.items) : mine;
    id = Array.isArray(rows) ? o.pick(rows[0] ?? null, "id") : null;
  }
  if (id === null) o.fail("the approval is not in the lists");
  o.sample("/approvals/1", id);
}
