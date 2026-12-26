// Shared parts of the stock screens.
import { useQuery } from "@tanstack/react-query";
import { api, Badge, Data, LinkButton, t, type Tone } from "../../kit";
import type { ItemSearchRow } from "./types/index.ts";

export const itemsApi = "/api/v1/inventory/items";
export const warehousesApi = "/api/v1/inventory/warehouses";
export const levelsApi = "/api/v1/inventory/stock-levels";
export const movementsApi = "/api/v1/inventory/movements";
export const transfersApi = "/api/v1/inventory/transfers";
export const suppliersApi = "/api/v1/inventory/suppliers";
export const ordersApi = "/api/v1/inventory/purchase-orders";
export const reservationsApi = "/api/v1/inventory/reservations";
export const reportsApi = "/api/v1/inventory/reports";

export interface Choices {
  categories: string[];
  currencies: string[];
  items: ItemSearchRow[];
  suppliers: { id: number; code: string; name: string }[];
  warehouses: { id: number; code: string; name: string }[];
  projects: { id: number; name: string }[];
}

export function useChoices() {
  return useQuery({ queryKey: ["stock", "choices"], queryFn: () => api.get<Choices>("/api/v1/inventory/choices") });
}

export function ActiveBadge({ active }: { active: boolean }) {
  return <Badge tone={active ? "good" : "neutral"}>{active ? t("Active") : t("Inactive")}</Badge>;
}

const MOVEMENT_LABELS: Record<string, string> = {
  adjustment: "Adjustment",
  transfer: "Transfer",
  sale: "Sale",
  rent: "Rent",
  purchase: "Purchase",
  return: "Return",
  waste: "Waste",
  devaluation: "Devaluation",
};

export function movementLabel(type: string): string {
  const label = MOVEMENT_LABELS[type];
  return label ? t(label) : type;
}

export function MovementBadge({ type, devalued }: { type: string; devalued?: boolean }) {
  return (
    <span className="row">
      <Badge tone="neutral">{movementLabel(type)}</Badge>
      {devalued && <Badge tone="warn">{t("Devalued")}</Badge>}
    </span>
  );
}

export function poStatusLabel(status: string): string {
  switch (status) {
    case "draft":
      return t("Draft");
    case "sent":
      return t("Sent");
    case "confirmed":
      return t("Confirmed");
    case "received":
      return t("Received");
    case "cancelled":
      return t("Cancelled");
    default:
      return status;
  }
}

export function PoStatusBadge({ status }: { status: string }) {
  const tone: Tone = status === "received" ? "good" : status === "sent" ? "info" : status === "confirmed" ? "warn" : status === "cancelled" ? "bad" : "neutral";
  return <Badge tone={tone}>{poStatusLabel(status)}</Badge>;
}

export function ReservationBadge({ status }: { status: string }) {
  const label =
    status === "reserved" ? t("Reserved") : status === "fulfilled" ? t("Fulfilled") : status === "cancelled" ? t("Cancelled") : status === "expired" ? t("Expired") : status;
  const tone: Tone = status === "reserved" ? "info" : status === "fulfilled" ? "good" : status === "expired" ? "warn" : "neutral";
  return <Badge tone={tone}>{label}</Badge>;
}

/** Links to the other stock pages, so every page stays one click away. */
export function StockNav() {
  return (
    <div className="row">
      <LinkButton to="/inventory" small>{t("Stock Items")}</LinkButton>
      <LinkButton to="/inventory/stock-levels" small>{t("Stock Levels")}</LinkButton>
      <LinkButton to="/inventory/movements" small>{t("Stock Movements")}</LinkButton>
      <LinkButton to="/inventory/adjustments" small>{t("Adjustments")}</LinkButton>
      <LinkButton to="/inventory/transfers" small>{t("Transfers")}</LinkButton>
      <LinkButton to="/inventory/reservations" small>{t("Reservations")}</LinkButton>
      <LinkButton to="/inventory/suppliers" small>{t("Suppliers")}</LinkButton>
      <LinkButton to="/inventory/warehouses" small>{t("Warehouses")}</LinkButton>
      <LinkButton to="/inventory/purchase-orders" small>{t("Purchase Orders")}</LinkButton>
      <LinkButton to="/inventory/low-stock" small>{t("Low Stock")}</LinkButton>
      <LinkButton to="/inventory/reports" small>{t("Reports")}</LinkButton>
    </div>
  );
}

export function Name({ children }: { children: string | null | undefined }) {
  if (!children) return <span className="muted">—</span>;
  return <Data>{children}</Data>;
}

export function referenceLabel(type: string | null, id: number | null): string {
  if (!type && id === null) return "—";
  const label = type === "invoice" ? t("Invoice") : type === "quote" ? t("Quote") : type === "purchase_order" ? t("Purchase Order") : type === "project" ? t("Project") : type === "transfer" ? t("Transfer") : type === "invoice_extra_good" ? t("Invoice extra good") : type === "manual" ? t("Manual") : (type ?? "");
  return id === null ? label : `${label} #${id}`;
}

export const movementTypes = () =>
  ["adjustment", "transfer", "sale", "rent", "purchase", "return", "waste", "devaluation"].map((value) => ({ value, label: movementLabel(value) }));

export const referenceTypes = () =>
  ["invoice", "quote", "project", "manual", "purchase_order", "transfer"].map((value) => ({ value, label: referenceLabel(value, null) }));

export const poStatuses = () =>
  ["draft", "sent", "confirmed", "received", "cancelled"].map((value) => ({ value, label: poStatusLabel(value) }));

export const currencyChoices = (current?: string) => {
  const codes = ["EUR", "USD", "GBP", "CHF"];
  if (current && !codes.includes(current)) codes.push(current);
  return codes.map((code) => ({ value: code, label: code }));
};
