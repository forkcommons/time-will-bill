import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "saved_filters";

export const routes: Area["routes"] = [
  { path: "/filters", module, load: () => import("./List.tsx") },
];

export const menu: Area["menu"] = [
  { id: "saved_filters", group: "more", label: msg("Saved Filters"), to: "/filters", module },
];

export const commands: Area["commands"] = [];
