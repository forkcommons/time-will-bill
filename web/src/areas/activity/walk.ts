// The audit log pages: one log line of the office and the history of the walk project.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const body = await o.need(await o.get("/api/v1/audit-logs"), "reading the audit log");
  const list = body && typeof body === "object" && !Array.isArray(body) ? (body.audit_logs ?? body.logs ?? body.items) : body;
  const id = Array.isArray(list) ? o.pick(list[0] ?? null, "id") : null;
  if (id === null) o.fail("no audit log row to show");
  o.sample("/audit-logs/1", id);
  o.sample("/audit-logs/entity/project/1", o.ids.project);
}
