import { t } from "../../kit";
import type { Comment } from "./types/index.ts";

export const commentsApi = "/api/v1/comments";
export const definitionsApi = "/api/v1/custom-field-definitions";
export const templatesApi = "/api/v1/link-templates";

export const targetTypes = (): { value: string; label: string }[] => [
  { value: "project", label: t("Project") },
  { value: "task", label: t("Task") },
  { value: "quote", label: t("Quote") },
];

export function targetTypeLabel(type: string): string {
  if (type === "project") return t("Project");
  if (type === "task") return t("Task");
  if (type === "quote") return t("Quote");
  return t("Unknown");
}

export const entityTypes = (): { value: string; label: string }[] => [
  { value: "client", label: t("Client") },
  { value: "project", label: t("Project") },
  { value: "task", label: t("Task") },
  { value: "time_entry", label: t("Time entry") },
];

export function entityTypeLabel(type: string): string {
  return entityTypes().find((e) => e.value === type)?.label ?? type;
}

/** A comment's target as the fields the create door takes. */
export function targetOf(comment: Pick<Comment, "project_id" | "task_id" | "quote_id">) {
  if (comment.project_id !== null) return { key: "project_id" as const, id: comment.project_id };
  if (comment.task_id !== null) return { key: "task_id" as const, id: comment.task_id };
  if (comment.quote_id !== null) return { key: "quote_id" as const, id: comment.quote_id };
  return null;
}
