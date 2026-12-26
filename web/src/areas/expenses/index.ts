import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "expenses";
const approver = ["view_all_time_entries", "approve_expenses"];

export const routes: Area["routes"] = [
  { path: "/expenses", load: () => import("./List.tsx") },
  { path: "/expenses/new", load: () => import("./Create.tsx") },
  { path: "/expenses/approvals", permission: approver, load: () => import("./Approvals.tsx") },
  { path: "/expenses/dashboard", load: () => import("./Dashboard.tsx") },
  { path: "/expenses/scan", load: () => import("./Scan.tsx") },
  { path: "/expenses/:id", sample: "/expenses/1", load: () => import("./Detail.tsx") },
  { path: "/expenses/:id/edit", sample: "/expenses/1/edit", load: () => import("./Edit.tsx") },
  {
    path: "/expense-categories",
    permission: "expense_categories.view",
    load: () => import("./Categories.tsx"),
  },
  {
    path: "/expense-categories/new",
    permission: "expense_categories.create",
    load: () => import("./CategoryEdit.tsx"),
  },
  {
    path: "/expense-categories/:id",
    permission: "expense_categories.view",
    sample: "/expense-categories/1",
    load: () => import("./CategoryDetail.tsx"),
  },
  {
    path: "/expense-categories/:id/edit",
    permission: "expense_categories.update",
    sample: "/expense-categories/1/edit",
    load: () => import("./CategoryEdit.tsx"),
  },
];

export const menu: Area["menu"] = [
  { id: "expenses", group: "money", label: msg("Expenses"), to: "/expenses", module },
  {
    id: "expense_approvals",
    group: "money",
    label: msg("Expense Approvals"),
    to: "/expenses/approvals",
    module,
    permission: approver,
  },
  {
    id: "expense_categories",
    group: "office",
    label: msg("Expense Categories"),
    to: "/expense-categories",
    module,
    permission: "expense_categories.view",
  },
];

export const commands: Area["commands"] = [
  { id: "expenses.new", label: msg("New Expense"), keys: "c e", to: "/expenses/new" },
  { id: "expenses.goto", label: msg("Go to Expenses"), to: "/expenses" },
  { id: "expenses.scan", label: msg("Scan Receipt"), to: "/expenses/scan" },
  { id: "expenses.dashboard", label: msg("Expense Dashboard"), to: "/expenses/dashboard" },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "expenses",
    title: msg("Expenses"),
    intro: msg("Choose what the expenses pages show you"),
    scope: "you",
    path: "/api/v1/settings/expenses",
    fields: () => [
      {
        name: "ui_show_expenses",
        label: t("Show Expenses in the menu"),
        type: "switch",
      },
    ],
  },
];
