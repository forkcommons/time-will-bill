import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const analytics = "analytics";

export const routes: Area["routes"] = [
  { path: "/overtime", module: analytics, load: () => import("./Overtime.tsx") },
  { path: "/recurring-blocks", load: () => import("./RecurringList.tsx") },
  { path: "/recurring-blocks/new", load: () => import("./RecurringEdit.tsx") },
  {
    path: "/recurring-blocks/:id/edit",
    sample: "/recurring-blocks/1/edit",
    load: () => import("./RecurringEdit.tsx"),
  },
];

export const menu: Area["menu"] = [
  { id: "analytics_overtime", group: "reports", label: msg("Overtime"), to: "/overtime", module: analytics },
  {
    id: "recurring_blocks",
    group: "time",
    label: msg("Recurring Time Blocks"),
    to: "/recurring-blocks",
  },
];

export const commands: Area["commands"] = [
  { id: "timerules.overtime", label: msg("Go to Overtime"), to: "/overtime", module: analytics },
  {
    id: "timerules.recurring.new",
    label: msg("New Recurring Block"),
    keys: "c r",
    to: "/recurring-blocks/new",
  },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "timerules",
    title: msg("Overtime"),
    intro: msg("Factors of normal, overtime and double time hours"),
    scope: "you",
    path: "/api/v1/settings/timerules",
    fields: () => [
      { name: "normal_factor", label: t("Factor of normal hours"), type: "number", required: true },
      { name: "overtime_factor", label: t("Factor of overtime hours"), type: "number", required: true },
      { name: "double_time_factor", label: t("Factor of double time hours"), type: "number", required: true },
      {
        name: "double_time_after_hours",
        label: t("Hours in a day before double time"),
        type: "number",
        required: true,
      },
    ],
  },
];
