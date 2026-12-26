import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "activity_feed";

export const routes: Area["routes"] = [
  { path: "/activity", module, load: () => import("./Feed.tsx") },
  { path: "/audit-logs", permission: "view_audit_logs", load: () => import("./AuditList.tsx") },
  { path: "/audit-logs/:id", permission: "view_audit_logs", sample: "/audit-logs/1", load: () => import("./AuditDetail.tsx") },
  {
    path: "/audit-logs/entity/:entity_type/:entity_id",
    permission: "view_audit_logs",
    sample: "/audit-logs/entity/project/1",
    load: () => import("./AuditEntity.tsx"),
  },
];

export const menu: Area["menu"] = [
  { id: "activity_feed", group: "team", label: msg("Activity Feed"), to: "/activity", module },
  { id: "audit_logs", group: "office", label: msg("Audit Logs"), to: "/audit-logs", permission: "view_audit_logs" },
];

export const commands: Area["commands"] = [];

export const widgets: Area["widgets"] = [
  {
    id: "activity_feed",
    slot: "dashboard",
    label: msg("Recent Activity"),
    module,
    load: () => import("./Widget.tsx"),
  },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "activity",
    title: msg("Activity Feed"),
    intro: msg("Choose what the activity feed shows you"),
    scope: "you",
    path: "/api/v1/settings/activity",
    fields: () => [
      {
        name: "ui_show_activity_feed",
        label: t("Show Activity Feed"),
        type: "switch",
        help: t("Show the recent activity card on the dashboard"),
      },
    ],
  },
];
