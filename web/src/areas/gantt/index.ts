import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "gantt";

export const routes: Area["routes"] = [
  { path: "/gantt", module, load: () => import("./Gantt.tsx") },
];

export const menu: Area["menu"] = [
  { id: "gantt", group: "work", label: msg("Gantt Chart"), to: "/gantt", module },
];

export const commands: Area["commands"] = [
  { id: "gantt.view", label: msg("Go to Gantt Chart"), to: "/gantt", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "gantt",
    title: msg("Gantt Chart"),
    intro: msg("Choose what the task pages show you"),
    scope: "you",
    path: "/api/v1/settings/gantt",
    fields: () => [
      {
        name: "ui_show_gantt_chart",
        label: t("Show Gantt Chart in the menu"),
        type: "switch",
      },
    ],
  },
];
