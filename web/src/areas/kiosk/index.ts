import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "kiosk";

export const routes: Area["routes"] = [
  { path: "/kiosk", module, load: () => import("./Kiosk.tsx") },
];

export const publicRoutes: Area["publicRoutes"] = [
  { path: "/kiosk/login", module, load: () => import("./KioskLogin.tsx") },
];

export const menu: Area["menu"] = [
  { id: "kiosk", group: "team", label: msg("Kiosk Mode"), to: "/kiosk", module },
];

export const commands: Area["commands"] = [
  { id: "kiosk.open", label: msg("Open Kiosk Mode"), keys: "g k", to: "/kiosk", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "kiosk",
    title: msg("Kiosk"),
    intro: msg("Show or hide Kiosk Mode in the menu."),
    scope: "you",
    path: "/api/v1/settings/kiosk",
    fields: () => [
      { name: "ui_show_kiosk", label: t("Show Kiosk Mode in the menu"), type: "switch" },
    ],
  },
];
