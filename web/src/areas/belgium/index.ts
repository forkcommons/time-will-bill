import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const admin = "admin";
const manage = "manage_settings";

export const routes: Area["routes"] = [
  { path: "/belgium/geofences", permission: admin, load: () => import("./Geofences.tsx") },
  { path: "/belgium/reports", load: () => import("./Reports.tsx") },
  { path: "/belgium/compliance", permission: manage, load: () => import("./Compliance.tsx") },
];

export const menu: Area["menu"] = [
  { id: "geofences", group: "office", label: msg("Geofences"), to: "/belgium/geofences", permission: admin },
  { id: "belgium_reports", group: "team", label: msg("Attendance reports"), to: "/belgium/reports" },
  {
    id: "belgium_compliance",
    group: "office",
    label: msg("Belgium rules and Slack"),
    to: "/belgium/compliance",
    permission: manage,
  },
];

export const commands: Area["commands"] = [
  { id: "belgium.geofences", label: msg("Go to Geofences"), to: "/belgium/geofences", permission: admin },
  { id: "belgium.reports", label: msg("Go to Attendance reports"), to: "/belgium/reports" },
  {
    id: "belgium.compliance",
    label: msg("Go to Belgium rules and Slack"),
    to: "/belgium/compliance",
    permission: manage,
  },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "belgium",
    title: msg("Belgium attendance"),
    intro: msg("The overwork note and the Royal Decree rules of the office."),
    scope: "office",
    permission: manage,
    path: "/api/v1/settings/belgium",
    fields: () => [
      { name: "overwork_notes", label: t("Show a note after a long day"), type: "switch" },
      {
        name: "compliance_royal_decree_config",
        label: t("Royal Decree rules as JSON"),
        type: "textarea",
        help: t("Optional. Version, export columns and other changes from the Belgian Royal Decree, written as JSON."),
      },
    ],
  },
];
