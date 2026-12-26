// The administrator pages of the base: network access and diagnostics.
import { msg, type SettingsPageDef } from "../../kit";
import { diagnosticsFields, networkFields } from "./pages.ts";

export const networkPage: SettingsPageDef = {
  id: "network",
  title: msg("Network access"),
  intro: msg("Allow the program to call servers on your own computer or office network."),
  scope: "office",
  path: "/api/v1/settings/network",
  permission: "admin",
  fields: networkFields,
};

export const diagnosticsPage: SettingsPageDef = {
  id: "diagnostics",
  title: msg("Diagnostics"),
  intro: msg("Write slow SQL statements and slow requests to the log."),
  scope: "office",
  path: "/api/v1/settings/diagnostics",
  permission: "admin",
  fields: diagnosticsFields,
};
