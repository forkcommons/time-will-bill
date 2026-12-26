// Pieces that the screens of the project templates area share.
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Badge, t, type Tone } from "../../kit";
import type { Template, TemplateTask } from "./types/index.ts";

export const templatesApi = "/api/v1/project-templates";

export function useTemplate() {
  const { id = "" } = useParams();
  return useQuery({
    queryKey: ["projecttemplates", "one", id],
    queryFn: () => api.get<{ project_template: Template }>(`${templatesApi}/${encodeURIComponent(id)}`),
  });
}

export function billingTypes(): { value: string; label: string }[] {
  return [
    { value: "hourly", label: t("By the hour") },
    { value: "fixed", label: t("Fixed fee") },
    { value: "nonbillable", label: t("Not billable") },
  ];
}

export function billingLabel(type: string | null | undefined): string {
  return billingTypes().find((b) => b.value === (type ?? "hourly"))?.label ?? t("By the hour");
}

export function taskPriority(value: string): string {
  if (value === "low") return t("Low");
  if (value === "high") return t("High");
  return t("Medium");
}

export const priorityOptions = () => [
  { value: "low", label: t("Low") },
  { value: "medium", label: t("Medium") },
  { value: "high", label: t("High") },
];

/** The tasks from the indexed form fields of a template form. */
export function tasksFromValues(values: Record<string, unknown>, count: number): TemplateTask[] {
  const tasks: TemplateTask[] = [];
  for (let i = 0; i < count; i++) {
    const name = String(values[`task_${i}_name`] ?? "").trim();
    if (!name) continue;
    const hours = values[`task_${i}_hours`];
    tasks.push({
      name,
      priority: String(values[`task_${i}_priority`] ?? "medium"),
      status: "todo",
      estimated_hours: hours === null || hours === undefined || hours === "" ? null : Number(hours),
      description: null,
    });
  }
  return tasks;
}

export function templateConfig(template: Template) {
  const c = template.config;
  return {
    billing_type: c.billing_type ?? (c.billable === false ? "nonbillable" : "hourly"),
    hourly_rate: c.hourly_rate,
    estimated_hours: c.estimated_hours,
    budget_amount: c.budget_amount,
    budget_threshold_percent: c.budget_threshold_percent ?? 80,
    billing_ref: c.billing_ref,
    code: c.code,
  };
}

export function TagList({ tags }: { tags: string[] }) {
  if (!tags.length) return null;
  return (
    <span className="row">
      {tags.map((tag) => <Badge key={tag} tone={"info" as Tone}>{tag}</Badge>)}
    </span>
  );
}
