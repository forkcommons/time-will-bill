// The rule editor without JSON or code: conditions are a field, a comparison and a value chosen
// from lists and normal fields; actions are a type and its fields; a plain sentence says what the
// step does; "Try it" checks the draft against example values and changes nothing.
// Old rules saved as JSON open here; fields and values the form cannot show stay as they are and
// are named.
import { useId, useState } from "react";
import { api, Button, Data, Dialog, Grid, Row, Stack, t } from "../../kit";
import { actionTypes } from "./parts.tsx";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";
import type { TryReply } from "./types/index.ts";

type Obj = { [key: string]: JsonValue };

const isObj = (value: JsonValue | undefined): value is Obj => typeof value === "object" && value !== null && !Array.isArray(value);

function scalarText(value: JsonValue | undefined): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return "";
}

function listText(value: JsonValue | undefined): string {
  if (Array.isArray(value)) return value.map((item) => scalarText(item)).filter(Boolean).join(", ");
  return scalarText(value);
}

function truthy(value: JsonValue | undefined): boolean {
  if (value === null || value === undefined || value === false) return false;
  if (typeof value === "string") return /^(true|1|on|yes)$/i.test(value.trim());
  if (typeof value === "number") return value !== 0;
  if (Array.isArray(value)) return value.length > 0;
  return Object.keys(value).length > 0;
}

const NUMERIC_FIELDS = new Set([
  "user_id",
  "task_id",
  "project_id",
  "client_id",
  "entry_id",
  "duration_seconds",
  "invoice_id",
  "budget_consumed_percent",
  "budget_amount",
  "consumed_amount",
]);

function isNumberText(text: string): boolean {
  return /^-?\d+(\.\d+)?$/.test(text.trim());
}

const OPERATORS: { value: string; label: string }[] = [
  { value: "==", label: "is" },
  { value: "!=", label: "is not" },
  { value: ">", label: "is more than" },
  { value: ">=", label: "is at least" },
  { value: "<", label: "is less than" },
  { value: "<=", label: "is at most" },
  { value: "in", label: "is one of" },
  { value: "not_in", label: "is not one of" },
  { value: "contains", label: "contains" },
];

export function operatorLabel(operator: string): string {
  const found = OPERATORS.find((item) => item.value === operator);
  return found ? t(found.label) : t("Saved comparison: {name}", { name: operator });
}

interface ConditionField {
  name: string;
  label: string;
  numeric: boolean;
}

function conditionFields(trigger: string): ConditionField[] {
  const person: ConditionField = { name: "user_id", label: t("Person"), numeric: true };
  const project: ConditionField = { name: "project_id", label: t("Project"), numeric: true };
  switch (trigger) {
    case "task_status_change":
    case "task_completed":
    case "task_created":
    case "deadline_approaching":
      return [
        person,
        { name: "task_id", label: t("Task"), numeric: true },
        project,
        { name: "old_status", label: t("Old status"), numeric: false },
        { name: "new_status", label: t("New status"), numeric: false },
      ];
    case "time_logged":
      return [
        person,
        { name: "entry_id", label: t("Time entry"), numeric: true },
        project,
        { name: "client_id", label: t("Client"), numeric: true },
        { name: "task_id", label: t("Task"), numeric: true },
        { name: "duration_seconds", label: t("Duration in seconds"), numeric: true },
      ];
    case "budget_threshold":
      return [
        person,
        project,
        { name: "type", label: t("Alert type"), numeric: false },
        { name: "budget_consumed_percent", label: t("Budget used in percent"), numeric: true },
        { name: "budget_amount", label: t("Budget amount"), numeric: true },
        { name: "consumed_amount", label: t("Amount used"), numeric: true },
      ];
    case "invoice_created":
    case "invoice_paid":
      return [
        person,
        { name: "invoice_id", label: t("Invoice"), numeric: true },
        project,
        { name: "client_id", label: t("Client"), numeric: true },
      ];
    default:
      return [];
  }
}

export function triggerPhrase(trigger: string): string {
  switch (trigger) {
    case "task_status_change":
      return t("a task changes its status");
    case "task_created":
      return t("a task is created");
    case "task_completed":
      return t("a task is completed");
    case "time_logged":
      return t("time is logged");
    case "deadline_approaching":
      return t("a task deadline is near");
    case "budget_threshold":
      return t("a project reaches its budget limit");
    case "invoice_created":
      return t("an invoice is created");
    case "invoice_paid":
      return t("an invoice is paid");
    default:
      return t("the chosen trigger happens");
  }
}

interface Token {
  token: string;
  label: string;
}

