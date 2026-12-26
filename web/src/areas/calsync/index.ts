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
      "These values let people connect their own calendars. Create one app at Google and/or Microsoft, paste its IDs here, then each person connects a calendar in Calendar sync. The program web address is in the office settings.",
    ),
    scope: "office",
    path: "/api/v1/settings/calsync",
    permission: admin,
    module,
    fields: () => [
      {
        name: "google_calendar_client_id",
        label: t("Google Calendar OAuth client ID"),
        type: "text",
        help: t("Create a Web application OAuth client in the Google Cloud console. In Authorized redirect URIs paste your program web address followed by /api/v1/calendar-integrations/google/callback (for example https://time.example.com/api/v1/calendar-integrations/google/callback). Paste its Client ID here."),
      },
      {
        name: "google_calendar_client_secret",
        label: t("Google Calendar OAuth client secret"),
        type: "password",
        help: t("The Client secret from the same Google OAuth client. Leave empty to keep the stored secret."),
      },
      {
        name: "outlook_calendar_client_id",
        label: t("Outlook Calendar OAuth client ID"),
        type: "text",
        help: t("In your Microsoft Entra app registration, add a Web redirect address: your program web address followed by /api/v1/calendar-integrations/outlook/callback (for example https://time.example.com/api/v1/calendar-integrations/outlook/callback). Paste the Application (client) ID here."),
      },
      {
        name: "outlook_calendar_client_secret",
        label: t("Outlook Calendar OAuth client secret"),
        type: "password",
        help: t("The client secret value from Certificates and secrets in the same app registration. Leave empty to keep the stored secret."),
      },
      {
        name: "outlook_calendar_tenant_id",
        label: t("Outlook tenant ID"),
        type: "text",
        placeholder: t("common"),
        help: t("Leave empty for common, which accepts work, school and personal accounts. Enter your Directory (tenant) ID when the app only accepts your organization."),
      },
      {
        name: "outlook_email_client_id",
        label: t("Outlook email OAuth client ID"),
        type: "text",
        help: t("The Application (client) ID of the app registration used to read mail."),
      },
      {
        name: "outlook_email_client_secret",
        label: t("Outlook email OAuth client secret"),
        type: "password",
        help: t("Its client secret. The app registration needs Mail.Read, User.Read and offline_access. Leave empty to keep the stored secret."),
      },
    ],
  },
];
