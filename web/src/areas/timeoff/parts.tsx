// Pieces that the screens of this area share.
import { Badge, t, type Tone } from "../../kit";
import type { TimeOffRequestStatus } from "./types/index.ts";

export const timeOffApi = "/api/v1/time-off";

export const statusOptions = (): { value: TimeOffRequestStatus; label: string }[] => [
  { value: "draft", label: t("Draft") },
  { value: "submitted", label: t("Submitted") },
  { value: "approved", label: t("Approved") },
  { value: "rejected", label: t("Rejected") },
  { value: "cancelled", label: t("Cancelled") },
];

export const statusTone: Record<TimeOffRequestStatus, Tone> = {
  draft: "neutral",
  submitted: "info",
  approved: "good",
  rejected: "bad",
  cancelled: "neutral",
};

export function StatusBadge({ status }: { status: TimeOffRequestStatus }) {
  return <Badge tone={statusTone[status]}>{statusOptions().find((s) => s.value === status)?.label ?? status}</Badge>;
}

export function HalfDayBadge({ request }: { request: { start_half_day: boolean; end_half_day: boolean } }) {
  if (!request.start_half_day && !request.end_half_day) return null;
  return <Badge tone="neutral">{t("Half day")}</Badge>;
}

export function halfDayText(request: { start_half_day: boolean; end_half_day: boolean }): string {
  if (request.start_half_day && request.end_half_day) return t("First and last day are half days");
  if (request.start_half_day) return t("First day is a half day");
  if (request.end_half_day) return t("Last day is a half day");
  return "";
}
