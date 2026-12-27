import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "scheduled_reports";

export const routes: Area["routes"] = [
  { path: "/reports/scheduled", module, load: () => import("./List.tsx") },
  { path: "/reports/scheduled/new", module, load: () => import("./Create.tsx") },
];

export const menu: Area["menu"] = [
  { id: "scheduled_reports", group: "reports", label: msg("Scheduled Reports"), to: "/reports/scheduled", module },
];

export const commands: Area["commands"] = [
  { id: "scheduled_reports.new", label: msg("New Scheduled Report"), to: "/reports/scheduled/new", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "scheduled_reports",
    title: msg("Scheduled Reports"),
    intro: msg("Choose what the menu shows you"),
    scope: "you",
    path: "/api/v1/settings/scheduled_reports",
    fields: () => [
      {
        name: "ui_show_scheduled_reports",
        label: t("Show Scheduled Reports in the menu"),
        type: "switch",
      },
    ],
  },
];
