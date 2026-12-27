// A saved report and its public share link.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the saved report", "/api/v1/reports/builder/save", {
    name: "Walk report",
    scope: "private",
    config: {
      data_source: "time_entries",
      components: ["table", "summary"],
      filters: { start_date: "2026-03-01", end_date: "2026-03-04" },
    },
  }, "saved_view", "id");
  o.sample("/reports/builder/1", id);
  o.sample("/reports/builder/1/edit", id);
  if (!id) return;
  const shared = await o.need(await o.post(`/api/v1/reports/builder/${id}/share`, {}), "the share link");
  const link = shared && typeof shared === "object" && !Array.isArray(shared) ? shared.link : null;
  const token = link && typeof link === "object" && !Array.isArray(link) ? link.token : null;
  if (typeof token !== "string") return o.fail("the share link has no token");
  o.sample("/reports/shared/demo-token", token);
}
