import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "workflows";
const admin = "admin";

export const routes: Area["routes"] = [
  { path: "/workflows", module, load: () => import("./List.tsx") },
  { path: "/workflows/new", module, load: () => import("./Form.tsx") },
  { path: "/workflows/templates", module, load: () => import("./Templates.tsx") },
  { path: "/workflows/templates/new", module, permission: admin, load: () => import("./TemplateForm.tsx") },
  { path: "/workflows/templates/:id/edit", module, permission: admin, sample: "/workflows/templates/1/edit", load: () => import("./TemplateForm.tsx") },
  { path: "/workflows/:id", module, sample: "/workflows/1", load: () => import("./View.tsx") },
  { path: "/workflows/:id/edit", module, sample: "/workflows/1/edit", load: () => import("./Form.tsx") },
  { path: "/workflows/:id/builder", module, sample: "/workflows/1/builder", load: () => import("./Builder.tsx") },
];

export const menu: Area["menu"] = [
  { id: "workflows", group: "more", label: msg("Workflows"), to: "/workflows", module },
];

export const commands: Area["commands"] = [
  { id: "workflows.new", label: msg("New Workflow"), keys: "c w", to: "/workflows/new", module },
  { id: "workflows.templates", label: msg("Workflow Templates"), to: "/workflows/templates", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "workflows",
    title: msg("Workflows"),
    intro: msg("Choose what the menu shows you"),
    scope: "you",
    path: "/api/v1/settings/workflows",
    fields: () => [
      {
        name: "ui_show_workflows",
        label: t("Show Workflows in the menu"),
        type: "switch",
      },
    ],
  },
];
