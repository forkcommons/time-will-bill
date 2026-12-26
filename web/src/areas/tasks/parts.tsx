// Pieces the task screens share: labels, badges, options and the small confirm dialog.
import { useState } from "react";
import { Badge, Button, Dialog, ErrorBox, t, type Tone } from "../../kit";
import type { DefaultBillable, MilestoneStatus, TaskOptions, TaskPriority } from "./types/index.ts";

export const tasksApi = "/api/v1/tasks";
export const optionsApi = `${tasksApi}/options`;

export const priorities = (): { value: TaskPriority; label: string }[] => [
  { value: "low", label: t("Low") },
  { value: "medium", label: t("Medium") },
  { value: "high", label: t("High") },
  { value: "urgent", label: t("Urgent") },
];

const priorityTone: Record<string, Tone> = { low: "neutral", medium: "info", high: "warn", urgent: "bad" };

export function PriorityBadge({ priority }: { priority: string }) {
  const label = priorities().find((p) => p.value === priority)?.label ?? priority;
  return <Badge tone={priorityTone[priority] ?? "neutral"}>{label}</Badge>;
}

export function statusLabel(status: string): string {
  const known: Record<string, string> = {
    todo: t("To Do"),
    in_progress: t("In Progress"),
    review: t("Review"),
    done: t("Done"),
    cancelled: t("Cancelled"),
    on_hold: t("On Hold"),
  };
  return known[status] ?? status;
}

export function statusTone(status: string): Tone {
  if (status === "done") return "good";
  if (status === "in_progress") return "info";
  if (status === "review") return "warn";
  return "neutral";
}

export function StatusBadge({ status, label }: { status: string; label?: string }) {
  return <Badge tone={statusTone(status)}>{label ?? statusLabel(status)}</Badge>;
}

export function defaultStatuses(): { value: string; label: string }[] {
  return ["todo", "in_progress", "review", "done", "cancelled"].map((value) => ({ value, label: statusLabel(value) }));
}

/** The Kanban columns of a project, else the global columns, else the five standard statuses. */
export function statusesFor(options: TaskOptions | undefined, projectId: number | null): { value: string; label: string }[] {
  if (!options) return defaultStatuses();
  const own = options.kanban_columns.filter((c) => c.project_id === projectId);
  const globals = options.kanban_columns.filter((c) => c.project_id === null);
  const picked = projectId !== null && own.length ? own : globals;
  if (!picked.length) return defaultStatuses();
  return picked.map((c) => ({ value: c.key, label: c.label }));
}

export const billableOptions = (): { value: DefaultBillable; label: string }[] => [
  { value: "project", label: t("As the project") },
  { value: "yes", label: t("Yes") },
  { value: "no", label: t("No") },
];

export function billableLabel(value: DefaultBillable): string {
  return billableOptions().find((o) => o.value === value)?.label ?? value;
}

export const milestoneStatuses = (): { value: MilestoneStatus; label: string }[] => [
  { value: "upcoming", label: t("Upcoming") },
  { value: "in_progress", label: t("In Progress") },
  { value: "completed", label: t("Completed") },
  { value: "missed", label: t("Missed") },
];

export const milestoneTone: Record<MilestoneStatus, Tone> = {
  upcoming: "neutral",
  in_progress: "info",
  completed: "good",
  missed: "bad",
};

/** A short yes/no question before an action. */
export function Confirm({ open, title, text, confirmLabel, tone = "primary", onClose, onConfirm }: {
  open: boolean;
  title: string;
  text: string;
  confirmLabel: string;
  tone?: "primary" | "danger";
  onClose: () => void;
  onConfirm: () => Promise<unknown>;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      await onConfirm();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      title={title}
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant={tone} disabled={busy} onClick={() => void run()}>{confirmLabel}</Button>
        </>
      }
    >
      <p>{text}</p>
      <ErrorBox error={error} />
    </Dialog>
  );
}
