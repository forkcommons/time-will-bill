import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "kanban";
const manage = "manage_kanban";

export const routes: Area["routes"] = [
  { path: "/kanban", module, load: () => import("./Board.tsx") },
  { path: "/kanban/columns", module, permission: manage, load: () => import("./Columns.tsx") },
  { path: "/kanban/columns/new", module, permission: manage, load: () => import("./ColumnForm.tsx") },
  {
    path: "/kanban/columns/:id/edit",
    module,
    permission: manage,
    sample: "/kanban/columns/1/edit",
    load: () => import("./ColumnForm.tsx"),
  },
  { path: "/kanban/templates", module, permission: manage, load: () => import("./Templates.tsx") },
];

export const menu: Area["menu"] = [
  { id: "kanban", group: "work", label: msg("Kanban Board"), to: "/kanban", module },
];

export const commands: Area["commands"] = [
  { id: "kanban.board", label: msg("Go to Kanban Board"), to: "/kanban", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "kanban",
    title: msg("Kanban Board"),
    intro: msg("Choose what the task pages show you"),
    scope: "you",
    path: "/api/v1/settings/kanban",
    fields: () => [
      {
        name: "ui_show_kanban_board",
        label: t("Show Kanban Board in the menu"),
        type: "switch",
      },
    ],
  },
];
