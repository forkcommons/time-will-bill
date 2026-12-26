// Pieces that the screens of this area share.
import { Badge, t, type Tone } from "../../kit";

export interface Choice {
  value: string;
  label: string;
}

export const leadsApi = "/api/v1/leads";
export const dealsApi = "/api/v1/deals";
export const crmApi = "/api/v1/crm";

export const LEAD_STATUSES = ["new", "contacted", "qualified", "converted", "lost"] as const;
export const PIPELINE_STAGES = ["prospecting", "qualification", "proposal", "negotiation", "closed_won", "closed_lost"] as const;
export const ACTIVITY_TYPES = ["note", "call", "email", "meeting"] as const;
export const ACTIVITY_STATUSES = ["completed", "pending", "scheduled"] as const;

export function leadStatusLabel(status: string): string {
  switch (status) {
    case "new": return t("New");
    case "contacted": return t("Contacted");
    case "qualified": return t("Qualified");
    case "converted": return t("Converted");
    case "lost": return t("Lost");
    default: return status;
  }
}

const leadTone: Record<string, Tone> = { new: "info", contacted: "info", qualified: "good", converted: "good", lost: "bad" };

export function LeadStatusBadge({ status }: { status: string }) {
  return <Badge tone={leadTone[status] ?? "neutral"}>{leadStatusLabel(status)}</Badge>;
}

export function stageLabel(stage: string): string {
  switch (stage) {
    case "prospecting": return t("Prospecting");
    case "qualification": return t("Qualification");
    case "proposal": return t("Proposal");
    case "negotiation": return t("Negotiation");
    case "closed_won": return t("Closed Won");
    case "closed_lost": return t("Closed Lost");
    default: return stage;
  }
}

const stageTone: Record<string, Tone> = { closed_won: "good", closed_lost: "bad", negotiation: "warn", proposal: "info", qualification: "info" };

export function StageBadge({ stage }: { stage: string }) {
  return <Badge tone={stageTone[stage] ?? "neutral"}>{stageLabel(stage)}</Badge>;
}

export function dealStatusLabel(status: string): string {
  switch (status) {
    case "open": return t("Open");
    case "won": return t("Won");
    case "lost": return t("Lost");
    case "cancelled": return t("Cancelled");
    default: return status;
  }
}

const dealTone: Record<string, Tone> = { open: "info", won: "good", lost: "bad", cancelled: "neutral" };

export function DealStatusBadge({ status }: { status: string }) {
  return <Badge tone={dealTone[status] ?? "neutral"}>{dealStatusLabel(status)}</Badge>;
}

export function activityTypeLabel(kind: string): string {
  switch (kind) {
    case "note": return t("Note");
    case "call": return t("Call");
    case "email": return t("Email");
    case "meeting": return t("Meeting");
    case "score_change": return t("Score Change");
    case "stage_change": return t("Stage Change");
    case "status_change": return t("Status Change");
    default: return kind;
  }
}

export function activityStatusLabel(status: string): string {
  switch (status) {
    case "completed": return t("Completed");
    case "pending": return t("Pending");
    case "scheduled": return t("Scheduled");
    default: return status;
  }
}

export const leadStatusOptions = (): Choice[] => LEAD_STATUSES.map((value) => ({ value, label: leadStatusLabel(value) }));

export const stageOptions = (): Choice[] => PIPELINE_STAGES.map((value) => ({ value, label: stageLabel(value) }));

export const activityTypeOptions = (): Choice[] => ACTIVITY_TYPES.map((value) => ({ value, label: activityTypeLabel(value) }));

export const activityStatusOptions = (): Choice[] => ACTIVITY_STATUSES.map((value) => ({ value, label: activityStatusLabel(value) }));

const COMMON_CURRENCIES = ["USD", "EUR", "GBP", "CHF", "CAD", "AUD"];

/** The office currency first, then the common ones and the saved one (old `office_money.py`). */
export function currencyOptions(office: string | undefined, current?: string | null): Choice[] {
  const codes = [office || "EUR", ...COMMON_CURRENCIES, ...(current ? [current.toUpperCase()] : [])];
  return [...new Set(codes)].map((code) => ({ value: code, label: code }));
}

/** Local date and time of an instant in a time zone. */
export function localParts(instant: string, timeZone?: string): { date: string; time: string } {
  const when = new Date(instant);
  if (Number.isNaN(when.getTime())) return { date: "", time: "00:00" };
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: timeZone || undefined,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).formatToParts(when);
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  const hour = get("hour") === "24" ? "00" : get("hour");
  return { date: `${get("year")}-${get("month")}-${get("day")}`, time: `${hour}:${get("minute")}` };
}

/** The UTC instant of a local date and time in a time zone. */
export function zonedMs(date: string, time: string, timeZone?: string): number {
  const [y, m, d] = date.slice(0, 10).split("-").map(Number);
  const [hh, mm] = time.split(":").map(Number);
  const guess = Date.UTC(y ?? 1970, (m ?? 1) - 1, d ?? 1, hh ?? 0, mm ?? 0, 0);
  if (!timeZone) return guess;
  try {
    const parts = new Intl.DateTimeFormat("en-CA", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hourCycle: "h23",
    }).formatToParts(new Date(guess));
    const get = (type: string) => Number(parts.find((p) => p.type === type)?.value ?? 0);
    const local = Date.UTC(get("year"), get("month") - 1, get("day"), get("hour") % 24, get("minute"), get("second"));
    return guess - (local - guess);
  } catch {
    return guess;
  }
}

export function iso(ms: number): string {
  return `${new Date(ms).toISOString().slice(0, 19)}Z`;
}

/** A local date and time as the UTC instant text the API takes. Empty time is midnight. */
export function instantOf(date: string, time: string, timeZone?: string): string | null {
  if (!date) return null;
  return iso(zonedMs(date, time || "00:00", timeZone));
}

export function numberOrNull(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}
