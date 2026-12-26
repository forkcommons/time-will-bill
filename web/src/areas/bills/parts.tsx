import { Badge, t } from "../../kit";

export const invoicesApi = "/api/v1/invoices";

export const statusNames = () => ({
  draft: t("Draft"),
  sent: t("Sent"),
  overdue: t("Overdue"),
  paid: t("Paid"),
  cancelled: t("Cancelled"),
  written_off: t("Written off"),
});

const tones = { draft: "neutral", sent: "info", overdue: "bad", paid: "good", cancelled: "neutral", written_off: "warn" } as const;

export function StatusBadge({ status }: { status: string }) {
  const names: Record<string, string> = statusNames();
  return <Badge tone={tones[status as keyof typeof tones] ?? "neutral"}>{names[status] ?? status}</Badge>;
}
