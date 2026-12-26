// Pieces that the screens of the activity and audit logs share.
import { Badge, Data, t, type Tone } from "../../kit";
import type { ActivityEntry, AuditLogEntry } from "./types/index.ts";

export const activityApi = "/api/v1/activities";
export const feedApi = "/api/v1/activity";
export const auditApi = "/api/v1/audit-logs";

const activityTones: Record<string, Tone> = {
  created: "good",
  started: "good",
  completed: "good",
  paid: "good",
  updated: "info",
  assigned: "info",
  sent: "info",
  archived: "info",
  unarchived: "info",
  status_changed: "info",
  deleted: "bad",
  stopped: "bad",
  commented: "neutral",
};

const actionText: Record<string, string> = {
  created: "Created",
  updated: "Updated",
  deleted: "Deleted",
  started: "Started",
  stopped: "Stopped",
  completed: "Completed",
  assigned: "Assigned",
  commented: "Commented",
  sent: "Sent",
  paid: "Paid",
  archived: "Archived",
  unarchived: "Unarchived",
  status_changed: "Status changed",
};

const entityText: Record<string, string> = {
  project: "Project",
  task: "Task",
  time_entry: "Time Entry",
  time_entry_template: "Time Template",
  invoice: "Invoice",
  client: "Client",
  user: "User",
  weekly_goal: "Weekly Goal",
  setting: "Setting",
  comment: "Comment",
  expense: "Expense",
  payment: "Payment",
};

export const actionLabel = (action: string): string => {
  const known = actionText[action];
  return known ? t(known) : action;
};

export function ActionLabel({ action }: { action: string }) {
  const known = actionText[action];
  return known ? <>{t(known)}</> : <Data>{action}</Data>;
}

export function ActionBadge({ action }: { action: string }) {
  return (
    <Badge tone={activityTones[action] ?? "neutral"}>
      <ActionLabel action={action} />
    </Badge>
  );
}

export const entityLabel = (type: string): string => {
  const known = entityText[type];
  return known ? t(known) : type.replaceAll("_", " ");
};

export function EntityLabel({ type }: { type: string }) {
  const known = entityText[type];
  return known ? <>{t(known)}</> : <Data>{type.replaceAll("_", " ")}</Data>;
}

export function EntityBadge({ type }: { type: string }) {
  return (
    <Badge>
      <EntityLabel type={type} />
    </Badge>
  );
}

export function AuditBadge({ action }: { action: string }) {
  const tone: Tone = action === "created" ? "good" : action === "updated" ? "info" : action === "deleted" ? "bad" : "neutral";
  return (
    <Badge tone={tone}>
      <ActionLabel action={action} />
    </Badge>
  );
}

export function PersonName({ row }: { row: Pick<ActivityEntry | AuditLogEntry, "display_name" | "username"> }) {
  const name = row.display_name || row.username;
  return name ? <Data>{name}</Data> : <span className="muted">{t("System")}</span>;
}

/** Text for a decoded JSON value of the audit log. */
export function valueText(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

/** The old activity widget showed old_status -> new_status from extra_data. */
export function StatusChange({ value }: { value: unknown }) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (!("old_status" in record) || !("new_status" in record)) return null;
  return (
    <span className="row">
      <Badge><Data>{String(record.old_status)}</Data></Badge>
      <span aria-hidden="true">→</span>
      <Badge tone="info"><Data>{String(record.new_status)}</Data></Badge>
    </span>
  );
}
