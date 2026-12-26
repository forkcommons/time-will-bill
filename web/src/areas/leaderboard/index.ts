import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "gamification";

export const routes: Area["routes"] = [
  { path: "/leaderboard", module, load: () => import("./Leaderboard.tsx") },
  { path: "/admin/gamification", module, permission: "admin", load: () => import("./Admin.tsx") },
];

export const menu: Area["menu"] = [
  { id: "gamification", group: "team", label: msg("Leaderboard"), to: "/leaderboard", module },
  {
    id: "admin_gamification",
    group: "office",
    label: msg("Leaderboard"),
    to: "/admin/gamification",
    module,
    permission: "admin",
  },
];

export const commands: Area["commands"] = [];
