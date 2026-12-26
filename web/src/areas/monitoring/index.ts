import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";
import { monitoringFields } from "./fields.ts";

export const routes: Area["routes"] = [
  {
    path: "/settings/monitoring",
    permission: "manage_telemetry",
    load: () => import("./Monitoring.tsx"),
  },
];

export const menu: Area["menu"] = [];

export const commands: Area["commands"] = [];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "monitoring",
    title: msg("Monitoring"),
    intro: msg("Send error reports and metrics to your own server"),
    scope: "office",
    path: "/api/v1/settings/monitoring",
    permission: "manage_telemetry",
    fields: monitoringFields,
  },
];
