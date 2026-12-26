// Pieces that the budget screens share.
import { Badge, t, type Tone } from "../../kit";

export const budgetsApi = "/api/v1/budgets";
export const alertsApi = "/api/budget/alerts";

export const statusLabel = (status: string): string => {
  switch (status) {
    case "over_budget":
      return t("Over Budget");
    case "critical":
      return t("Critical");
    case "warning":
      return t("Warning");
    default:
      return t("Healthy");
  }
};

export const statusTone = (status: string): Tone => {
  switch (status) {
    case "over_budget":
      return "bad";
    case "critical":
      return "bad";
    case "warning":
      return "warn";
    default:
      return "good";
  }
};

export const alertLevelLabel = (level: string): string => {
  switch (level) {
    case "critical":
      return t("Critical");
    case "warning":
      return t("Warning");
    default:
      return t("Info");
  }
};

export const alertTone = (level: string): Tone => {
  switch (level) {
    case "critical":
      return "bad";
    case "warning":
      return "warn";
    default:
      return "info";
  }
};

export function StatusBadge({ status }: { status: string }) {
  return <Badge tone={statusTone(status)}>{statusLabel(status)}</Badge>;
}

export function AlertLevelBadge({ level }: { level: string }) {
  return <Badge tone={alertTone(level)}>{alertLevelLabel(level)}</Badge>;
}

export const alertTypeLabel = (type: string): string => {
  switch (type) {
    case "warning_80":
      return t("80% Budget Warning");
    case "warning_100":
      return t("Budget Limit Reached");
    case "over_budget":
      return t("Over Budget");
    case "hours_warning_80":
      return t("80% Hours Budget Warning");
    case "hours_warning_100":
      return t("Hours Budget Limit Reached");
    case "hours_over_budget":
      return t("Over Hours Budget");
    default:
      return type;
  }
};
