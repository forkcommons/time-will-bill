import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "payments";

export const routes: Area["routes"] = [
  { path: "/payments/reconciliation", module, permission: "admin", load: () => import("./Reconciliation.tsx") },
  { path: "/payments/reconciliation/upload", module, permission: "admin", load: () => import("./Upload.tsx") },
];

export const menu: Area["menu"] = [
  { id: "bank_reconciliation", group: "money", label: msg("Bank Reconciliation"), to: "/payments/reconciliation", module, permission: "admin" },
];

export const commands: Area["commands"] = [];
