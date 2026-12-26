import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "invoices";

export const routes: Area["routes"] = [
  { path: "/credit-notes", module, load: () => import("./List.tsx") },
  { path: "/credit-notes/new", module, load: () => import("./New.tsx") },
  { path: "/credit-notes/:id", module, sample: "/credit-notes/1", load: () => import("./Detail.tsx") },
];

export const menu: Area["menu"] = [
  { id: "credit_notes", group: "money", label: msg("Credit Notes"), to: "/credit-notes", module },
];

export const commands: Area["commands"] = [
  { id: "credit-notes.new", label: msg("New Credit Note"), to: "/credit-notes/new", module },
];
