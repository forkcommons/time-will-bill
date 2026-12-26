import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/reports/utilization", module: "reports", load: () => import("./Utilization.tsx") },
  { path: "/team/schedule", load: () => import("./Schedule.tsx") },
  { path: "/projects/:id/forecast", sample: "/projects/1/forecast", load: () => import("./Forecast.tsx") },
];

export const menu: Area["menu"] = [
  { id: "team_schedule", group: "work", label: msg("Team Schedule"), to: "/team/schedule" },
  { id: "utilization", group: "reports", label: msg("Utilization"), to: "/reports/utilization", module: "reports" },
];

export const commands: Area["commands"] = [
  { id: "planning.schedule", label: msg("Go to Team Schedule"), keys: "g l", to: "/team/schedule" },
];
