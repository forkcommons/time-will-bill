import { t, type Field } from "../../kit";

export const targetField = (): Field => ({
  name: "target_hours",
  label: t("Target Hours"),
  type: "hours",
  required: true,
  help: t("How many hours do you want to work this week?"),
  presets: ["20", "30", "40", "50"].map((h) => ({ value: h, label: t("{hours} h", { hours: h }) })),
});

export const commonFields = (): Field[] => [
  { name: "exclude_weekends", label: t("Exclude weekends (5-day work week)"), type: "switch", help: t("If checked, the goal will only count Monday through Friday. Week ends on Friday instead of Sunday.") },
  { name: "notes", label: t("Notes"), type: "textarea", placeholder: t("Optional notes about your goal...") },
];

/** The same rule as the program: more than zero. */
export function checkTarget(value: unknown) {
  return Number(value) > 0 ? null : t("Please enter a valid target hours (greater than 0)");
}
