// The fields of the create and edit task forms. They follow the chosen project: its rates, its
// statuses and its milestones.
import { t, type Field, type Option, type Values } from "../../kit";
import { billableOptions, priorities, statusesFor } from "./parts.tsx";
import type { Task, TaskOptions } from "./types/index.ts";

export function selectedProjectId(values: Values): number | null {
  const picked = values.project_id as Option | null | undefined;
  return picked && picked.value !== "" ? Number(picked.value) : null;
}

export function canEditRatesOf(options: TaskOptions | undefined, projectId: number | null): boolean {
  if (projectId === null || !options) return false;
  return options.projects.find((p) => p.id === projectId)?.can_edit_rates ?? false;
}

/** Project choices for the search box. The task's own project is kept even when it is no longer active. */
export function projectOption(options: TaskOptions, id: number, name: string): Option {
  const found = options.projects.find((p) => p.id === id);
  return { value: id, label: found?.name ?? name };
}

export function projectChoices(options: TaskOptions, extra?: { id: number; name: string }): (query: string) => Promise<Option[]> {
  return async (query: string) => {
    const text = query.trim().toLowerCase();
    const all = options.projects.map((p) => ({ value: p.id, label: p.name }));
    if (extra && !all.some((p) => p.value === extra.id)) all.push({ value: extra.id, label: extra.name });
    return text ? all.filter((p) => p.label.toLowerCase().includes(text)) : all;
  };
}

export function customFieldRecord(values: Values, options: TaskOptions | undefined): Record<string, string> {
  const out: Record<string, string> = {};
  for (const def of options?.custom_fields ?? []) {
    const value = values[`custom_field_${def.field_key}`];
    if (value !== undefined && value !== null) out[def.field_key] = String(value);
  }
  return out;
}

export function fieldsFor(
  options: TaskOptions | undefined,
  current: Values,
  task: Task | undefined,
): Field[] {
  const projectId = selectedProjectId(current);
  const statusOptions = statusesFor(options, projectId ?? task?.project_id ?? null);
  const milestones = (options?.milestones ?? []).filter((m) => m.project_id === (projectId ?? task?.project_id ?? -1));
  const extraProject = task ? { id: task.project_id, name: task.project_name } : undefined;
  const fields: Field[] = [
    {
      name: "name",
      label: t("Task Name"),
      type: "text",
      required: true,
      maxLength: 200,
      placeholder: t("Enter a descriptive task name"),
      help: t("Choose a clear, descriptive name that explains what needs to be done"),
    },
    {
      name: "description",
      label: t("Description"),
      type: "richtext",
      help: t("Optional: Add context, requirements, or specific instructions for the task"),
    },
    {
      name: "project_id",
      label: t("Project"),
      type: "search",
      required: true,
      load: projectChoices(options ?? { projects: [], users: [], kanban_columns: [], milestones: [], tags: [], custom_fields: [] }, extraProject),
      help: t("Select the project this task belongs to"),
    },
    {
      name: "status",
      label: task ? t("Status") : t("Initial Status"),
      type: "choice",
      required: true,
      options: statusOptions,
    },
    {
      name: "priority",
      label: t("Priority"),
      type: "choice",
      required: true,
      options: priorities(),
    },
    {
      name: "due_date",
      label: t("Due Date"),
      type: "date",
      help: t("Optional: Set a deadline for this task"),
    },
    {
      name: "estimated_hours",
      label: t("Estimated Hours"),
      type: "hours",
      unit: "decimal",
      help: t("Optional: Estimate how long this task will take"),
    },
    {
      name: "hourly_rate",
      label: t("Hourly price for this task (optional)"),
      type: "money",
      help: t("Leave empty to use the project and client prices. Enter 0 for free work."),
      showIf: (values) => canEditRatesOf(options, selectedProjectId(values)),
    },
    {
      name: "default_billable",
      label: t("Billable by default"),
      type: "choice",
      required: true,
      options: billableOptions(),
      help: t("Whether time logged on this task is billable. As the project follows the project setting."),
    },
    {
      name: "assignee_ids",
      label: t("Assign To"),
      type: "multi",
      options: (options?.users ?? []).map((u) => ({ value: u.id, label: u.display_name })),
      help: t("Optional: Choose one or more team members"),
    },
    {
      name: "milestone_id",
      label: t("Milestone"),
      type: "choice",
      placeholder: t("None"),
      options: milestones.map((m) => ({ value: String(m.id), label: m.name })),
      help: t("Optional: Link the task to a milestone of its project"),
    },
    {
      name: "tags",
      label: t("Tags"),
      type: "tags",
      help: t("Comma-separated tags for categorization, for example bug, frontend, urgent"),
    },
    {
      name: "color",
      label: t("Gantt color"),
      type: "color",
      help: t("Optional: Color for this task on the Gantt chart. If unset, the project color is used."),
    },
  ];
  for (const def of options?.custom_fields ?? []) {
    fields.push({
      name: `custom_field_${def.field_key}`,
      label: def.label,
      type: "text",
      required: def.is_mandatory,
      placeholder: def.description ?? t("Enter value"),
      help: def.description ?? undefined,
    });
  }
  return fields;
}

export function taskInputFromForm(values: Values, options: TaskOptions | undefined, projectId: number): Record<string, unknown> {
  const body: Record<string, unknown> = {
    name: values.name,
    description: values.description || null,
    project_id: projectId,
    status: values.status,
    priority: values.priority,
    due_date: values.due_date || null,
    estimated_hours: values.estimated_hours ?? null,
    default_billable: values.default_billable,
    assignee_ids: (values.assignee_ids as (string | number)[] | undefined) ?? [],
    milestone_id: values.milestone_id ? Number(values.milestone_id) : null,
    tags: ((values.tags as string[] | undefined) ?? []).join(", "),
    color: values.color || null,
    custom_fields: customFieldRecord(values, options),
  };
  // Only send the price when the form showed it; a hidden price must stay as it is.
  if (canEditRatesOf(options, projectId)) body.hourly_rate = values.hourly_rate ?? null;
  return body;
}

export function taskValues(task: Task): Values {
  const custom: Record<string, string> = {};
  if (task.custom_fields && typeof task.custom_fields === "object") {
    for (const [key, value] of Object.entries(task.custom_fields as Record<string, unknown>)) {
      custom[`custom_field_${key}`] = value === null || value === undefined ? "" : String(value);
    }
  }
  return {
    name: task.name,
    description: task.description ?? "",
    project_id: { value: task.project_id, label: task.project_name },
    status: task.status,
    priority: task.priority,
    due_date: task.due_date ?? "",
    estimated_hours: task.estimated_hours ?? "",
    hourly_rate: task.hourly_rate ?? "",
    default_billable: task.default_billable,
    assignee_ids: task.assignee_ids,
    milestone_id: task.milestone_id === null ? "" : String(task.milestone_id),
    tags: task.tag_list,
    color: task.color ?? "",
    ...custom,
  };
}

export function milestoneValues(milestone: { name: string; description: string | null; due_date: string | null; status: string }): Values {
  return {
    name: milestone.name,
    description: milestone.description ?? "",
    due_date: milestone.due_date ?? "",
    status: milestone.status,
  };
}
