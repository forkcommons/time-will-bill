import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "invoices";
const approvals = "invoice_approvals";

export const routes: Area["routes"] = [
  { path: "/invoices", module, load: () => import("./List.tsx") },
  { path: "/invoices/new", module, load: () => import("./New.tsx") },
  { path: "/invoices/:id", module, sample: "/invoices/1", load: () => import("./Detail.tsx") },
  { path: "/invoices/:id/step-1", module, sample: "/invoices/1/step-1", load: () => import("./StepOne.tsx") },
  { path: "/invoice-approvals", module: approvals, load: () => import("./Approvals.tsx") },
];

export const menu: Area["menu"] = [
  { id: "invoices", group: "money", label: msg("Invoices"), to: "/invoices", module },
  { id: "invoice_approvals", group: "money", label: msg("Invoice Approvals"), to: "/invoice-approvals", module: approvals },
];

export const commands: Area["commands"] = [
  { id: "goto-invoices", label: msg("Go to Invoices"), keys: "g i", to: "/invoices", module },
  { id: "new-invoice", label: msg("New Invoice"), keys: "c i", to: "/invoices/new", module },
];
