import { Badge, t, type Tone } from "../../kit";

export const gatewaysApi = "/api/v1/payment-gateways";

export function providerLabel(provider: string): string {
  if (provider === "stripe") return t("Stripe");
  if (provider === "paypal") return t("PayPal");
  if (provider === "mollie") return t("Mollie");
  return provider;
}

export function providerOptions() {
  return [
    { value: "stripe", label: t("Stripe") },
    { value: "paypal", label: t("PayPal") },
    { value: "mollie", label: t("Mollie") },
  ];
}

export function ActiveBadge({ active }: { active: boolean }) {
  return <Badge tone={active ? "good" : "warn"}>{active ? t("Active") : t("Enter again")}</Badge>;
}

export function ModeBadge({ test }: { test: boolean }) {
  return <Badge tone={test ? "warn" : "info"}>{test ? t("Test Mode") : t("Production")}</Badge>;
}

export const statusTones: Record<string, Tone> = {
  unpaid: "neutral",
  partially_paid: "warn",
  fully_paid: "good",
  overpaid: "info",
};
