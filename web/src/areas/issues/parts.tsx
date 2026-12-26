// Pieces that the screens of this area share.
import { Badge, t, type Tone } from "../../kit";

export const issuesApi = "/api/v1/issues";

export const statuses = (): { value: string; label: string }[] => [
  { value: "open", label: t("Open") },
  { value: "in_progress", label: t("In Progress") },
  { value: "resolved", label: t("Resolved") },
  { value: "closed", label: t("Closed") },
  { value: "cancelled", label: t("Cancelled") },
];

export const priorities = (): { value: string; label: string }[] => [
  { value: "low", label: t("Low") },
  { value: "medium", label: t("Medium") },
  { value: "high", label: t("High") },
  { value: "urgent", label: t("Urgent") },
];

const statusTone: Record<string, Tone> = {
  open: "info",
  in_progress: "warn",
  resolved: "good",
  closed: "neutral",
  cancelled: "neutral",
};

export function StatusBadge({ status }: { status: string }) {
  const label = statuses().find((s) => s.value === status)?.label ?? status;
  return <Badge tone={statusTone[status] ?? "neutral"}>{label}</Badge>;
}

const priorityTone: Record<string, Tone> = {
  low: "neutral",
  medium: "info",
  high: "warn",
  urgent: "bad",
};

export function PriorityBadge({ priority }: { priority: string }) {
  const label = priorities().find((p) => p.value === priority)?.label ?? priority;
  return <Badge tone={priorityTone[priority] ?? "neutral"}>{label}</Badge>;
}
