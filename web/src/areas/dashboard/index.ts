import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/", load: () => import("./Dashboard.tsx") },
  { path: "/dashboard", load: () => import("./Dashboard.tsx") },
  { path: "/dashboard/productivity", load: () => import("./Productivity.tsx") },
];

export const menu: Area["menu"] = [
  { id: "dashboard", group: "time", label: msg("Dashboard"), to: "/" },
  { id: "productivity", group: "time", label: msg("My productivity"), to: "/dashboard/productivity" },
];

export const commands: Area["commands"] = [
  { id: "goto-dashboard", label: msg("Go to Dashboard"), to: "/" },
  { id: "goto-productivity", label: msg("Go to My productivity"), to: "/dashboard/productivity" },
];

export const widgets: Area["widgets"] = [
  { id: "today_progress", slot: "dashboard", label: msg("Today's progress"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.TodayProgressWidget })) },
  { id: "quick_start", slot: "dashboard", label: msg("Quick start"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.QuickStartWidget })) },
  { id: "recent_entries", slot: "dashboard", label: msg("Recent entries"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.RecentEntriesWidget })) },
  { id: "insights", slot: "dashboard", label: msg("Insights"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.InsightsWidget })) },
  { id: "quick_log", slot: "dashboard", label: msg("Log time"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.QuickLogWidget })) },
  { id: "tasks_due_today", slot: "dashboard", label: msg("Tasks due today"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.TasksDueWidget })) },
  { id: "upcoming_deadlines", slot: "dashboard", label: msg("Upcoming deadlines"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.UpcomingDeadlinesWidget })) },
  { id: "time_by_project", slot: "dashboard", label: msg("Time by project"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.TimeByProjectWidget })) },
  { id: "top_projects", slot: "dashboard", label: msg("Top projects"), load: () => import("./Widgets.tsx").then((m) => ({ default: m.TopProjectsWidget })) },
];
