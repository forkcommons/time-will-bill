// Pieces that the screens of this area share.
import { Badge, t, type Tone } from "../../kit";
import type { GoalStatus } from "./types/index.ts";

export const goalsApi = "/api/v1/weekly-goals";

export const statuses = (): { value: GoalStatus; label: string }[] => [
  { value: "active", label: t("Active") },
  { value: "completed", label: t("Completed") },
  { value: "failed", label: t("Failed") },
  { value: "cancelled", label: t("Cancelled") },
];

export const statusTone: Record<GoalStatus, Tone> = { active: "info", completed: "good", failed: "bad", cancelled: "neutral" };

export function StatusBadge({ status }: { status: GoalStatus }) {
  return <Badge tone={statusTone[status]}>{statuses().find((s) => s.value === status)?.label ?? status}</Badge>;
}