function triggerTokens(trigger: string): Token[] {
  const person: Token = { token: "{{user_id}}", label: t("Person") };
  const project: Token = { token: "{{project_id}}", label: t("Project") };
  switch (trigger) {
    case "task_status_change":
    case "task_completed":
    case "task_created":
    case "deadline_approaching":
      return [
        person,
        { token: "{{task_id}}", label: t("Task") },
        { token: "{{task.name}}", label: t("Task name") },
        project,
        { token: "{{old_status}}", label: t("Old status") },
        { token: "{{new_status}}", label: t("New status") },
      ];
    case "time_logged":
      return [
        person,
        { token: "{{entry_id}}", label: t("Time entry") },
        project,
        { token: "{{client_id}}", label: t("Client") },
        { token: "{{task_id}}", label: t("Task") },
        { token: "{{duration_seconds}}", label: t("Duration in seconds") },
      ];
    case "budget_threshold":
      return [
        person,
        project,
        { token: "{{type}}", label: t("Alert type") },
        { token: "{{budget_consumed_percent}}", label: t("Budget used in percent") },
        { token: "{{budget_amount}}", label: t("Budget amount") },
        { token: "{{consumed_amount}}", label: t("Amount used") },
      ];
    case "invoice_created":
    case "invoice_paid":
      return [
        person,
        { token: "{{invoice_id}}", label: t("Invoice") },
        { token: "{{invoice.invoice_number}}", label: t("Invoice number") },
        { token: "{{invoice.total_amount}}", label: t("Invoice amount") },
        project,
        { token: "{{client_id}}", label: t("Client") },
      ];
    default:
      return [person, project];
  }
}

function tokenPlain(token: string): string {
  const known: Record<string, string> = {
    "user_id": t("Person"),
    "task_id": t("Task"),
    "task.name": t("Task name"),
    "project_id": t("Project"),
    "client_id": t("Client"),
    "entry_id": t("Time entry"),
    "duration_seconds": t("Duration in seconds"),
    "old_status": t("Old status"),
    "new_status": t("New status"),
    "invoice_id": t("Invoice"),
    "invoice.invoice_number": t("Invoice number"),
    "invoice.total_amount": t("Invoice amount"),
    "budget_consumed_percent": t("Budget used in percent"),
    "budget_amount": t("Budget amount"),
    "consumed_amount": t("Amount used"),
    "type": t("Alert type"),
  };
  return known[token] ?? token;
}

/** Raw text with trigger values written in plain words for the sentence. */
function plainText(value: string): string {
  return value.replace(/\{\{\s*([\w.]+)\s*\}\}/g, (_, name: string) => tokenPlain(name));
}

function valuePlain(value: JsonValue | undefined): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "object") return t("the saved value");
  return plainText(String(value));
}

export function conditionPlain(condition: Obj, trigger: string): string {
  const field = typeof condition.field === "string" ? condition.field : "";
  const operator = typeof condition.operator === "string" ? condition.operator : "";
  const fieldDef = conditionFields(trigger).find((item) => item.name === field);
  const fieldLabel = fieldDef ? fieldDef.label : field ? field : t("Field");
  return t("{field} {comparison} {value}", {
    field: fieldLabel,
    comparison: operatorLabel(operator || "=="),
    value: valuePlain(condition.value),
  });
}

export function actionPlain(action: Obj, _trigger: string): string {
  const kind = typeof action.type === "string" ? action.type : "";
  const value = (key: string) => valuePlain(action[key]);
  switch (kind) {
    case "log_time": {
      let text = t("log {duration} hours on project {project}", {
        duration: value("duration") || "0",
        project: value("project_id") || "—",
      });
      if (action.task_id !== undefined && action.task_id !== null && value("task_id")) {
        text = t("{base} on task {task}", { base: text, task: value("task_id") });
      }
      if (value("notes")) text = t("{base} with the note \"{notes}\"", { base: text, notes: value("notes") });
      if (!truthy(action.billable) && action.billable !== undefined && action.billable !== null) {
        text = t("{base} as not billable", { base: text });
      }
      return text;
    }
    case "send_notification":
      return value("title") || value("message")
        ? t("send a notification \"{title}\": {message}", { title: value("title") || t("Workflow notification"), message: value("message") })
        : t("send a notification");
    case "update_status":
      return t("change the status of {entity} {id} to {status}", {
        entity: typeof action.entity_type === "string" && action.entity_type === "project" ? t("project") : t("task"),
        id: value("entity_id") || "—",
        status: value("status") || "—",
      });
    case "assign_task":
      return t("assign task {task} to person {user}", { task: value("task_id") || "—", user: value("user_id") || "—" });
    case "create_task":
      return t("create the task \"{name}\" in project {project}", { name: value("name") || "—", project: value("project_id") || "—" });
    case "update_project": {
      const updates = isObj(action.updates) ? action.updates : {};
      const names = Object.keys(updates).map((key) => updateFieldLabel(key));
      return names.length > 0
        ? t("change the project {project}: {changes}", { project: value("project_id") || "—", changes: names.join(", ") })
        : t("change the project {project}", { project: value("project_id") || "—" });
    }
    case "send_email":
      return t("send an email to {to} with the subject \"{subject}\"", {
        to: value("to") || "—",
        subject: value("subject") || t("Workflow notification"),
      });
    case "webhook":
      return t("call the web address {url}", { url: value("url") || "—" });
    default:
      return kind ? t("run the saved action {type}", { type: kind }) : "";
  }
}

