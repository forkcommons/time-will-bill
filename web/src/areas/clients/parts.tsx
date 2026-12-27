// Pieces that the screens of this area share.
import { Badge, t, type Tone } from "../../kit";
import type { ClientStatus } from "./types/index.ts";

export const clientsApi = "/api/v1/clients";
export const contactsApi = "/api/v1/contacts";
export const notesApi = "/api/v1/client-notes";
export const templatesApi = "/api/v1/communication-templates";

export const statusTone: Record<ClientStatus, Tone> = { active: "good", inactive: "neutral", archived: "neutral" };

export function statusLabel(status: string): string {
  return status === "active" ? t("Active") : status === "archived" ? t("Archived") : t("Inactive");
}

export function StatusBadge({ status }: { status: ClientStatus }) {
  return <Badge tone={statusTone[status]}>{statusLabel(status)}</Badge>;
}

export const statusOptions = () => [
  { value: "active", label: t("Active") },
  { value: "inactive", label: t("Inactive") },
];

export const contactRoles = () => [
  { value: "contact", label: t("Contact") },
  { value: "primary", label: t("Primary") },
  { value: "billing", label: t("Billing") },
  { value: "technical", label: t("Technical") },
];

export const communicationTypes = () => [
  { value: "email", label: t("Email") },
  { value: "call", label: t("Call") },
  { value: "meeting", label: t("Meeting") },
  { value: "note", label: t("Note") },
  { value: "message", label: t("Message") },
];

export const directions = () => [
  { value: "outbound", label: t("Outbound") },
  { value: "inbound", label: t("Inbound") },
];

export const communicationStatuses = () => [
  { value: "completed", label: t("Completed") },
  { value: "pending", label: t("Pending") },
  { value: "scheduled", label: t("Scheduled") },
  { value: "cancelled", label: t("Cancelled") },
];

export const labelOf = (options: { value: string; label: string }[], value: string | null | undefined) =>
  options.find((o) => o.value === value)?.label ?? value ?? "";
