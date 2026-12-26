import { Badge, t } from "../../kit";

export const invoicesApi = "/api/v1/invoices";

export const layouts = () => [
  { value: "project", label: t("One line per project") },
  { value: "task", label: t("One line per task") },
  { value: "person", label: t("One line per person") },
  { value: "task_person", label: t("One line per task and person") },
  { value: "detailed", label: t("One line per time entry") },
  { value: "none", label: t("No hours lines") },
];

/** The line text each layout starts with (old `DEFAULT_LINE_TEMPLATES`); Reset puts it back. */
export const lineTemplates = (): Record<string, string> => ({
  detailed: "{date} - {task} - {person}: {note}",
  task: "{task}",
  person: "{date} - {person}",
  task_person: "{task} - {person}",
  project: "{project} ({date})",
  none: "",
});

/** Hours as the bill page shows them: 47, 58.5, 0.25 (old `_hours_text`). */
export const hoursText = (value: number): string => String(Math.round(value * 100) / 100);

export const vatCategories = () => [
  { value: "S", label: t("Standard rate") },
  { value: "Z", label: t("Zero rated") },
  { value: "E", label: t("Exempt") },
  { value: "AE", label: t("Reverse charge") },
  { value: "K", label: t("Supply within the EU") },
  { value: "G", label: t("Export") },
  { value: "O", label: t("Outside the scope of VAT") },
];

export const statusNames = () => ({
  draft: t("Draft"),
  issued: t("Issued"),
  sent: t("Sent"),
  overdue: t("Overdue"),
  paid: t("Paid"),
  cancelled: t("Cancelled"),
  written_off: t("Written off"),
});

const tones = { draft: "neutral", issued: "info", sent: "info", overdue: "bad", paid: "good", cancelled: "neutral", written_off: "warn" } as const;

export function StatusBadge({ status }: { status: string }) {
  const names: Record<string, string> = statusNames();
  return <Badge tone={tones[status as keyof typeof tones] ?? "neutral"}>{names[status] ?? status}</Badge>;
}
