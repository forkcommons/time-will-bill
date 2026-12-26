import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "issues";

export const routes: Area["routes"] = [
  { path: "/issues", module, load: () => import("./List.tsx") },
  { path: "/issues/new", module, permission: "create_issues", load: () => import("./Create.tsx") },
  { path: "/issues/:id", module, sample: "/issues/1", load: () => import("./Detail.tsx") },
  { path: "/issues/:id/edit", module, sample: "/issues/1/edit", load: () => import("./Edit.tsx") },
];

export const menu: Area["menu"] = [
  { id: "issues", group: "work", label: msg("Issues"), to: "/issues", module },
];

export const commands: Area["commands"] = [
  { id: "issues.new", label: msg("New Issue"), keys: "c i", to: "/issues/new", module, permission: "create_issues" },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "issues",
    title: msg("Issues"),
    intro: msg("Choose what the Issues screens show you"),
    scope: "you",
    path: "/api/v1/settings/issues",
    fields: () => [
      { name: "ui_show_issues", label: t("Show Issues in the menu"), type: "switch" },
    ],
  },
];
