import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "calendar";
const admin = "manage_settings";

export const routes: Area["routes"] = [
  { path: "/calendar/integrations", module, load: () => import("./List.tsx") },
  { path: "/calendar/integrations/caldav", module, load: () => import("./CaldavSetup.tsx") },
  { path: "/calendar/integrations/ics", module, load: () => import("./IcsSetup.tsx") },
  {
    path: "/calendar/integrations/:id",
    module,
    sample: "/calendar/integrations/1",
    load: () => import("./Detail.tsx"),
  },
  { path: "/calendar/proposals", module, load: () => import("./Proposals.tsx") },
];

export const menu: Area["menu"] = [
  {
    id: "calendar_integrations",
    group: "more",
    label: msg("Calendar sync"),
    to: "/calendar/integrations",
    module,
  },
  {
    id: "calendar_proposals",
    group: "time",
    label: msg("Proposed hours"),
    to: "/calendar/proposals",
    module,
  },
];

export const commands: Area["commands"] = [
  {
    id: "calendar_sync.goto",
    label: msg("Go to Calendar sync"),
    to: "/calendar/integrations",
    module,
  },
  {
    id: "calendar_sync.proposals",
    label: msg("Go to Proposed hours"),
    to: "/calendar/proposals",
    module,
  },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "calsync",
    title: msg("Calendar sync accounts"),
    intro: msg(
      "OAuth apps for Google Calendar, Outlook Calendar and Outlook email. Only administrators can change these values.",
    ),
    scope: "office",
    path: "/api/v1/settings/calsync",
    permission: admin,
    module,
    fields: () => [
      { name: "google_calendar_client_id", label: t("Google Calendar OAuth client ID"), type: "text" },
      {
        name: "google_calendar_client_secret",
        label: t("Google Calendar OAuth client secret"),
        type: "password",
        help: t("Leave empty to keep the stored secret."),
      },
      { name: "outlook_calendar_client_id", label: t("Outlook Calendar OAuth client ID"), type: "text" },
      {
        name: "outlook_calendar_client_secret",
        label: t("Outlook Calendar OAuth client secret"),
        type: "password",
        help: t("Leave empty to keep the stored secret."),
      },
      {
        name: "outlook_calendar_tenant_id",
        label: t("Outlook tenant ID"),
        type: "text",
        placeholder: t("common"),
        help: t("Leave empty for multi-tenant apps. Enter your Azure AD tenant ID for a single-tenant app."),
      },
      { name: "outlook_email_client_id", label: t("Outlook email OAuth client ID"), type: "text" },
      {
        name: "outlook_email_client_secret",
        label: t("Outlook email OAuth client secret"),
        type: "password",
        help: t("Requires Mail.Read and offline_access on your Azure app registration."),
      },
    ],
  },
];
