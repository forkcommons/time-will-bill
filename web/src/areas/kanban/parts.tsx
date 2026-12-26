// Pieces that the screens of the kanban area share.
import { t, type Tone } from "../../kit";

export const API = "/api/v1/kanban";
export const COLUMNS_API = `${API}/columns`;
export const TEMPLATES_API = `${API}/templates`;
export const OPTIONS_API = `${API}/options`;
export const BOARD_API = `${API}/board`;

export const colorOptions = (): { value: string; label: string }[] => [
  { value: "primary", label: t("Primary (Blue)") },
  { value: "secondary", label: t("Secondary (Gray)") },
  { value: "success", label: t("Success (Green)") },
  { value: "danger", label: t("Danger (Red)") },
  { value: "warning", label: t("Warning (Yellow)") },
  { value: "info", label: t("Info (Cyan)") },
  { value: "dark", label: t("Dark") },
];

export const colorLabel = (color: string): string =>
  colorOptions().find((o) => o.value === color)?.label ?? color;

export function colorTone(color: string): Tone {
  if (color === "success") return "good";
  if (color === "danger") return "bad";
  if (color === "warning") return "warn";
  if (color === "primary" || color === "info") return "info";
  return "neutral";
}

export const iconSuggestions = [
  "fas fa-circle",
  "fas fa-list-check",
  "fas fa-spinner",
  "fas fa-user-check",
  "fas fa-check-circle",
  "fas fa-ban",
  "fas fa-clock",
];
