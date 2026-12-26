import { Badge, t, type Tone } from "../../kit";

export const creditsApi = "/api/v1/credit-notes";

export const noteStatuses = () => [
  { value: "draft", label: t("Draft") },
  { value: "issued", label: t("Issued") },
];

export const statusTone: Record<string, Tone> = { draft: "neutral", issued: "good" };

export function StatusBadge({ status }: { status: string }) {
  const label = status === "issued" ? t("Issued") : status === "draft" ? t("Draft") : status;
  return <Badge tone={statusTone[status] ?? "neutral"}>{label}</Badge>;
}

export const kinds = () => [
  { value: "full", label: t("Credit the whole bill") },
  { value: "amount", label: t("Credit an amount") },
];
