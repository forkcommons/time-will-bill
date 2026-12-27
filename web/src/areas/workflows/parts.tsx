// Pieces that the screens of this area share.
import { t, type Option } from "../../kit";
import type { Execution, Rule } from "./types/index.ts";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";

export const WORKFLOWS = "/api/workflows";
export const V1 = "/api/v1/workflows";

export const triggerTypes = (): Option[] => [
  { value: "task_status_change", label: t("Task Status Changes") },
  { value: "task_created", label: t("Task Created") },
  { value: "task_completed", label: t("Task Completed") },
  { value: "time_logged", label: t("Time Logged") },
  { value: "deadline_approaching", label: t("Deadline Approaching") },
  { value: "budget_threshold", label: t("Budget Threshold Reached") },
  { value: "invoice_created", label: t("Invoice Created") },
  { value: "invoice_paid", label: t("Invoice Paid") },
];

export const actionTypes = (): Option[] => [
  { value: "log_time", label: t("Log Time Entry") },
  { value: "send_notification", label: t("Send Notification") },
  { value: "update_status", label: t("Update Status") },
  { value: "assign_task", label: t("Assign Task") },
  { value: "create_task", label: t("Create Task") },
  { value: "update_project", label: t("Update Project") },
  { value: "send_email", label: t("Send Email") },
  { value: "webhook", label: t("Trigger Webhook") },
];

export function triggerLabel(value: string): string | null {
  return triggerTypes().find((o) => o.value === value)?.label ?? null;
}

export function actionLabel(value: string): string | null {
  return actionTypes().find((o) => o.value === value)?.label ?? null;
}

export function toList(value: JsonValue | unknown): JsonValue[] {
  if (Array.isArray(value)) return value;
  if (value === null || value === undefined || value === false || value === "") return [];
  return [value as JsonValue];
}

export function asObjects(value: JsonValue | unknown): Record<string, JsonValue>[] {
  if (!Array.isArray(value)) return [];
  return value.filter(
    (item): item is Record<string, JsonValue> =>
      typeof item === "object" && item !== null && !Array.isArray(item),
  );
}

export function isSingle(value: JsonValue | unknown): value is Record<string, JsonValue> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function pretty(value: unknown): string {
  return JSON.stringify(value ?? null, null, 2);
}

export function valueText(value: JsonValue | undefined): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return JSON.stringify(value);
}

export function conditionText(condition: Record<string, JsonValue>): string {
  const field = valueText(condition.field) || "field";
  const operator = valueText(condition.operator) || "==";
  const value = valueText(condition.value);
  return `${field} ${operator} ${value}`;
}

export function actionSummary(action: Record<string, JsonValue>): string {
  const parts: string[] = [];
  for (const key of ["title", "message", "to", "subject", "entity_type", "status", "name", "url"]) {
    const value = valueText(action[key]);
    if (value) parts.push(value);
  }
  return parts.join(" · ");
}

export function latestByRule(executions: Execution[]): Record<number, Execution> {
  const map: Record<number, Execution> = {};
  for (const run of executions) {
    if (!map[run.rule_id]) map[run.rule_id] = run;
  }
  return map;
}

export function testMessage(raw: string): string | null {
  switch (raw) {
    case "Trigger conditions not met":
      return t("Trigger conditions not met");
    case "Database error during workflow execution":
      return t("Database error during workflow execution");
    case "Workflow executed successfully":
      return t("Workflow executed successfully");
    case "Some actions failed":
      return t("Some actions failed");
    case "Workflow execution failed":
      return t("Workflow execution failed");
    default:
      return null;
  }
}

/** The newest run of a rule for the list badge, if the program gave one. */
export function lastRunOf(rule: Rule, runs: Record<number, Execution>): Execution | undefined {
  return runs[rule.id];
}
