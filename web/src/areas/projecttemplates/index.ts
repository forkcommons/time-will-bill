import { msg } from "../../kit/t.ts";
import { t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "project_templates";

export const routes: Area["routes"] = [
  { path: "/project-templates", module, load: () => import("./List.tsx") },
  { path: "/project-templates/new", module, load: () => import("./Create.tsx") },
  { path: "/project-templates/:id", module, sample: "/project-templates/1", load: () => import("./Detail.tsx") },
  { path: "/project-templates/:id/edit", module, sample: "/project-templates/1/edit", load: () => import("./Edit.tsx") },
  { path: "/project-templates/:id/create-project", module, sample: "/project-templates/1/create-project", load: () => import("./CreateProject.tsx") },
];

export const menu: Area["menu"] = [
  { id: "project_templates", group: "work", label: msg("Project Templates"), to: "/project-templates", module },
];

export const settingsPages: NonNullable<Area["settingsPages"]> = [
  {
    id: "projecttemplates",
    scope: "you",
    title: msg("Project Templates"),
    intro: msg("Choose what the menus show."),
    path: "/api/v1/settings/projecttemplates",
    module,
    fields: () => [
      { name: "ui_show_project_templates", label: t("Show Project Templates in the menu"), type: "switch" },
    ],
  },
];
