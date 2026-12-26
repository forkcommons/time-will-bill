import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "time_entry_templates";

export const routes: Area["routes"] = [
  { path: "/templates", module, load: () => import("./List.tsx") },
  { path: "/templates/new", module, load: () => import("./TemplateForm.tsx") },
  { path: "/templates/:id", module, sample: "/templates/1", load: () => import("./View.tsx") },
  { path: "/templates/:id/edit", module, sample: "/templates/1/edit", load: () => import("./TemplateForm.tsx") },
];

export const menu: Area["menu"] = [
  { id: "time_entry_templates", group: "time", label: msg("Time Entry Templates"), to: "/templates", module },
];

export const commands: Area["commands"] = [
  { id: "templates.new", label: msg("New Time Entry Template"), keys: "c m", to: "/templates/new", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "hourtemplates",
    title: msg("Time entry templates"),
    intro: msg("Show or hide Time Entry Templates in the menu."),
    scope: "you",
    path: "/api/v1/settings/hourtemplates",
    fields: () => [
      { name: "ui_show_time_entry_templates", label: t("Show Time Entry Templates in the menu"), type: "switch" },
    ],
  },
];
