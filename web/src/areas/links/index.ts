import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "integrations";
const admin = "admin";

export const routes: Area["routes"] = [
  { path: "/integrations", module, load: () => import("./List.tsx") },
  { path: "/integrations/health", permission: admin, module, load: () => import("./Health.tsx") },
  { path: "/integrations/sync-errors", permission: admin, module, load: () => import("./SyncErrors.tsx") },
  { path: "/integrations/activitywatch/setup", module, load: () => import("./ActivityWatchSetup.tsx") },
  { path: "/integrations/activitywatch/rules", module, load: () => import("./ActivityWatchRules.tsx") },
  { path: "/integrations/activitywatch/inbox", module, load: () => import("./ActivityWatchInbox.tsx") },
  { path: "/integrations/payroll-templates", permission: admin, module, load: () => import("./PayrollTemplates.tsx") },
  { path: "/integrations/:provider/manage", module, sample: "/integrations/quickbooks/manage", load: () => import("./Manage.tsx") },
  { path: "/integrations/:provider/wizard", module, sample: "/integrations/quickbooks/wizard", load: () => import("./Wizard.tsx") },
  { path: "/integrations/:id", module, sample: "/integrations/1", load: () => import("./Detail.tsx") },
];

export const menu: Area["menu"] = [
  { id: "integrations", group: "more", label: msg("Integrations"), to: "/integrations", module },
];

export const commands: Area["commands"] = [
  { id: "links.goto", label: msg("Go to Integrations"), to: "/integrations", module },
  {
    id: "links.payroll",
    label: msg("Go to Payroll export templates"),
    to: "/integrations/payroll-templates",
    permission: admin,
    module,
  },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "links",
    title: msg("Integration accounts"),
    intro: msg(
      "Paste the app keys of the services you connect. Each service's own page shows where its keys are. Stored secrets are never shown again; leave a secret empty to keep it.",
    ),
    scope: "office",
    path: "/api/v1/settings/links",
    permission: "manage_settings",
    module,
    fields: () => [
      { name: "quickbooks_client_id", label: t("QuickBooks OAuth client ID"), type: "text" },
      { name: "quickbooks_client_secret", label: t("QuickBooks OAuth client secret"), type: "password" },
      { name: "xero_client_id", label: t("Xero OAuth client ID"), type: "text" },
      { name: "xero_client_secret", label: t("Xero OAuth client secret"), type: "password" },
      { name: "sage_client_id", label: t("Sage OAuth client ID"), type: "text" },
      { name: "sage_client_secret", label: t("Sage OAuth client secret"), type: "password" },
      { name: "gusto_client_id", label: t("Gusto OAuth client ID"), type: "text" },
      { name: "gusto_client_secret", label: t("Gusto OAuth client secret"), type: "password" },
      { name: "adp_client_id", label: t("ADP OAuth client ID"), type: "text" },
      { name: "adp_client_secret", label: t("ADP OAuth client secret"), type: "password" },
      { name: "jira_client_id", label: t("Jira OAuth client ID"), type: "text" },
      { name: "jira_client_secret", label: t("Jira OAuth client secret"), type: "password" },
      { name: "slack_client_id", label: t("Slack OAuth client ID"), type: "text" },
      { name: "slack_client_secret", label: t("Slack OAuth client secret"), type: "password" },
      { name: "github_client_id", label: t("GitHub OAuth client ID"), type: "text" },
      { name: "github_client_secret", label: t("GitHub OAuth client secret"), type: "password" },
      { name: "gitlab_client_id", label: t("GitLab OAuth client ID"), type: "text" },
      { name: "gitlab_client_secret", label: t("GitLab OAuth client secret"), type: "password" },
      { name: "gitlab_instance_url", label: t("GitLab instance address"), type: "text", placeholder: t("https://gitlab.com") },
      { name: "asana_client_id", label: t("Asana OAuth client ID"), type: "text" },
      { name: "asana_client_secret", label: t("Asana OAuth client secret"), type: "password" },
      { name: "trello_api_key", label: t("Trello API key"), type: "text" },
      { name: "trello_api_secret", label: t("Trello API secret"), type: "password" },
      { name: "microsoft_teams_client_id", label: t("Microsoft Teams OAuth client ID"), type: "text" },
      { name: "microsoft_teams_client_secret", label: t("Microsoft Teams OAuth client secret"), type: "password" },
      { name: "microsoft_teams_tenant_id", label: t("Microsoft Teams tenant ID"), type: "text", placeholder: t("common") },
      { name: "gmail_client_id", label: t("Gmail OAuth client ID"), type: "text" },
      { name: "gmail_client_secret", label: t("Gmail OAuth client secret"), type: "password" },
      {
        name: "integration_import_client_name",
        label: t("Client for projects imported by integrations"),
        type: "text",
        help: t("Projects and tasks that a sync makes belong to this client."),
      },
      {
        name: "integration_sync_user_id",
        label: t("Person who owns imported rows"),
        type: "text",
        help: t("Number of a person. Leave empty to use the first administrator."),
      },
      {
        name: "allow_private_addresses",
        label: t("Allow connections to private and local addresses"),
        type: "switch",
        help: t("ActivityWatch often runs on this computer. Turn this on only when an integration must reach a local address."),
      },
    ],
  },
  {
    id: "links_personal",
    title: msg("Integrations in the menu"),
    scope: "you",
    path: "/api/v1/settings/links_personal",
    fields: () => [
      { name: "ui_show_integrations", label: t("Show Integrations in the menu"), type: "switch" },
    ],
  },
];
