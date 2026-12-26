import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/admin/reminder-policies", permission: "admin", load: () => import("./List.tsx") },
  { path: "/admin/reminder-policies/new", permission: "admin", load: () => import("./PolicyForm.tsx") },
  { path: "/admin/reminder-policies/:id/edit", permission: "admin", sample: "/admin/reminder-policies/1/edit", load: () => import("./PolicyForm.tsx") },
  { path: "/tasks/overdue", permission: "admin", load: () => import("./OverdueTasks.tsx") },
];

export const menu: Area["menu"] = [
  { id: "reminder_policies", group: "office", label: msg("Reminder Policies"), to: "/admin/reminder-policies", permission: "admin" },
  { id: "overdue_tasks", group: "work", label: msg("Overdue Tasks"), to: "/tasks/overdue", permission: "admin" },
];
