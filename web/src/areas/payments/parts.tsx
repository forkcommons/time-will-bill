import { Badge, t, type Tone } from "../../kit";

export const paymentsApi = "/api/v1/payments";

export const paymentStatuses = () => [
  { value: "completed", label: t("Completed") },
  { value: "pending", label: t("Pending") },
  { value: "failed", label: t("Failed") },
  { value: "refunded", label: t("Refunded") },
];

export const paymentMethods = () => [
  { value: "bank_transfer", label: t("Bank Transfer") },
  { value: "cash", label: t("Cash") },
  { value: "check", label: t("Check") },
  { value: "credit_card", label: t("Credit Card") },
  { value: "debit_card", label: t("Debit Card") },
  { value: "paypal", label: t("PayPal") },
  { value: "stripe", label: t("Stripe") },
  { value: "wire_transfer", label: t("Wire Transfer") },
  { value: "other", label: t("Other") },
];

export const statusTone: Record<string, Tone> = {
  completed: "good",
  pending: "warn",
  failed: "bad",
  refunded: "neutral",
};

export function methodLabel(method: string | null): string {
  if (!method) return "—";
  const found = paymentMethods().find((m) => m.value === method);
  if (found) return found.label;
  if (method === "company_card") return t("Company Card");
  return method.replace(/_/g, " ");
}

export function StatusBadge({ status }: { status: string }) {
  const label = paymentStatuses().find((s) => s.value === status)?.label ?? status;
  return <Badge tone={statusTone[status] ?? "neutral"}>{label}</Badge>;
}
