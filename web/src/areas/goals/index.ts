import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";
import { WeeklyGoalWidget } from "./Widget.tsx";

const module = "weekly_goals";

export const routes: Area["routes"] = [
  { path: "/goals", module, load: () => import("./List.tsx") },
  { path: "/goals/new", module, load: () => import("./Create.tsx") },
  { path: "/goals/:id", module, sample: "/goals/1", load: () => import("./Detail.tsx") },
  { path: "/goals/:id/edit", module, sample: "/goals/1/edit", load: () => import("./Edit.tsx") },
];

export const menu: Area["menu"] = [{ id: "weekly_goals", group: "time", label: msg("Weekly Goals"), to: "/goals", module, phone: true }];

export const commands: Area["commands"] = [{ id: "goals.new", label: msg("New Goal"), keys: "c g", to: "/goals/new", module }];

export const widgets: Area["widgets"] = [{ id: "weekly_goal", slot: "dashboard", label: msg("Weekly Goal"), module, component: WeeklyGoalWidget }];