export function ruleSentence(trigger: string, conditions: JsonValue[], actions: JsonValue[]): string {
  if (!trigger) return t("Choose a trigger to see what this step will do.");
  const conditionTexts = conditions.filter(isObj).map((condition) => conditionPlain(condition, trigger)).filter(Boolean);
  const actionTexts = actions.filter(isObj).map((action) => actionPlain(action, trigger)).filter(Boolean);
  const when = triggerPhrase(trigger);
  const withConditions = conditionTexts.length > 0 ? t("{base} and {conditions}", { base: when, conditions: conditionTexts.join(` ${t("and")} `) }) : when;
  if (actionTexts.length === 0) return t("When {trigger}, nothing happens yet. Add an action.", { trigger: withConditions });
  return t("When {trigger}, then {actions}.", { trigger: withConditions, actions: actionTexts.join(` ${t("and")} `) });
}

interface ActionFieldDef {
  path: string;
  label: string;
  kind: "text" | "textarea" | "choice" | "switch" | "trinary" | "object";
  options?: { value: string; label: string }[];
  placeholder?: string;
  help?: string;
  required?: boolean;
  defaultOn?: boolean;
}

const UPDATE_FIELDS: ActionFieldDef[] = [
  { path: "updates.name", label: t("Name"), kind: "text" },
  { path: "updates.description", label: t("Description"), kind: "textarea" },
  {
    path: "updates.status",
    label: t("Status"),
    kind: "choice",
    options: [
      { value: "active", label: t("Active") },
      { value: "inactive", label: t("Inactive") },
      { value: "archived", label: t("Archived") },
    ],
  },
  {
    path: "updates.billing_type",
    label: t("Billing type"),
    kind: "choice",
    options: [
      { value: "hourly", label: t("Hourly") },
      { value: "fixed", label: t("Fixed price") },
      { value: "nonbillable", label: t("Not billable") },
    ],
  },
  { path: "updates.billable", label: t("Billable"), kind: "trinary" },
  { path: "updates.is_fixed_fee", label: t("Fixed price project"), kind: "trinary" },
  { path: "updates.hourly_rate", label: t("Hourly rate"), kind: "text" },
  { path: "updates.billing_ref", label: t("Billing reference"), kind: "text" },
  { path: "updates.code", label: t("Code"), kind: "text" },
  { path: "updates.estimated_hours", label: t("Estimated hours"), kind: "text" },
  { path: "updates.budget_amount", label: t("Budget amount"), kind: "text" },
  { path: "updates.budget_threshold_percent", label: t("Budget alert threshold in percent"), kind: "text" },
  { path: "updates.color", label: t("Colour"), kind: "text" },
  { path: "updates.client_id", label: t("Client"), kind: "text" },
  { path: "updates.quote_id", label: t("Quote"), kind: "text" },
];

function updateFieldLabel(key: string): string {
  const found = UPDATE_FIELDS.find((item) => item.path === `updates.${key}`);
  return found ? found.label : key;
}

const TASK_STATUS_OPTIONS = [
  { value: "todo", label: t("To do") },
  { value: "in_progress", label: t("In progress") },
  { value: "review", label: t("Review") },
  { value: "done", label: t("Done") },
  { value: "cancelled", label: t("Cancelled") },
];

const PRIORITY_OPTIONS = [
  { value: "low", label: t("Low") },
  { value: "medium", label: t("Medium") },
  { value: "high", label: t("High") },
  { value: "urgent", label: t("Urgent") },
];

