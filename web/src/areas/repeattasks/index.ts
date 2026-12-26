import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "recurring_tasks";

export const routes: Area["routes"] = [
  { path: "/recurring-tasks", module, load: () => import("./List.tsx") },
  { path: "/recurring-tasks/new", module, load: () => import("./Form.tsx") },
  {
    path: "/recurring-tasks/:id",
    module,
    sample: "/recurring-tasks/1",
    load: () => import("./Detail.tsx"),
  },
  {
    path: "/recurring-tasks/:id/edit",
    module,
    sample: "/recurring-tasks/1/edit",
    load: () => import("./Form.tsx"),
  },
];

export const menu: Area["menu"] = [
  {
    id: "recurring_tasks",
    group: "work",
    label: msg("Recurring Tasks"),
    to: "/recurring-tasks",
    module,
  },
];

export const commands: Area["commands"] = [
  {
    id: "repeattasks.new",
    label: msg("New Recurring Task"),
    keys: "c r",
    to: "/recurring-tasks/new",
    module,
  },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "repeattasks",
    title: msg("Recurring Tasks"),
    intro: msg("Choose what the task pages show you"),
    scope: "you",
    path: "/api/v1/settings/repeattasks",
    fields: () => [
      {
        name: "ui_show_recurring_tasks",
        label: t("Show Recurring Tasks in the menu"),
        type: "switch",
      },
    ],
  },
];
