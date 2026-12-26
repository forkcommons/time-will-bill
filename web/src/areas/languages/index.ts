import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/settings/languages", load: () => import("./Languages.tsx") },
];

export const menu: Area["menu"] = [];

export const commands: Area["commands"] = [];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "languages",
    title: msg("Languages"),
    intro: msg("Choose your language and the default language of the office"),
    scope: "office",
    path: "/api/v1/settings/languages",
    fields: () => [],
  },
];
