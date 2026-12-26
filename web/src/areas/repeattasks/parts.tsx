// Pieces that the screens of this area share.
import { t } from "../../kit";
import type { Frequency, RecurringTask } from "./types/index.ts";

export const API = "/api/v1/recurring-tasks";

export const frequencyOptions = (): { value: string; label: string }[] => [
  { value: "daily", label: t("Daily") },
  { value: "weekly", label: t("Weekly") },
  { value: "monthly", label: t("Monthly") },
  { value: "yearly", label: t("Yearly") },
];

export const frequencyLabel = (frequency: Frequency): string =>
  ({ daily: t("Daily"), weekly: t("Weekly"), monthly: t("Monthly"), yearly: t("Yearly") })[frequency];

export const priorityOptions = (): { value: string; label: string }[] => [
  { value: "low", label: t("Low") },
  { value: "medium", label: t("Medium") },
  { value: "high", label: t("High") },
  { value: "urgent", label: t("Urgent") },
];

export const priorityLabel = (priority: string): string => {
  const found = priorityOptions().find((o) => o.value === priority);
  return found?.label ?? priority;
};

export function repeatLabel(task: RecurringTask): string {
  return task.interval > 1
    ? t("{frequency} ({interval})", { frequency: frequencyLabel(task.frequency), interval: task.interval })
    : frequencyLabel(task.frequency);
}

export const statusOptions = (): { value: string; label: string }[] => [
  { value: "active", label: t("Active") },
  { value: "inactive", label: t("Inactive") },
];