function actionFields(kind: string): ActionFieldDef[] {
  switch (kind) {
    case "log_time":
      return [
        { path: "project_id", label: t("Project"), kind: "text", required: true, placeholder: t("Number or value from the trigger") },
        { path: "task_id", label: t("Task"), kind: "text" },
        { path: "duration", label: t("Hours"), kind: "text", placeholder: t("For example, 1.5") },
        { path: "notes", label: t("Notes"), kind: "textarea" },
        { path: "billable", label: t("Billable"), kind: "switch", defaultOn: true },
      ];
    case "send_notification":
      return [
        { path: "title", label: t("Title"), kind: "text" },
        { path: "message", label: t("Message"), kind: "textarea" },
        { path: "user_id", label: t("Person"), kind: "text", help: t("Leave empty for the person who did the action.") },
        {
          path: "notification_type",
          label: t("Notice type"),
          kind: "choice",
          options: [
            { value: "info", label: t("Information") },
            { value: "success", label: t("Success") },
            { value: "warning", label: t("Warning") },
            { value: "error", label: t("Error") },
          ],
        },
        {
          path: "priority",
          label: t("Priority"),
          kind: "choice",
          options: [
            { value: "low", label: t("Low") },
            { value: "normal", label: t("Normal") },
            { value: "high", label: t("High") },
          ],
        },
      ];
    case "update_status":
      return [
        {
          path: "entity_type",
          label: t("What changes"),
          kind: "choice",
          required: true,
          options: [
            { value: "task", label: t("A task") },
            { value: "project", label: t("A project") },
          ],
        },
        { path: "entity_id", label: t("Number of the task or project"), kind: "text", required: true },
        { path: "status", label: t("New status"), kind: "text", required: true },
      ];
    case "assign_task":
      return [
        { path: "task_id", label: t("Task"), kind: "text", required: true },
        { path: "user_id", label: t("Person"), kind: "text", required: true },
      ];
    case "create_task":
      return [
        { path: "project_id", label: t("Project"), kind: "text", required: true },
        { path: "name", label: t("Task name"), kind: "text", required: true },
        { path: "description", label: t("Description"), kind: "textarea" },
        { path: "status", label: t("Status"), kind: "choice", options: TASK_STATUS_OPTIONS },
        { path: "priority", label: t("Priority"), kind: "choice", options: PRIORITY_OPTIONS },
      ];
    case "update_project":
      return [{ path: "project_id", label: t("Project"), kind: "text", required: true }, ...UPDATE_FIELDS];
    case "send_email":
      return [
        { path: "to", label: t("To"), kind: "text", required: true, placeholder: t("E-mail address or value from the trigger") },
        { path: "subject", label: t("Subject"), kind: "text" },
        { path: "template", label: t("Template name"), kind: "text" },
        { path: "data", label: t("Details in the mail"), kind: "object" },
      ];
    case "webhook":
      return [
        { path: "url", label: t("Web address"), kind: "text", required: true, placeholder: "https://" },
        {
          path: "method",
          label: t("Method"),
          kind: "choice",
          options: [
            { value: "POST", label: "POST" },
            { value: "GET", label: "GET" },
            { value: "PUT", label: "PUT" },
            { value: "PATCH", label: "PATCH" },
            { value: "DELETE", label: "DELETE" },
          ],
        },
        { path: "payload", label: t("Data to send"), kind: "object" },
      ];
    default:
      return [];
  }
}

function shownKeys(kind: string): Set<string> {
  const keys = new Set<string>();
  for (const field of actionFields(kind)) keys.add(field.path.split(".")[0]!);
  return keys;
}

// ---------------------------------------------------------------------------------------------
// Small editors
// ---------------------------------------------------------------------------------------------

function TriggerValueInsert({ trigger, onInsert }: { trigger: string; onInsert: (token: string) => void }) {
  const tokens = triggerTokens(trigger);
  if (tokens.length === 0) return null;
  return (
    <select
      aria-label={t("Insert a value from the trigger")}
      value=""
      onChange={(event) => {
        if (event.target.value) onInsert(event.target.value);
      }}
    >
      <option value="">{t("Insert a value from the trigger")}</option>
      {tokens.map((item) => (
        <option key={item.token} value={item.token}>
          {item.label}
        </option>
      ))}
    </select>
  );
}

function KeyValueEditor({ label, value, onChange }: { label: string; value: JsonValue | undefined; onChange: (next: Obj) => void }) {
  const initial = isObj(value) ? value : {};
  const [rows, setRows] = useState<{ key: string; value: string }[]>(() =>
    Object.entries(initial)
      .filter(([, item]) => item === null || typeof item !== "object")
      .map(([key, item]) => ({ key, value: scalarText(item) })),
  );
  const [kept] = useState<Obj>(() => {
    const out: Obj = {};
    for (const [key, item] of Object.entries(initial)) {
      if (item !== null && typeof item === "object") out[key] = item;
    }
    return out;
  });
  const emit = (nextRows: { key: string; value: string }[], nextKept: Obj = kept) => {
    setRows(nextRows);
    const out: Obj = { ...nextKept };
    for (const row of nextRows) if (row.key.trim()) out[row.key.trim()] = row.value;
    onChange(out);
  };
  const keptKeys = Object.keys(kept);
  return (
    <div className="field">
      <span className="label">{label}</span>
      <Stack gap="small">
        {rows.map((row, index) => (
          <Row key={index}>
            <input
              type="text"
              aria-label={t("Field name")}
              placeholder={t("Field name")}
              value={row.key}
              onChange={(event) => emit(rows.map((item, i) => (i === index ? { ...item, key: event.target.value } : item)))}
            />
            <input
              type="text"
              aria-label={t("Value")}
              placeholder={t("Value")}
              value={row.value}
              onChange={(event) => emit(rows.map((item, i) => (i === index ? { ...item, value: event.target.value } : item)))}
            />
            <Button small onClick={() => emit(rows.filter((_, i) => i !== index))}>{t("Remove")}</Button>
          </Row>
        ))}
        <div>
          <Button small onClick={() => setRows((old) => [...old, { key: "", value: "" }])}>{t("Add a value")}</Button>
        </div>
        {keptKeys.length > 0 && <p className="help">{t("Kept as saved: {keys}", { keys: keptKeys.join(", ") })}</p>}
      </Stack>
    </div>
  );
}

