// Pieces that the screens of the projects area share.
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Badge, t, type Tone } from "../../kit";
import type { BillingType, CustomFieldDef, ProjectDetail, ProjectStatus } from "./types/index.ts";

export const projectsApi = "/api/v1/projects";

export const statusTone: Record<ProjectStatus, Tone> = { active: "good", inactive: "neutral", archived: "warn" };

export function statusLabel(status: ProjectStatus): string {
  if (status === "active") return t("Active");
  if (status === "inactive") return t("Inactive");
  return t("Archived");
}

export function StatusBadge({ status }: { status: ProjectStatus }) {
  return <Badge tone={statusTone[status]}>{statusLabel(status)}</Badge>;
}

export const statusFilters = (): { value: string; label: string }[] => [
  { value: "all", label: t("All") },
  { value: "active", label: t("Active") },
  { value: "inactive", label: t("Inactive") },
  { value: "archived", label: t("Archived") },
];

export const billingTypes = (): { value: BillingType; label: string }[] => [
  { value: "hourly", label: t("By the hour") },
  { value: "fixed", label: t("Fixed fee") },
  { value: "nonbillable", label: t("Not billable") },
];

export function billingLabel(type: BillingType): string {
  return billingTypes().find((b) => b.value === type)?.label ?? type;
}

export const billingTone: Record<BillingType, Tone> = { hourly: "info", fixed: "warn", nonbillable: "neutral" };

export function TypeBadge({ type }: { type: BillingType }) {
  return <Badge tone={billingTone[type]}>{billingLabel(type)}</Badge>;
}

export function useProject() {
  const { id = "" } = useParams();
  return useQuery({
    queryKey: ["projects", "one", id],
    queryFn: () => api.get<ProjectDetail>(`${projectsApi}/${encodeURIComponent(id)}`),
  });
}

export function useClients() {
  return useQuery({
    queryKey: ["projects", "clients"],
    queryFn: () => api.get<{ clients: { id: number; name: string; billable: boolean; default_hourly_rate: number | null }[] }>(`${projectsApi}/clients`),
  });
}

export function useCustomFields() {
  return useQuery({
    queryKey: ["projects", "custom-fields"],
    queryFn: () => api.get<{ custom_fields: CustomFieldDef[] }>(`${projectsApi}/custom-fields`),
  });
}

export function usePeople() {
  return useQuery({
    queryKey: ["projects", "people"],
    queryFn: () => api.get<{ people: { id: number; username: string; name: string }[] }>(`${projectsApi}/people`),
  });
}

export function useMembers(id: string | number) {
  return useQuery({
    queryKey: ["projects", "members", String(id)],
    queryFn: () => api.get<{ members: { user_id: number; username: string; full_name: string | null; role: string }[] }>(`${projectsApi}/${id}/members`),
  });
}
