// Pieces shared by the screens of links.
import { api, Badge, Data, t, type Field, type Option, type Tone, type Values } from "../../kit";
import type { ConfigField, ConfigSchema, Integration } from "./types/index.ts";

export const integrationsApi = "/api/v1/integrations";

export interface ProviderGroup {
  id: string;
  title: string;
  providers: string[];
}

export const providerGroups: ProviderGroup[] = [
  {
    id: "accounting",
    title: "Accounting and payroll",
    providers: ["quickbooks", "xero", "sage", "datev", "dexxter", "gusto", "adp"],
  },
  { id: "work", title: "Work and tasks", providers: ["jira", "asana", "trello", "linear", "github", "gitlab"] },
  { id: "mail", title: "Mail and chat", providers: ["gmail", "outlook_email", "microsoft_teams", "slack"] },
  { id: "time", title: "Automatic time", providers: ["activitywatch"] },
];

export const providerNameMap: Record<string, string> = {
  quickbooks: "QuickBooks Online",
  xero: "Xero",
  sage: "Sage Business Cloud",
  datev: "DATEV",
  dexxter: "Dexxter",
  gusto: "Gusto",
  adp: "ADP Workforce Now",
  jira: "Jira",
  asana: "Asana",
  trello: "Trello",
  linear: "Linear",
  github: "GitHub",
  github_connector: "GitHub issues",
  gitlab: "GitLab",
  gmail: "Gmail",
  outlook_email: "Outlook Email",
  microsoft_teams: "Microsoft Teams",
  slack: "Slack",
  slack_connector: "Slack notifications",
  activitywatch: "ActivityWatch",
};

export const providerLabel = (provider: string): string => {
  const english = providerNameMap[provider];
  return english ? t(english) : provider;
};

export const authKindLabel = (kind: string): string => {
  switch (kind) {
    case "oauth":
      return t("Sign in with the service");
    case "api_key":
      return t("Personal API key");
    case "personal_token":
      return t("Personal access token");
    case "bot_token":
      return t("Bot token and signing secret");
    case "file_export":
      return t("File export");
    case "trello":
      return t("API key and token");
    case "config":
      return t("Server address");
    default:
      return t("Configuration");
  }
};

export function SyncStatusBadge({ status }: { status: string | null }) {
  if (!status) return <Badge tone="neutral">{t("Never synced")}</Badge>;
  const tone: Tone = status === "success" ? "good" : status === "error" ? "bad" : status === "enter_again" ? "warn" : "neutral";
  const label =
    status === "success"
      ? t("Success")
      : status === "error"
        ? t("Error")
        : status === "enter_again"
          ? t("Enter again")
          : status;
  return <Badge tone={tone}>{label}</Badge>;
}

export function ActiveBadge({ active }: { active: boolean }) {
  return <Badge tone={active ? "good" : "neutral"}>{active ? t("Active") : t("Inactive")}</Badge>;
}

export function EventStatusBadge({ status }: { status: string }) {
  const tone: Tone = status === "success" ? "good" : status === "error" ? "bad" : "neutral";
  const label = status === "success" ? t("Success") : status === "error" ? t("Error") : status;
  return <Badge tone={tone}>{label}</Badge>;
}

/** Converts a server config field into a kit form field. */
export function toField(schemaField: ConfigField): Field {
  const help = [schemaField.description, schemaField.help].filter(Boolean).join(" ");
  const base: Field = {
    name: schemaField.name,
    label: schemaField.label,
    type: "text",
    required: schemaField.required,
    help: help || undefined,
  };
  switch (schemaField.kind) {
    case "boolean":
      return { ...base, type: "switch" };
    case "number":
      return { ...base, type: "number" };
    case "password":
      return {
        ...base,
        type: "password",
        placeholder: t("Leave empty to keep the stored secret"),
        help: `${help} ${t("Stored secrets are never shown.")}`.trim(),
      };
    case "select":
      return {
        ...base,
        type: "choice",
        placeholder: schemaField.placeholder ?? undefined,
        options: schemaField.options.map((o) => ({ value: o.value, label: o.label })),
      };
    case "array":
      return {
        ...base,
        type: "multi",
        options: schemaField.options.map((o) => ({ value: o.value, label: o.label })),
      };
    case "json":
      return { ...base, type: "textarea", placeholder: schemaField.placeholder ?? undefined };
    default:
      return { ...base, type: "text", placeholder: schemaField.placeholder ?? undefined };
  }
}

/** The value of a form field from the stored configuration. */
export function fieldValue(schemaField: ConfigField, config: Record<string, unknown>): unknown {
  const stored = config[schemaField.name];
  const value = stored === undefined || stored === null ? schemaField.default : stored;
  switch (schemaField.kind) {
    case "boolean":
      return Boolean(value);
    case "array":
      return Array.isArray(value) ? value : [];
    case "json":
      if (value === null || value === undefined || value === "") return "";
      return typeof value === "string" ? value : JSON.stringify(value, null, 2);
    case "select":
      return value === null || value === undefined ? "" : String(value);
    case "password":
      return "";
    default:
      return value === null || value === undefined ? "" : String(value);
  }
}

export function formValuesFor(schema: ConfigSchema, config: Record<string, unknown>): Values {
  const values: Values = {};
  for (const f of schema.fields) values[f.name] = fieldValue(f, config);
  return values;
}

/** The body the server expects for the config fields of the form. */
export function configBody(schema: ConfigSchema, values: Values): Record<string, unknown> {
  const body: Record<string, unknown> = {};
  for (const f of schema.fields) {
    if (f.kind === "password" && (values[f.name] === "" || values[f.name] === null || values[f.name] === undefined)) continue;
    if (values[f.name] !== undefined) body[f.name] = values[f.name];
  }
  return body;
}

