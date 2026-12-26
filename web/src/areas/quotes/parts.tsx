// Pieces that the screens of this area share.
import { Badge, t, type Tone } from "../../kit";
import type { QuoteStatus } from "./types/index.ts";

export const quotesApi = "/api/v1/quotes";
export const templatesApi = "/api/v1/quote-templates";
export const layoutApi = "/api/v1/quote-pdf-layout";
export const portalApi = "/api/v1/client-portal/quotes";

export const statusNames = (): Record<QuoteStatus, string> => ({
  draft: t("Draft"),
  sent: t("Sent"),
  accepted: t("Accepted"),
  rejected: t("Rejected"),
  expired: t("Expired"),
});

export const statusTone: Record<QuoteStatus, Tone> = {
  draft: "neutral",
  sent: "info",
  accepted: "good",
  rejected: "bad",
  expired: "warn",
};

export function StatusBadge({ status }: { status: QuoteStatus }) {
  return <Badge tone={statusTone[status]}>{statusNames()[status] ?? status}</Badge>;
}

export const paymentTerms = (): { value: string; label: string }[] =>
  [
    "Due on Receipt",
    "Net 15",
    "Net 30",
    "Net 45",
    "Net 60",
    "Net 90",
    "2/10 Net 30",
  ].map((terms) => ({ value: terms, label: terms }));

export const discountTypes = (): { value: string; label: string }[] => [
  { value: "", label: t("No Discount") },
  { value: "percentage", label: t("Percentage (%)") },
  { value: "fixed", label: t("Fixed Amount") },
];

export const expenseCategories = (): { value: string; label: string }[] => [
  { value: "travel", label: t("Travel") },
  { value: "meals", label: t("Meals") },
  { value: "supplies", label: t("Supplies") },
  { value: "services", label: t("Services") },
  { value: "equipment", label: t("Equipment") },
  { value: "other", label: t("Other") },
];

export const goodCategories = (): { value: string; label: string }[] => [
  { value: "product", label: t("Product") },
  { value: "service", label: t("Service") },
  { value: "material", label: t("Material") },
  { value: "license", label: t("License") },
  { value: "other", label: t("Other") },
];

export const pageSizes = (): { value: string; label: string }[] =>
  ["A4", "Letter", "Legal", "A3", "A5", "Tabloid"].map((size) => ({ value: size, label: size }));

export function approvalLabel(status: string): string {
  switch (status) {
    case "not_required":
      return t("No Approval Needed");
    case "pending":
      return t("Pending");
    case "approved":
      return t("Approved");
    case "rejected":
      return t("Rejected");
    default:
      return status;
  }
}

export function lineLabel(kind: string): string {
  switch (kind) {
    case "expense":
      return t("Cost");
    case "good":
      return t("Good");
    default:
      return t("Line");
  }
}

/** The description of a quote line as the old screens showed it. */
export function itemText(item: {
  display_name: string | null;
  description: string;
  line_kind: string;
  category: string | null;
  sku: string | null;
}): string {
  const parts: string[] = [];
  if (item.display_name) {
    parts.push(item.display_name);
    if (item.description && item.description !== item.display_name && item.description !== "-") {
      parts.push(item.description);
    }
  } else {
    parts.push(item.description);
  }
  let text = parts.join(" — ");
  if (item.line_kind === "expense" && item.category) text += ` (${item.category})`;
  if (item.line_kind === "good" && item.sku) text += ` [${item.sku}]`;
  return text;
}
