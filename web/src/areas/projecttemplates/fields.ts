import { t, type Field, type Values } from "../../kit";
import { billingTypes, priorityOptions, tasksFromValues, templateConfig } from "./parts.tsx";
import type { Template } from "./types/index.ts";

export interface TaskRow {
  name: string;
  priority: string;
  hours: string;
}

export function rowsFromTemplate(template?: Template): TaskRow[] {
  if (!template || !template.tasks.length) return [{ name: "", priority: "medium", hours: "" }];
  return template.tasks.map((task) => ({
    name: task.name,
    priority: task.priority,
    hours: task.estimated_hours === null ? "" : String(task.estimated_hours),
  }));
}

export function rowsFromValues(values: Values, count: number): TaskRow[] {
  const rows: TaskRow[] = [];
  for (let i = 0; i < count; i++) {
    rows.push({
      name: String(values[`task_${i}_name`] ?? ""),
      priority: String(values[`task_${i}_priority`] ?? "medium"),
      hours: String(values[`task_${i}_hours`] ?? ""),
    });
  }
  return rows;
}

export function templateBaseValues(template?: Template): Values {
  if (!template) {
    return { billing_type: "hourly", budget_threshold_percent: 80, is_public: false, tags: [] };
  }
  const c = templateConfig(template);
  return {
    name: template.name,
    description: template.description ?? "",
    category: template.category ?? "",
    tags: template.tags,
    is_public: template.is_public,
    billing_type: c.billing_type,
    hourly_rate: c.hourly_rate,
    estimated_hours: c.estimated_hours,
    budget_amount: c.budget_amount,
    budget_threshold_percent: c.budget_threshold_percent,
    billing_ref: c.billing_ref ?? "",
    code: c.code ?? "",
  };
}

export function valuesWithRows(base: Values, rows: TaskRow[]): Values {
  const values: Values = { ...base };
  for (const key of Object.keys(values)) if (key.startsWith("task_")) delete values[key];
  rows.forEach((row, i) => {
    values[`task_${i}_name`] = row.name;
    values[`task_${i}_priority`] = row.priority;
    values[`task_${i}_hours`] = row.hours;
  });
  return values;
}

export function templateFields(count: number): Field[] {
  const fields: Field[] = [
    { name: "name", label: t("Template Name"), type: "text", required: true, maxLength: 200, placeholder: t("e.g. Web Development Project") },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Describe what this template is used for") },
    { name: "category", label: t("Category"), type: "text", placeholder: t("e.g. Web Development, Marketing") },
    { name: "tags", label: t("Tags"), type: "tags" },
    { name: "is_public", label: t("Make this template public (visible to all users)"), type: "switch" },
    { name: "billing_type", label: t("How do you bill this project?"), type: "choice", required: true, options: billingTypes() },
    { name: "hourly_rate", label: t("Default Hourly Rate"), type: "money", showIf: (v) => v.billing_type !== "nonbillable" },
    { name: "estimated_hours", label: t("Estimated Hours"), type: "hours" },
    { name: "budget_amount", label: t("Budget Amount"), type: "money" },
    { name: "budget_threshold_percent", label: t("Alert Threshold (%)"), type: "number" },
    { name: "billing_ref", label: t("Billing Reference"), type: "text", maxLength: 100 },
    { name: "code", label: t("Project Code"), type: "text", maxLength: 20 },
  ];
  for (let i = 0; i < count; i++) {
    fields.push(
      { name: `task_${i}_name`, label: t("Task Name"), type: "text", maxLength: 200 },
      { name: `task_${i}_priority`, label: t("Priority"), type: "choice", options: priorityOptions() },
      { name: `task_${i}_hours`, label: t("Estimated Hours"), type: "hours" },
    );
  }
  return fields;
}

export function templateBody(values: Values, count: number): Record<string, unknown> {
  const body: Record<string, unknown> = {
    name: values.name,
    description: values.description || null,
    category: values.category || null,
    tags: Array.isArray(values.tags) ? values.tags : [],
    is_public: Boolean(values.is_public),
    billing_type: values.billing_type,
    hourly_rate: values.hourly_rate,
    estimated_hours: values.estimated_hours,
    budget_amount: values.budget_amount,
    budget_threshold_percent:
      values.budget_threshold_percent === null || values.budget_threshold_percent === ""
        ? null
        : Number(values.budget_threshold_percent),
    billing_ref: values.billing_ref || null,
    code: values.code || null,
    tasks: tasksFromValues(values, count),
  };
  return body;
}
