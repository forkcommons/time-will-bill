// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  ActivityWatchRule,
  ConfigField,
  ConfigSchema,
  Integration,
  IntegrationEvent,
  IntegrationSyncError,
  PayrollSyncLog,
  PayrollTemplate,
  ProviderSummary,
  SyncResult,
  TestResult,
} from "./types/index.ts";
import type { PendingActivity } from "../activity/types/index.ts";

const T0 = "2026-03-01T08:00:00Z";

function field(
  name: string,
  kind: string,
  label: string,
  section: string,
  extra: Partial<ConfigField> = {},
): ConfigField {
  return {
    name,
    kind,
    label,
    description: "",
    help: "",
    placeholder: null,
    default: null,
    required: false,
    options: [],
    section,
    ...extra,
  };
}

function schemaFor(provider: string): ConfigSchema {
  if (provider === "quickbooks") {
    return {
      fields: [
        field("realm_id", "text", "Company ID (Realm ID)", "Connection Settings", { required: true }),
        field("use_sandbox", "boolean", "Use Sandbox", "Connection Settings", { default: true }),
        field("sync_direction", "select", "Sync Direction", "Sync Settings", {
          default: "timetracker_to_quickbooks",
          options: [
            { value: "quickbooks_to_timetracker", label: "QuickBooks → Time Will Bill (Import only)" },
            { value: "timetracker_to_quickbooks", label: "Time Will Bill → QuickBooks (Export only)" },
            { value: "bidirectional", label: "Bidirectional (Two-way sync)" },
          ],
        }),
        field("sync_items", "array", "Items to Sync", "Sync Settings", {
          default: ["invoices", "expenses"],
          options: [
            { value: "invoices", label: "Invoices" },
            { value: "expenses", label: "Expenses" },
          ],
        }),
        field("sync_invoices", "boolean", "Sync Invoices", "Sync Settings", { default: true }),
        field("sync_expenses", "boolean", "Sync Expenses", "Sync Settings", { default: true }),
        field("auto_sync", "boolean", "Auto Sync", "Sync Settings", { default: false }),
        field("sync_interval", "select", "Sync Schedule", "Sync Settings", {
          default: "manual",
          options: [
            { value: "manual", label: "Manual only" },
            { value: "hourly", label: "Every hour" },
            { value: "daily", label: "Daily" },
          ],
        }),
        field("default_expense_account_id", "text", "Default Expense Account ID", "Data Mapping"),
        field("customer_mappings", "json", "Customer Mappings", "Data Mapping"),
        field("item_mappings", "json", "Item Mappings", "Data Mapping"),
        field("account_mappings", "json", "Account Mappings", "Data Mapping"),
      ],
      required: ["realm_id"],
      sections: [
        { title: "Connection Settings", description: "Configure your QuickBooks connection", fields: ["realm_id", "use_sandbox"] },
        {
          title: "Sync Settings",
          description: "Configure what and how to sync",
          fields: ["sync_direction", "sync_items", "sync_invoices", "sync_expenses", "auto_sync", "sync_interval"],
        },
        {
          title: "Data Mapping",
          description: "Map Time Will Bill data to QuickBooks",
          fields: ["default_expense_account_id", "customer_mappings", "item_mappings", "account_mappings"],
        },
      ],
      sync_settings: {},
      steps: ["OAuth", "Company", "Sync Config", "Mappings", "Review"],
    };
  }
  if (provider === "gusto") {
    return {
      fields: [
        field("company_uuid", "text", "Company UUID", "Company", { required: true }),
        field("api_version", "text", "API version", "Company"),
        field("employee_mapping", "json", "Employee mapping", "Company"),
      ],
      required: ["company_uuid"],
      sections: [
        { title: "Company", description: "The Gusto company to push hours to", fields: ["company_uuid", "api_version", "employee_mapping"] },
      ],
      sync_settings: {},
      steps: ["OAuth", "Company", "Review"],
    };
  }
  if (provider === "adp") {
    return {
      fields: [
        field("payroll_group_code", "text", "Payroll group code", "Payroll group"),
        field("payroll_processing_job_id", "text", "Payroll processing job ID", "Payroll group"),
        field("employee_mapping", "json", "Employee mapping", "Payroll group"),
      ],
      required: [],
      sections: [
        { title: "Payroll group", description: "ADP payroll group code", fields: ["payroll_group_code", "payroll_processing_job_id", "employee_mapping"] },
      ],
      sync_settings: {},
      steps: ["OAuth", "Payroll group", "Review"],
    };
  }
  if (provider === "sage") {
    return {
      fields: [
        field("sync_invoices", "boolean", "Push Invoices", "Sync Settings", { default: true }),
        field("auto_sync", "boolean", "Auto Sync", "Sync Settings", { default: false }),
      ],
      required: [],
      sections: [
        { title: "Sync Settings", description: "Configure what and how to sync", fields: ["sync_invoices", "auto_sync"] },
      ],
      sync_settings: {},
      steps: ["OAuth", "Sync options", "Review"],
    };
  }
  const sync = field("sync_direction", "select", "Sync Direction", "Sync Settings", {
    default: "provider_to_timetracker",
    options: [
      { value: "provider_to_timetracker", label: "Provider → Time Will Bill (Import only)" },
      { value: "timetracker_to_provider", label: "Time Will Bill → Provider (Export only)" },
      { value: "bidirectional", label: "Bidirectional (Two-way sync)" },
    ],
  });
  const auto = field("auto_sync", "boolean", "Auto Sync", "Sync Settings", { default: false });
  return {
    fields: [sync, auto],
    required: [],
    sections: [{ title: "Sync Settings", description: "Configure what and how to sync", fields: ["sync_direction", "auto_sync"] }],
    sync_settings: {},
    steps: ["Settings", "Review"],
  };
}

