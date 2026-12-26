import { Badge, t } from "../../kit";
import type { Policy } from "./types/index.ts";

export const POLICIES = "/api/v1/reminder-policies";

export const LATE_FEE_TYPES = [
  { value: "", label: t("None") },
  { value: "fixed", label: t("Fixed amount") },
  { value: "percent_annual", label: t("Annual % interest") },
];

export function lateFeeLabel(type: string | null): string {
  if (type === "fixed") return t("Fixed amount");
  if (type === "percent_annual") return t("Annual % interest");
  return t("None");
}

export function ActiveBadge({ active }: { active: boolean }) {
  return <Badge tone={active ? "good" : "neutral"}>{active ? t("Active") : t("Inactive")}</Badge>;
}

export function levelsSummary(policy: Policy): string {
  return policy.levels.length === 1
    ? t("{count} level", { count: 1 })
    : t("{count} levels", { count: policy.levels.length });
}
