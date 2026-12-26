import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const permission = "admin";

export const routes: Area["routes"] = [
  { path: "/harvest-move-in", permission, load: () => import("./Harvest.tsx") },
];

export const menu: Area["menu"] = [
  { id: "harvest_move_in", group: "more", label: msg("Move in from Harvest"), to: "/harvest-move-in", permission },
];

export const commands: Area["commands"] = [];
