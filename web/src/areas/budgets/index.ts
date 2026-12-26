import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "budget_alerts";

export const routes: Area["routes"] = [
  { path: "/budgets", module, load: () => import("./Budgets.tsx") },
  { path: "/budgets/:id", module, sample: "/budgets/1", load: () => import("./BudgetDetail.tsx") },
];

export const menu: Area["menu"] = [
  { id: "budget_alerts", group: "money", label: msg("Budget Alerts"), to: "/budgets", module },
];

export const commands: Area["commands"] = [
  { id: "budgets.goto", label: msg("Go to Budget Alerts"), to: "/budgets", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "budgets",
    title: msg("Budget Alerts"),
    intro: msg("Choose what the budget pages show you"),
    scope: "you",
    path: "/api/v1/settings/budgets",
    fields: () => [
      {
        name: "ui_show_budget_alerts",
        label: t("Show Budget Alerts in the menu"),
        type: "switch",
      },
    ],
  },
];
