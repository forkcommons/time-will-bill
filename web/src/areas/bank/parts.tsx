import { t } from "../../kit";

export const bankApi = "/api/v1/bank";

export const matchStatuses = () => [
  { id: "pending", label: t("Pending") },
  { id: "matched", label: t("Matched") },
  { id: "ignored", label: t("Ignored") },
];

export const statusWord = (status: string) => matchStatuses().find((s) => s.id === status)?.label ?? status;
