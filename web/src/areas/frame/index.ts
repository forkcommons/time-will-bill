import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/settings/keyboard-shortcuts", load: () => import("./Shortcuts.tsx") },
];

export const menu: Area["menu"] = [];

export const commands: Area["commands"] = [];

export const widgets: Area["widgets"] = [
  { id: "frame.timer", slot: "topbar-timer", label: msg("Timer"), load: () => import("./Timer.tsx") },
  { id: "frame.notices", slot: "topbar-notices", label: msg("Notices"), load: () => import("./Notices.tsx") },
];
