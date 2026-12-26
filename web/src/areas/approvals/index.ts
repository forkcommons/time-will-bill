import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "time_approvals";

export const routes: Area["routes"] = [
  { path: "/approvals", module, load: () => import("./ApprovalsList.tsx") },
  { path: "/approvals/:id", module, sample: "/approvals/1", load: () => import("./ApprovalDetail.tsx") },
  { path: "/timesheet-periods", load: () => import("./Periods.tsx") },
];

export const menu: Area["menu"] = [
  { id: "time_approvals", group: "time", label: msg("Time Approvals"), to: "/approvals", module },
  { id: "workforce", group: "team", label: msg("Timesheet Periods"), to: "/timesheet-periods" },
];

export const commands: Area["commands"] = [];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "approvals",
    title: msg("Time Approvals"),
    intro: msg("Choose what the approval pages show you"),
    scope: "you",
    path: "/api/v1/settings/approvals",
    fields: () => [
      {
        name: "ui_show_time_approvals",
        label: t("Show Time Approvals"),
        type: "switch",
        help: t("Show Time Approvals in the menu"),
      },
    ],
  },
];
