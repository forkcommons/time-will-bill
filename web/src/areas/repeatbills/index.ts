import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "recurring_invoices";
const permission = "create_invoices";

export const routes: Area["routes"] = [
  { path: "/recurring-invoices", module, permission, load: () => import("./List.tsx") },
  { path: "/recurring-invoices/new", module, permission, load: () => import("./Create.tsx") },
  { path: "/recurring-invoices/:id", module, permission, sample: "/recurring-invoices/1", load: () => import("./Detail.tsx") },
  { path: "/recurring-invoices/:id/edit", module, permission, sample: "/recurring-invoices/1/edit", load: () => import("./Edit.tsx") },
];

export const menu: Area["menu"] = [
  { id: "recurring_invoices", group: "money", label: msg("Recurring Invoices"), to: "/recurring-invoices", module, permission },
];

export const commands: Area["commands"] = [
  { id: "recurring_invoices.new", label: msg("New Recurring Invoice"), keys: "c r", to: "/recurring-invoices/new", module, permission },
];