function fieldValue(action: Obj, field: ActionFieldDef): JsonValue | undefined {
  if (field.path.startsWith("updates.")) {
    const updates = isObj(action.updates) ? action.updates : {};
    return updates[field.path.slice("updates.".length)];
  }
  return action[field.path];
}

function setFieldValue(action: Obj, field: ActionFieldDef, value: JsonValue | undefined): Obj {
  if (field.path.startsWith("updates.")) {
    const key = field.path.slice("updates.".length);
    const updates: Obj = isObj(action.updates) ? { ...action.updates } : {};
    if (value === undefined) delete updates[key];
    else updates[key] = value;
    return { ...action, updates };
  }
  const next: Obj = { ...action };
  if (value === undefined) delete next[field.path];
  else next[field.path] = value;
  return next;
}

export function ActionEditor({
  action,
  trigger,
  onChange,
  onRemove,
}: {
  action: JsonValue;
  trigger: string;
  onChange: (next: JsonValue) => void;
  onRemove?: () => void;
}) {
  const base = useId();
  const save = (next: JsonValue) => onChange(next);
  if (!isObj(action)) {
    return (
      <div className="rule-card">
        <Row between>
          <span>{t("Saved entry is kept as it is.")}</span>
          {onRemove && <Button small onClick={onRemove}>{t("Remove")}</Button>}
        </Row>
      </div>
    );
  }
  const kind = typeof action.type === "string" ? action.type : "";
  const known = actionTypes().some((item) => item.value === kind);
  if (!known) {
    return (
      <div className="rule-card">
        <Row between>
          <strong>{t("Saved action")}</strong>
          {onRemove && <Button small onClick={onRemove}>{t("Remove")}</Button>}
        </Row>
        <p className="muted">
          {kind ? <Data>{kind}</Data> : null} {t("is kept as it was saved.")}
        </p>
      </div>
    );
  }
  const fields = actionFields(kind);
  const shown = shownKeys(kind);
  const extra = Object.keys(action).filter((key) => key !== "type" && !shown.has(key));
  const updates = isObj(action.updates) ? action.updates : {};
  const updateExtras = kind === "update_project" ? Object.keys(updates).filter((key) => !UPDATE_FIELDS.some((field) => field.path === `updates.${key}`)) : [];
  return (
    <div className="rule-card">
      <Row between>
        <strong>{actionTypes().find((item) => item.value === kind)?.label ?? <Data>{kind}</Data>}</strong>
        {onRemove && <Button small onClick={onRemove}>{t("Remove")}</Button>}
      </Row>
      <Grid min={13}>
        {fields.map((field) => {
          const raw = fieldValue(action, field);
          const id = `${base}-${field.path}`;
          const complex = field.kind !== "object" && raw !== null && raw !== undefined && typeof raw === "object";
          if (field.kind === "object") {
            return (
              <KeyValueEditor
                key={field.path}
                label={field.label}
                value={raw}
                onChange={(next) => save(setFieldValue(action, field, next))}
              />
            );
          }
          if (field.kind === "switch") {
            const checked = raw === undefined || raw === null ? Boolean(field.defaultOn) : truthy(raw);
            return (
              <label key={field.path} className="check">
                <input
                  type="checkbox"
                  checked={checked}
                  onChange={(event) => save(setFieldValue(action, field, event.target.checked))}
                />
                <span>{field.label}</span>
              </label>
            );
          }
          if (field.kind === "trinary") {
            const current = raw === undefined || raw === null ? "" : raw === true || raw === "true" ? "true" : "false";
            return (
              <div key={field.path} className="field">
                <label htmlFor={id}>{field.label}</label>
                <select
                  id={id}
                  value={current}
                  onChange={(event) => {
                    const picked = event.target.value;
                    save(setFieldValue(action, field, picked === "" ? undefined : picked === "true"));
                  }}
                >
                  <option value="">{t("Leave unchanged")}</option>
                  <option value="true">{t("Yes")}</option>
                  <option value="false">{t("No")}</option>
                </select>
              </div>
            );
          }
          if (field.kind === "choice") {
            const current = scalarText(raw);
            const options = [...(field.options ?? [])];
            if (current && !options.some((option) => option.value === current)) {
              options.push({ value: current, label: t("Saved value: {name}", { name: current }) });
            }
            if (!field.required) options.unshift({ value: "", label: t("Leave unchanged") });
            else if (!current) options.unshift({ value: "", label: t("Choose…") });
            return (
              <div key={field.path} className="field">
                <label htmlFor={id}>{field.label}{field.required ? " *" : ""}</label>
                <select
                  id={id}
                  value={current}
                  onChange={(event) => save(setFieldValue(action, field, event.target.value === "" ? undefined : event.target.value))}
                >
                  {options.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </select>
              </div>
            );
          }
          const text = complex ? "" : scalarText(raw);
          return (
            <div key={field.path} className="field">
              <label htmlFor={id}>{field.label}{field.required ? " *" : ""}</label>
              {complex ? (
                <p className="help">
                  <Data>{field.label}</Data>: {t("saved value kept as it is")}
                </p>
              ) : field.kind === "textarea" ? (
                <textarea
                  id={id}
                  data-raw=""
                  rows={2}
                  value={text}
                  placeholder={field.placeholder}
                  onChange={(event) => save(setFieldValue(action, field, event.target.value === "" && !field.required ? undefined : event.target.value))}
                />
              ) : (
                <input
                  id={id}
                  type="text"
                  value={text}
                  placeholder={field.placeholder}
                  onChange={(event) => save(setFieldValue(action, field, event.target.value === "" && !field.required ? undefined : event.target.value))}
                />
              )}
              {!complex && (field.kind === "text" || field.kind === "textarea") && (
                <TriggerValueInsert
                  trigger={trigger}
                  onInsert={(token) => save(setFieldValue(action, field, `${text}${token}`))}
                />
              )}
              {field.help && <p className="help">{field.help}</p>}
            </div>
          );
        })}
      </Grid>
      {(extra.length > 0 || updateExtras.length > 0) && (
        <p className="help">{t("Kept as saved: {keys}", { keys: [...extra, ...updateExtras].join(", ") })}</p>
      )}
    </div>
  );
}

export function ConditionRowEditor({
  condition,
  trigger,
  onChange,
  onRemove,
}: {
  condition: JsonValue;
  trigger: string;
  onChange: (next: JsonValue) => void;
  onRemove?: () => void;
}) {
  const base = useId();
  if (!isObj(condition)) {
    return (
      <div className="rule-card">
        <Row between>
          <span>{t("Saved entry is kept as it is.")}</span>
          {onRemove && <Button small onClick={onRemove}>{t("Remove")}</Button>}
        </Row>
      </div>
    );
  }
  const field = typeof condition.field === "string" ? condition.field : "";
  const operator = typeof condition.operator === "string" ? condition.operator : "==";
  const rawValue = condition.value;
  const listed = operator === "in" || operator === "not_in";
  const complex = rawValue !== null && rawValue !== undefined && typeof rawValue === "object" && !listed;
  const valueText = complex ? "" : listed ? listText(rawValue) : scalarText(rawValue);
  const fields = conditionFields(trigger);
  const currentField = fields.find((item) => item.name === field);
  const numeric = currentField?.numeric ?? NUMERIC_FIELDS.has(field);
  const extraKeys = Object.keys(condition).filter((key) => !["field", "operator", "value"].includes(key));
  const options = [...fields.map((item) => ({ value: item.name, label: item.label }))];
  if (!field) options.unshift({ value: "", label: t("Choose a field") });
  if (field && !fields.some((item) => item.name === field)) {
    options.unshift({ value: field, label: t("Saved field: {name}", { name: field }) });
  }
  const operators = OPERATORS.map((item) => ({ value: item.value, label: t(item.label) }));
  if (!OPERATORS.some((item) => item.value === operator)) {
    operators.push({ value: operator, label: t("Saved comparison: {name}", { name: operator }) });
  }
  const update = (next: Obj) => onChange(next);
  const changeOperator = (nextOperator: string) => {
    let nextValue = rawValue;
    if (nextOperator === "in" || nextOperator === "not_in") {
      if (!Array.isArray(nextValue)) nextValue = [rawValue === null || rawValue === undefined ? "" : rawValue];
    } else if (Array.isArray(nextValue)) {
      nextValue = nextValue.map((item) => scalarText(item)).join(", ");
    }
    update({ ...condition, operator: nextOperator, value: nextValue });
  };
  const changeValue = (text: string) => {
    let nextValue: JsonValue = text;
    if (listed) {
      const parts = text.split(",").map((part) => part.trim()).filter(Boolean);
      nextValue = parts.map((part) => (numeric && isNumberText(part) ? Number(part) : part));
    } else if (numeric && isNumberText(text)) {
      nextValue = Number(text.trim());
    }
    update({ ...condition, value: nextValue });
  };
  return (
    <div className="rule-card">
      <Grid min={11}>
        <div className="field">
          <label htmlFor={`${base}-field`}>{t("Field")}</label>
          <select id={`${base}-field`} aria-label={t("Field")} value={field} onChange={(event) => update({ ...condition, field: event.target.value })}>
            {options.length === 0 && <option value="">{t("Choose a trigger first")}</option>}
            {options.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor={`${base}-comparison`}>{t("Comparison")}</label>
          <select id={`${base}-comparison`} aria-label={t("Comparison")} value={operator} onChange={(event) => changeOperator(event.target.value)}>
            {operators.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor={`${base}-value`}>{t("Value")}</label>
          {complex ? (
            <p className="help">{t("Saved value kept as it is")}</p>
          ) : (
            <input
              id={`${base}-value`}
              type="text"
              aria-label={t("Value")}
              value={valueText}
              placeholder={listed ? t("Separate values with commas") : t("Value")}
              onChange={(event) => changeValue(event.target.value)}
            />
          )}
          {listed && <p className="help">{t("Separate values with commas")}</p>}
        </div>
      </Grid>
      {extraKeys.length > 0 && <p className="help">{t("Kept as saved: {keys}", { keys: extraKeys.join(", ") })}</p>}
      {onRemove && (
        <div>
          <Button small onClick={onRemove}>{t("Remove")}</Button>
        </div>
      )}
    </div>
  );
}

function TryPanel({ trigger, conditions, actions }: { trigger: string; conditions: JsonValue[]; actions: JsonValue[] }) {
  const [open, setOpen] = useState(false);
  const [values, setValues] = useState<Record<string, string>>({});
  const [reply, setReply] = useState<TryReply | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const fields = conditionFields(trigger);
  const extra = conditions
    .filter(isObj)
    .map((condition) => (typeof condition.field === "string" ? condition.field : ""))
    .filter((name) => name && !fields.some((item) => item.name === name));
  const allFields: ConditionField[] = [...fields, ...extra.map((name) => ({ name, label: t("Saved field: {name}", { name }), numeric: NUMERIC_FIELDS.has(name) }))];
  const openPanel = () => {
    const start: Record<string, string> = {};
    for (const field of allFields) {
      const match = conditions.filter(isObj).find((condition) => condition.field === field.name);
      start[field.name] = match ? (Array.isArray(match.value) ? listText(match.value) : scalarText(match.value)) : "";
    }
    setValues(start);
    setReply(null);
    setError(null);
    setOpen(true);
  };
  const run = async () => {
    setBusy(true);
    setError(null);
    setReply(null);
    const data: Obj = {};
    for (const field of allFields) {
      const text = (values[field.name] ?? "").trim();
      if (!text) continue;
      data[field.name] = field.numeric && isNumberText(text) ? Number(text) : text;
    }
    try {
      const result = await api.post<TryReply>("/api/v1/workflows/try", {
        trigger_type: trigger,
        trigger_conditions: conditions,
        actions,
        data,
      });
      setReply(result);
    } catch (problem) {
      setError(problem);
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <Button small onClick={openPanel} disabled={!trigger}>
        {t("Try it")}
      </Button>
      <Dialog open={open} title={t("Try it")} onClose={() => setOpen(false)} wide>
        <Stack gap="small">
          <p>{t("Give example values for the trigger. The step is only checked; nothing is changed.")}</p>
          <Grid min={12}>
            {allFields.map((field) => (
              <div key={field.name} className="field">
                <label htmlFor={`try-${field.name}`}>{field.label}</label>
                <input
                  id={`try-${field.name}`}
                  type="text"
                  value={values[field.name] ?? ""}
                  onChange={(event) => setValues((old) => ({ ...old, [field.name]: event.target.value }))}
                />
              </div>
            ))}
          </Grid>
          <Row>
            <Button variant="primary" disabled={busy} onClick={() => void run()}>
              {busy ? t("Checking…") : t("Try it")}
            </Button>
            <Button onClick={() => setOpen(false)}>{t("Done")}</Button>
          </Row>
          {error ? (
            <p className="error-text" role="alert">
              {t("The try could not run. Please check the entries.")}
            </p>
          ) : null}
          {reply && (
            <div role="status">
              {!reply.ok ? (
                <p className="error-text">
                  <Data>{reply.error ?? t("The try could not run. Please check the entries.")}</Data>
                </p>
              ) : reply.matched ? (
                <Stack gap="small">
                  <p>{t("These conditions match. These actions would run:")}</p>
                  <ul className="help-list">
                    {actions.filter(isObj).map((action, index) => (
                      <li key={index}>{actionPlain(action, trigger)}</li>
                    ))}
                  </ul>
                  <p className="muted">{t("Nothing was changed by this try.")}</p>
                </Stack>
              ) : (
                <p>{t("These conditions do not match. The step would do nothing.")}</p>
              )}
            </div>
          )}
        </Stack>
      </Dialog>
    </>
  );
}

function problems(trigger: string, conditions: JsonValue[], actions: JsonValue[]): string[] {
  const list: string[] = [];
  if (!trigger) list.push(t("Choose a trigger before saving."));
  conditions.forEach((condition, index) => {
    if (!isObj(condition)) return;
    if (typeof condition.field !== "string" || !condition.field.trim()) {
      list.push(t("Condition {number}: choose a field.", { number: index + 1 }));
    }
    if (typeof condition.operator !== "string" || !condition.operator.trim()) {
      list.push(t("Condition {number}: choose a comparison.", { number: index + 1 }));
    }
  });
  actions.forEach((action, index) => {
    if (!isObj(action)) return;
    const kind = typeof action.type === "string" ? action.type : "";
    for (const field of actionFields(kind)) {
      if (!field.required) continue;
      const value = fieldValue(action, field);
      if (value === null || value === undefined || scalarText(value).trim() === "") {
        list.push(t("Action {number}: fill in {field}.", { number: index + 1, field: field.label }));
      }
    }
  });
  return list;
}

/** The "Try it" button with its short note, for screens that show their own rule editors. */
export function RuleTry({ trigger, conditions, actions }: { trigger: string; conditions: JsonValue[]; actions: JsonValue[] }) {
  return (
    <Row>
      <TryPanel trigger={trigger} conditions={conditions} actions={actions} />
      <span className="muted">{t("Checks the step with example values. It changes nothing.")}</span>
    </Row>
  );
}

/** Checks a draft rule before it is saved. Returns the texts for the screen. */
export function ruleProblems(trigger: string, conditions: JsonValue[], actions: JsonValue[]): string[] {
  return problems(trigger, conditions, actions);
}

/** The editable conditions, actions, plain sentence and Try it button of a rule. */
export function RuleBody({
  trigger,
  conditions,
  actions,
  onConditions,
  onActions,
}: {
  trigger: string;
  conditions: JsonValue[];
  actions: JsonValue[];
  onConditions: (next: JsonValue[]) => void;
  onActions: (next: JsonValue[]) => void;
}) {
  const sentence = ruleSentence(trigger, conditions, actions);
  return (
    <div
      className="rule-body stack large"
      onKeyDown={(event) => {
        if (event.key === "Enter" && (event.target as HTMLElement).tagName === "INPUT") event.preventDefault();
      }}
    >
      <Stack gap="large">
      <div className="rule-sentence" aria-live="polite">
        <strong>{t("What this step will do")}</strong>
        <p>{sentence}</p>
      </div>
      <div className="field">
        <div className="row between">
          <h3>{t("Conditions")}</h3>
          <Button
            small
            onClick={() => {
              const first = conditionFields(trigger)[0]?.name ?? "";
              onConditions([...conditions, { field: first, operator: "==", value: "" }]);
            }}
          >
            {t("Add Condition")}
          </Button>
        </div>
        {conditions.length === 0 && <p className="muted">{t("Runs on every matching trigger")}</p>}
        <Stack gap="small">
          {conditions.map((condition, index) => (
            <ConditionRowEditor
              key={index}
              condition={condition}
              trigger={trigger}
              onChange={(next) => onConditions(conditions.map((item, i) => (i === index ? next : item)))}
              onRemove={() => onConditions(conditions.filter((_, i) => i !== index))}
            />
          ))}
        </Stack>
      </div>
      <div className="field">
        <div className="row between">
          <h3>{t("Actions")}</h3>
          <select
            aria-label={t("Add an action")}
            value=""
            onChange={(event) => {
              if (!event.target.value) return;
              onActions([...actions, { type: event.target.value }]);
            }}
          >
            <option value="">{t("Add an action")}</option>
            {actionTypes().map((item) => (
              <option key={item.value} value={item.value}>
                {item.label}
              </option>
            ))}
          </select>
        </div>
        {actions.length === 0 && <p className="muted">{t("No actions")}</p>}
        <Stack gap="small">
          {actions.map((action, index) => (
            <ActionEditor
              key={index}
              action={action}
              trigger={trigger}
              onChange={(next) => onActions(actions.map((item, i) => (i === index ? next : item)))}
              onRemove={() => onActions(actions.filter((_, i) => i !== index))}
            />
          ))}
        </Stack>
      </div>
      <RuleTry trigger={trigger} conditions={conditions} actions={actions} />
      </Stack>
    </div>
  );
}