export function integrationConfig(integration: Integration | null): Record<string, unknown> {
  if (!integration || typeof integration.config !== "object" || integration.config === null || Array.isArray(integration.config)) {
    return {};
  }
  return integration.config as Record<string, unknown>;
}

/** Starts OAuth in the browser; routes to the manage page when the service uses no sign-in flow. */
export async function connectProvider(provider: string): Promise<{ navigateTo?: string; message?: string }> {
  const reply = await api.get<{ authorization_url: string | null; manage_url?: string; message?: string }>(
    `${integrationsApi}/${encodeURIComponent(provider)}/connect`,
  );
  if (reply.authorization_url) {
    window.location.assign(reply.authorization_url);
    return {};
  }
  return { navigateTo: reply.manage_url, message: reply.message };
}

export function valueText(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}

export function OptionLabel({ children }: { children: React.ReactNode }) {
  return <Data>{children}</Data>;
}

export function projectOptions(projects: { id: number; name: string }[]): Option[] {
  return projects.map((p) => ({ value: String(p.id), label: p.name }));
}

export interface MappingUser {
  id: number;
  username: string;
  name: string;
}

export function isPayrollProvider(provider: string): boolean {
  return provider === "gusto" || provider === "adp";
}

interface MappingAttribute {
  key: string;
  label: string;
  help: string;
}

function mappingAttributes(provider: string): MappingAttribute[] {
  if (provider === "gusto") {
    return [
      { key: "employee_uuid", label: t("Gusto employee ID"), help: t("The employee UUID from Gusto for this person.") },
      { key: "job_uuid", label: t("Gusto job ID"), help: t("The job UUID from Gusto for this person's hours.") },
    ];
  }
  return [
    { key: "associate_oid", label: t("ADP associate ID"), help: t("The associate OID from ADP for this person.") },
    { key: "payroll_file_number", label: t("ADP payroll file number"), help: t("The payroll file number from ADP; leave empty for the default.") },
  ];
}

export function mappingFieldName(userId: number, key: string): string {
  return `employee_mapping_${userId}_${key}`;
}

/** The saved employee_mapping map of an integration config, as a copy. */
export function employeeMapping(config: Record<string, unknown>): Record<string, Record<string, unknown>> {
  const raw = config.employee_mapping;
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  const out: Record<string, Record<string, unknown>> = {};
  for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
    if (value && typeof value === "object" && !Array.isArray(value)) {
      out[key] = { ...(value as Record<string, unknown>) };
    }
  }
  return out;
}

/**
 * Replaces the raw JSON employee_mapping field of a payroll provider with one named text field per
 * person and attribute. Returns the schema to show and the form values for it.
 */
export function prepareConfig(
  schema: ConfigSchema,
  provider: string,
  users: MappingUser[],
  config: Record<string, unknown>,
): { schema: ConfigSchema; values: Values } {
  if (!isPayrollProvider(provider)) {
    return { schema, values: formValuesFor(schema, config) };
  }
  const mappingField = schema.fields.find((f) => f.name === "employee_mapping");
  if (!mappingField) {
    return { schema, values: formValuesFor(schema, config) };
  }
  const mapping = employeeMapping(config);
  const section = mappingField.section || schema.sections[schema.sections.length - 1]?.title || "";
  const attrs = mappingAttributes(provider);
  const generated: ConfigField[] = [];
  const mappingValues: Values = {};
  for (const user of users) {
    const entry = mapping[String(user.id)] ?? {};
    for (const attr of attrs) {
      const name = mappingFieldName(user.id, attr.key);
      generated.push({
        name,
        kind: "text",
        label: t("{name}: {field}", { name: user.name || user.username, field: attr.label }),
        description: attr.help,
        help: "",
        placeholder: null,
        default: null,
        required: false,
        options: [],
        section,
      });
      mappingValues[name] = typeof entry[attr.key] === "string" ? entry[attr.key] : "";
    }
  }
  const restFields = schema.fields.filter((f) => f.name !== "employee_mapping");
  const fields = schema.fields.flatMap((f) => (f.name === "employee_mapping" ? generated : [f]));
  const sections = schema.sections.map((s) => ({
    ...s,
    fields: s.fields.flatMap((name) => (name === "employee_mapping" ? generated.map((f) => f.name) : [name])),
  }));
  return {
    schema: { ...schema, fields, sections },
    values: { ...formValuesFor({ ...schema, fields: restFields }, config), ...mappingValues },
  };
}

/** Puts the named mapping fields of the form back into the employee_mapping object of the config. */
export function applyPayrollMapping(
  body: Record<string, unknown>,
  provider: string,
  users: MappingUser[],
  config: Record<string, unknown>,
): Record<string, unknown> {
  if (!isPayrollProvider(provider)) return body;
  const result: Record<string, unknown> = { ...body };
  const mapping = employeeMapping(config);
  for (const user of users) {
    const entry: Record<string, string> = {};
    for (const attr of mappingAttributes(provider)) {
      const name = mappingFieldName(user.id, attr.key);
      const raw = result[name];
      delete result[name];
      if (typeof raw === "string" && raw.trim() !== "") entry[attr.key] = raw.trim();
    }
    if (Object.keys(entry).length > 0) mapping[String(user.id)] = entry;
    else delete mapping[String(user.id)];
  }
  result.employee_mapping = mapping;
  return result;
}
