// One board column.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  // As a person would: opening the board first makes the four usual columns.
  await o.need(await o.get("/api/v1/kanban/board"), "reading the board");
  const id = await o.make("the column", "/api/v1/kanban/columns", {
    key: "walk_review",
    label: "Walk review",
    icon: "fas fa-user-check",
    color: "info",
  }, "column", "id");
  o.sample("/kanban/columns/1/edit", id);
}
