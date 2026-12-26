import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

// The tasks module is a core module of the program and is always on.
export const routes: Area["routes"] = [
  { path: "/tasks", load: () => import("./List.tsx") },
  { path: "/tasks/new", load: () => import("./Create.tsx") },
  { path: "/tasks/:id", sample: "/tasks/1", load: () => import("./Detail.tsx") },
  { path: "/tasks/:id/edit", sample: "/tasks/1/edit", load: () => import("./Edit.tsx") },
  { path: "/projects/:projectId/milestones", sample: "/projects/1/milestones", load: () => import("./Milestones.tsx") },
  { path: "/projects/:projectId/milestones/new", sample: "/projects/1/milestones/new", load: () => import("./MilestoneForm.tsx") },
  { path: "/milestones/:id/edit", sample: "/milestones/1/edit", load: () => import("./MilestoneForm.tsx") },
];

export const menu: Area["menu"] = [{ id: "tasks", group: "work", label: msg("Tasks"), to: "/tasks" }];

export const commands: Area["commands"] = [
  { id: "nav_tasks", label: msg("Go to Tasks"), keys: "g t", to: "/tasks" },
  { id: "create_task", label: msg("New Task"), keys: "c t", to: "/tasks/new" },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "tasks",
    title: msg("Task notifications"),
    intro: msg("Choose which e-mails you get about tasks"),
    scope: "you",
    path: "/api/v1/settings/tasks",
    fields: () => [
      { name: "notification_task_assigned", label: t("Email me when I am assigned to a task"), type: "switch" },
      { name: "notification_task_comments", label: t("Email me about comments on my tasks"), type: "switch" },
    ],
  },
];

export const search: Area["search"] = async (query) => (await import("./search.ts")).search(query);