const providerRows: [string, string, string, string, string, boolean][] = [
  ["quickbooks", "QuickBooks Online", "Sync invoices, expenses, and payments with QuickBooks", "quickbooks", "oauth", true],
  ["xero", "Xero", "Sync invoices, expenses, and payments with Xero", "xero", "oauth", true],
  ["sage", "Sage Business Cloud", "Sync invoices, contacts, and payments with Sage", "sage", "oauth", true],
  ["datev", "DATEV", "Export invoices as DATEV EXTF Buchungsstapel CSV", "datev", "file_export", true],
  ["dexxter", "Dexxter", "Export sales invoices as PDF for upload into Dexxter", "dexxter", "file_export", true],
  ["gusto", "Gusto", "Push time entries as payroll hours to Gusto", "gusto", "oauth", true],
  ["adp", "ADP Workforce Now", "Push payroll batches to ADP Workforce Now", "adp", "oauth", true],
  ["jira", "Jira", "Sync issues and track time in Jira", "jira", "oauth", true],
  ["asana", "Asana", "Sync tasks and projects with Asana", "asana", "oauth", true],
  ["trello", "Trello", "Sync boards and cards with Trello", "trello", "trello", true],
  ["linear", "Linear", "Import Linear issues as tasks", "tasks", "api_key", true],
  ["github", "GitHub", "Sync issues and track time from GitHub", "github", "oauth", true],
  ["gitlab", "GitLab", "Sync issues and track time from GitLab", "gitlab", "oauth", true],
  ["gmail", "Gmail", "Sync Gmail threads into CRM", "gmail", "oauth", false],
  ["outlook_email", "Outlook Email", "Sync Outlook mail into CRM", "outlook", "oauth", false],
  ["microsoft_teams", "Microsoft Teams", "Send notifications and sync with Microsoft Teams", "microsoft-teams", "oauth", true],
  ["slack", "Slack", "Send notifications and sync with Slack", "slack", "oauth", true],
  ["activitywatch", "ActivityWatch", "Import window and web activity as automatic time entries", "desktop", "config", true],
];

