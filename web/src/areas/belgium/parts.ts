import { t } from "../../kit";

export const geofencesApi = "/api/v1/geofences";

export function policyLabel(policy: string): string {
  if (policy === "warn") return t("Warn");
  if (policy === "block") return t("Block");
  return t("Log only");
}

export function statusLabel(status: string): string {
  switch (status) {
    case "present":
      return t("Present");
    case "absent":
      return t("Absent");
    case "partial":
      return t("Partial");
    case "holiday":
      return t("Holiday");
    default:
      return status;
  }
}

export function periodStatusLabel(status: string): string {
  switch (status) {
    case "draft":
      return t("Draft");
    case "submitted":
      return t("Submitted");
    case "approved":
      return t("Approved");
    case "rejected":
      return t("Rejected");
    case "closed":
      return t("Closed");
    default:
      return status;
  }
}

export function todayText(): string {
  return new Date().toISOString().slice(0, 10);
}

export function addDaysText(day: string, days: number): string {
  return new Date(Date.parse(`${day}T00:00:00Z`) + days * 86400000).toISOString().slice(0, 10);
}

/** Monday of this week and the Sunday after it, as the old workforce page showed. */
export function currentWeek(): { start_date: string; end_date: string } {
  const now = new Date();
  const monday = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() - ((now.getUTCDay() + 6) % 7)));
  const start = monday.toISOString().slice(0, 10);
  return { start_date: start, end_date: addDaysText(start, 6) };
}