const providers: ProviderSummary[] = providerRows.map(([provider, display_name, description, icon, auth_kind, is_global]) => ({
  provider,
  display_name,
  description,
  icon,
  auth_kind,
  is_global,
  has_setup_wizard: true,
}));

const providersExtra: ProviderSummary[] = [
  {
    provider: "github_connector",
    display_name: "GitHub issues",
    description: "Auto-create tasks from GitHub issues and run a timer on assignment",
    icon: "github",
    is_global: false,
    auth_kind: "personal_token",
    has_setup_wizard: false,
  },
  {
    provider: "slack_connector",
    display_name: "Slack notifications",
    description: "Notify a Slack channel on timer events and run /tt slash commands",
    icon: "slack",
    is_global: false,
    auth_kind: "bot_token",
    has_setup_wizard: false,
  },
];

export function mock(): MockRoute[] {
  let integrations: Integration[] = [
    {
      id: 1,
      name: "QuickBooks Online",
      provider: "quickbooks",
      user_id: null,
      is_global: true,
      is_active: true,
      config: { realm_id: "123456789", use_sandbox: true, sync_invoices: true, sync_expenses: true },
      secret_fields: [],
      last_sync_at: "2026-03-04T09:30:00Z",
      last_sync_status: "success",
      last_error: null,
      has_credentials: true,
      created_at: T0,
      updated_at: T0,
    },
    {
      id: 2,
      name: "Xero",
      provider: "xero",
      user_id: null,
      is_global: true,
      is_active: false,
      config: {},
      secret_fields: [],
      last_sync_at: null,
      last_sync_status: null,
      last_error: "Xero tenant not configured",
      has_credentials: false,
      created_at: T0,
      updated_at: T0,
    },
  ];
  const events: IntegrationEvent[] = [
    {
      id: 1,
      integration_id: 1,
      event_type: "sync",
      status: "success",
      message: "Successfully synced 2 items.",
      event_metadata: { synced_count: 2 },
      created_at: "2026-03-04T09:30:00Z",
    },
    {
      id: 2,
      integration_id: 1,
      event_type: "test_connection",
      status: "success",
      message: "Connected to QuickBooks company: Acme Books",
      event_metadata: {},
      created_at: "2026-03-03T08:00:00Z",
    },
  ];
  const syncErrors: IntegrationSyncError[] = [
    {
      id: 1,
      connector: "quickbooks",
      entity_type: "invoice",
      entity_id: 4,
      error_message: "Customer mapping not found for client 2.",
      retry_count: 0,
      resolved: false,
      created_at: "2026-03-04T09:00:00Z",
      updated_at: "2026-03-04T09:00:00Z",
      last_retry_at: null,
    },
  ];
  let templates: PayrollTemplate[] = [
    {
      id: 1,
      name: "Generic Payroll",
      columns: ["user_id", "username", "employee_id", "week_year", "week_number", "period_start", "period_end", "project_code", "hours", "amount"],
      grouping: "week",
      filters: {},
      format: "csv",
      delimiter: ",",
      is_default: true,
      is_builtin: true,
      created_at: T0,
      updated_at: T0,
    },
  ];
  let logs: PayrollSyncLog[] = [
    {
      id: 1,
      provider: "gusto",
      integration_id: 3,
      period_start: "2026-02-16",
      period_end: "2026-03-01",
      status: "success",
      employee_count: 2,
      hours_total: 80,
      external_batch_id: "batch-1",
      error_message: null,
      payload_summary: {},
      created_by: 1,
      created_at: "2026-03-01T10:00:00Z",
      completed_at: "2026-03-01T10:00:05Z",
    },
  ];
  let rules: ActivityWatchRule[] = [
    {
      id: 1,
      user_id: 1,
      name: "Editor",
      pattern_type: "app",
      pattern_value: "VS Code",
      project_id: 1,
      task_id: null,
      tags: [],
      billable: true,
      min_duration_seconds: 60,
      priority: 100,
      is_active: true,
      created_at: T0,
      updated_at: T0,
    },
  ];
  const inbox: PendingActivity[] = [
    {
      id: 1,
      user_id: 1,
      aw_bucket: "aw-watcher-window_host",
      app_name: "VS Code",
      title: "main.rs",
      url: null,
      started_at: "2026-03-04T09:00:00Z",
      duration_seconds: 600,
      matched_rule_id: 1,
      suggested_project_id: 1,
      suggested_task_id: null,
      suggested_billable: true,
      external_uid: "uid-1",
      status: "pending",
      notes: "ActivityWatch: VS Code - main.rs",
      created_at: "2026-03-04T09:10:00Z",
    },
  ];
  let githubConfig: Record<string, unknown> = {
    repo_owner: "octo",
    repo_name: "repo1",
    default_project_id: 1,
    auto_start_timer: false,
    label_filter: "",
  };
  let slackConfig: Record<string, unknown> = {};
  let awConfig: Record<string, unknown> = {};

  const projects = [
    { id: 1, name: "Website" },
    { id: 2, name: "Support" },
  ];
  let nextIntegration = 10;

  const findIntegration = (id: string | undefined) => integrations.find((i) => i.id === Number(id));
  const integrationForProvider = (provider: string | undefined) =>
    integrations.find((i) => i.provider === provider);

  const testReply = (integration?: Integration): TestResult =>
    integration && integration.is_active
      ? { success: true, message: "Connection test successful!" }
      : { success: false, message: "Connection test failed: not configured" };

  return [
    ["GET", "/api/v1/integrations", () =>
      ok({ integrations: integrations.map((i) => ({ ...i })), providers: [...providers, ...providersExtra], projects, is_admin: true })],
    ["GET", "/api/v1/integrations/providers", () => ok({ providers: [...providers, ...providersExtra] })],
    ["GET", "/api/v1/integrations/health", () =>
      ok({
        rows: integrations.map((integration) => ({
          integration,
          has_credentials: integration.has_credentials,
          token_expires_at: integration.has_credentials ? "2026-12-01T10:00:00Z" : null,
          token_is_expired: false,
          token_needs_refresh: false,
        })),
      })],
    ["GET", "/api/v1/integrations/sync-errors", () => ok({ errors: syncErrors.filter((e) => !e.resolved) })],
    ["POST", "/api/v1/integrations/sync-errors/:id/resolve", ({ params }) => {
      const row = syncErrors.find((e) => e.id === Number(params.id));
      if (!row) return problem(404, "Sync error not found");
      row.resolved = true;
      return ok({ success: true, message: "Error marked resolved" });
    }],
    ["POST", "/api/v1/integrations/sync-errors/:id/retry", ({ params }) => {
      const row = syncErrors.find((e) => e.id === Number(params.id));
      if (!row) return problem(404, "Sync error not found");
      row.retry_count += 1;
      return ok({ success: true, message: "Retry triggered" });
    }],
    // ActivityWatch doors
    ["GET", "/api/v1/integrations/activitywatch/setup", () =>
      ok({
        integration: { id: 5, is_active: true, config: awConfig },
        projects,
        schema: schemaFor("activitywatch"),
      })],
    ["POST", "/api/v1/integrations/activitywatch/setup", ({ body }) => {
      awConfig = { ...(body as Record<string, unknown>) };
      return ok({
        success: true,
        message: "ActivityWatch integration configured successfully.",
        integration: { id: 5, is_active: true, config: awConfig },
        test: { success: true, message: "Connected to ActivityWatch." },
      });
    }],
    ["GET", "/api/v1/integrations/activitywatch/rules", () =>
      ok({ rules: rules.map((r) => ({ ...r })), projects, pattern_types: ["app", "domain", "title_regex", "url_regex"] })],
    ["POST", "/api/v1/integrations/activitywatch/rules", ({ body }) => {
      const input = body as Partial<ActivityWatchRule>;
      if (!input.pattern_value) return problem(400, "Pattern is required", { fields: { pattern_value: "Pattern is required" } });
      const rule: ActivityWatchRule = {
        id: rules.length + 1,
        user_id: 1,
        name: input.name || "Rule",
        pattern_type: input.pattern_type || "app",
        pattern_value: input.pattern_value,
        project_id: input.project_id ?? null,
        task_id: null,
        tags: [],
        billable: input.billable ?? true,
        min_duration_seconds: input.min_duration_seconds ?? null,
        priority: input.priority ?? 100,
        is_active: true,
        created_at: T0,
        updated_at: T0,
      };
      rules = [...rules, rule];
      return ok({ success: true, message: "Rule created", rule }, 201);
    }],
    ["POST", "/api/v1/integrations/activitywatch/rules/:id/delete", ({ params }) => {
      rules = rules.filter((r) => r.id !== Number(params.id));
      return ok({ success: true, message: "Rule deleted" });
    }],
    ["GET", "/api/v1/integrations/activitywatch/inbox", () => ok({ items: inbox.filter((i) => i.status === "pending") })],
    ["POST", "/api/v1/integrations/activitywatch/inbox/:id/approve", ({ params }) => {
      const item = inbox.find((i) => i.id === Number(params.id));
      if (!item) return problem(404, "Activity not found");
      item.status = "approved";
      return ok({ success: true, message: "Activity approved", item });
    }],
    ["POST", "/api/v1/integrations/activitywatch/inbox/:id/discard", ({ params }) => {
      const item = inbox.find((i) => i.id === Number(params.id));
      if (!item) return problem(404, "Activity not found");
      item.status = "discarded";
      return ok({ success: true, message: "Activity discarded", item });
    }],
    // Personal connectors
    ["GET", "/api/integrations/github/status", () =>
      ok({
        ok: true,
        connected: Boolean(githubConfig.repo_owner && githubConfig.repo_name),
        repo_owner: githubConfig.repo_owner ?? null,
        repo_name: githubConfig.repo_name ?? null,
        default_project_id: githubConfig.default_project_id ?? null,
        auto_start_timer: false,
        label_filter: githubConfig.label_filter || null,
        has_webhook_secret: false,
        webhook_url: "https://time.example.test/api/integrations/github/webhook",
        last_sync_at: null,
      })],
    ["POST", "/api/integrations/github/config", ({ body }) => {
      githubConfig = { ...githubConfig, ...(body as Record<string, unknown>) };
      return ok({ ok: true, is_active: true });
    }],
    ["POST", "/api/integrations/github/test", () => ok({ success: true, message: "Connected as octo" })],
    ["POST", "/api/integrations/github/sync", () => ok({ ok: true, synced: 2, skipped: 1, errors: [], error: null })],
    ["GET", "/api/integrations/slack/status", () =>
      ok({
        ok: true,
        connected: Boolean(slackConfig.bot_token),
        channel_id: slackConfig.channel_id ?? null,
        notify_on_start: Boolean(slackConfig.notify_on_start),
        notify_on_stop: Boolean(slackConfig.notify_on_stop),
        daily_summary: Boolean(slackConfig.daily_summary),
        daily_summary_time: slackConfig.daily_summary_time ?? "18:00",
        linked_slack_user_id: slackConfig.linked_slack_user_id ?? null,
        has_signing_secret: Boolean(slackConfig.signing_secret),
        events_url: "https://time.example.test/api/integrations/slack/events",
      })],
    ["POST", "/api/integrations/slack/config", ({ body }) => {
      slackConfig = { ...slackConfig, ...(body as Record<string, unknown>) };
      return ok({ ok: true, is_active: Boolean(slackConfig.bot_token) });
    }],
    ["POST", "/api/integrations/slack/test", () => ok({ ok: true })],
    // Payroll
    ["GET", "/api/v1/payroll-templates", () =>
      ok({
        templates,
        logs,
        default_columns: templates[0]!.columns,
        groupings: ["week", "day", "project"],
        formats: ["csv", "xlsx"],
        providers: ["gusto", "adp"],
      })],
    ["POST", "/api/v1/payroll-templates", ({ body }) => {
      const input = body as Record<string, unknown>;
      if (!input.name) return problem(400, "Name is required", { fields: { name: "Name is required" } });
      const template: PayrollTemplate = {
        id: templates.length + 1,
        name: String(input.name),
        columns: Array.isArray(input.columns) ? (input.columns as string[]) : String(input.columns || "").split(",").map((c) => c.trim()).filter(Boolean),
        grouping: String(input.grouping || "week"),
        filters: {},
        format: String(input.format || "csv"),
        delimiter: String(input.delimiter || ","),
        is_default: Boolean(input.is_default),
        is_builtin: false,
        created_at: T0,
        updated_at: T0,
      };
      templates = [...templates, template];
      return ok({ success: true, message: "Payroll template created", template }, 201);
    }],
    ["PUT", "/api/v1/payroll-templates/:id", ({ params, body }) => {
      const input = body as Record<string, unknown>;
      const template = templates.find((t) => t.id === Number(params.id));
      if (!template) return problem(404, "Payroll template not found");
      Object.assign(template, {
        name: input.name ?? template.name,
        grouping: input.grouping ?? template.grouping,
        format: input.format ?? template.format,
        delimiter: input.delimiter ?? template.delimiter,
        is_default: input.is_default ?? template.is_default,
        columns: input.columns ? String(input.columns).split(",").map((c) => c.trim()).filter(Boolean) : template.columns,
      });
      return ok({ success: true, message: "Template updated", template });
    }],
    ["POST", "/api/v1/payroll-templates/:id/delete", ({ params }) => {
      const template = templates.find((t) => t.id === Number(params.id));
      if (!template) return problem(404, "Payroll template not found");
      if (template.is_builtin) return problem(409, "Cannot delete built-in templates");
      templates = templates.filter((t) => t.id !== template.id);
      return ok({ success: true, message: "Template deleted" });
    }],
    ["POST", "/api/v1/payroll-sync", ({ body }) => {
      const input = body as { provider?: string; start_date?: string; end_date?: string };
      if (!input.provider || !["gusto", "adp"].includes(input.provider)) return problem(400, "Unknown payroll provider");
      if (!input.start_date || !input.end_date) return problem(400, "Start and end dates are required");
      const log: PayrollSyncLog = {
        id: logs.length + 1,
        provider: input.provider,
        integration_id: 3,
        period_start: input.start_date,
        period_end: input.end_date,
        status: "success",
        employee_count: 2,
        hours_total: 80,
        external_batch_id: "batch-new",
        error_message: null,
        payload_summary: {},
        created_by: 1,
        created_at: T0,
        completed_at: T0,
      };
      logs = [log, ...logs];
      return ok({ success: true, synced: 2, message: "Payroll push succeeded (2 employees)", log });
    }],
    // Manage pages
    ["GET", "/api/v1/integrations/:provider/manage", ({ params }) => {
      const provider = params.provider!;
      const summary = [...providers, ...providersExtra].find((p) => p.provider === provider);
      if (!summary) return problem(404, "Integration provider not available.");
      const integration = integrationForProvider(provider) ?? null;
      return ok({
        provider,
        display_name: summary.display_name,
        description: summary.description,
        icon: summary.icon,
        auth_kind: summary.auth_kind,
        is_global: summary.is_global,
        has_setup_wizard: summary.has_setup_wizard,
        integration,
        config_schema: schemaFor(provider),
        credentials: { client_id: provider === "quickbooks" ? "qb-client-id" : "", secret_set: true, tenant_id: "", instance_url: "" },
        linear_api_key_set: false,
        redirect_uri: `https://time.example.test/api/v1/integrations/${provider}/callback`,
        can_edit_credentials: true,
        users: [
          { id: 1, username: "sam", name: "Sam Example" },
          { id: 2, username: "ada", name: "Ada Lovelace" },
        ],
      });
    }],
    ["POST", "/api/v1/integrations/:provider/manage", ({ params, body }) => {
      const provider = params.provider!;
      const input = body as Record<string, unknown>;
      let integration = integrationForProvider(provider);
      if (!integration) {
        integration = {
          id: nextIntegration++,
          name: [...providers, ...providersExtra].find((p) => p.provider === provider)?.display_name ?? provider,
          provider,
          user_id: null,
          is_global: true,
          is_active: false,
          config: {},
          secret_fields: [],
          last_sync_at: null,
          last_sync_status: null,
          last_error: null,
          has_credentials: false,
          created_at: T0,
          updated_at: T0,
        };
        integrations = [...integrations, integration];
      }
      if (input.action === "update_config" || Object.keys(input).some((k) => k !== "action")) {
        integration.config = { ...(integration.config as Record<string, unknown>), ...input } as Integration["config"];
      }
      if (input.action === "update_credentials" || input.action === "update_linear_api_key") {
        integration.has_credentials = true;
        integration.is_active = true;
      }
      return ok({ success: true, message: "Configuration saved.", integration, redirect_url: null });
    }],
    ["POST", "/api/v1/integrations/:provider/wizard", ({ params, body }) => {
      const provider = params.provider!;
      const input = body as Record<string, unknown>;
      let integration = integrationForProvider(provider);
      if (!integration) {
        integration = {
          id: nextIntegration++,
          name: [...providers, ...providersExtra].find((p) => p.provider === provider)?.display_name ?? provider,
          provider,
          user_id: null,
          is_global: true,
          is_active: false,
          config: {},
          secret_fields: [],
          last_sync_at: null,
          last_sync_status: null,
          last_error: null,
          has_credentials: false,
          created_at: T0,
          updated_at: T0,
        };
        integrations = [...integrations, integration];
      }
      integration.config = { ...(integration.config as Record<string, unknown>), ...input } as Integration["config"];
      integration.has_credentials = true;
      integration.is_active = provider !== "xero";
      return ok({ success: true, message: "Integration configured successfully!", integration, redirect_url: `/integrations/${provider}/manage` });
    }],
    ["POST", "/api/v1/integrations/:provider/wizard/test-connection", () =>
      ok({ success: true, message: "Connection test successful!" })],
    ["GET", "/api/v1/integrations/:id", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return problem(404, "Integration not found");
      return ok({
        integration,
        events: events.filter((e) => e.integration_id === integration.id),
        credentials: integration.has_credentials
          ? {
              token_type: "Bearer",
              scope: "read write",
              expires_at: "2026-12-01T10:00:00Z",
              is_expired: false,
              needs_refresh: false,
              extra_data: { company_name: "Acme Books" },
              has_access_token: true,
              has_refresh_token: true,
            }
          : null,
        schema: schemaFor(integration.provider),
      });
    }],
    ["POST", "/api/v1/integrations/:id/test", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return problem(404, "Integration not found");
      return ok(testReply(integration));
    }],
    ["POST", "/api/v1/integrations/:id/sync", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return problem(404, "Integration not found");
      const result: SyncResult = {
        success: true,
        message: "Successfully synced 2 items.",
        synced_count: 2,
        synced_items: 2,
        errors: [],
        filename: null,
        path: null,
        imported: null,
        skipped: null,
      };
      return ok(result);
    }],
    ["POST", "/api/v1/integrations/:id/reset", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return problem(404, "Integration not found");
      integration.is_active = false;
      integration.has_credentials = false;
      integration.config = {};
      return ok({ success: true, message: "Integration reset successfully. You can now reconfigure it.", integration });
    }],
    ["POST", "/api/v1/integrations/:id/delete", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return problem(404, "Integration not found");
      integrations = integrations.filter((i) => i.id !== integration.id);
      return ok({ success: true, message: "Integration deleted successfully." });
    }],
    ["DELETE", "/api/v1/integrations/:id", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return problem(404, "Integration not found");
      integrations = integrations.filter((i) => i.id !== integration.id);
      return ok({ success: true, message: "Integration deleted successfully." });
    }],
    ["GET", "/api/v1/integrations/:id/export/download", () => problem(404, "No export available yet. Run Sync Now first.")],
  ];
}
