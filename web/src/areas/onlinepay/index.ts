import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "payment_gateways";
const manage = "manage_payment_gateways";

export const routes: Area["routes"] = [
  { path: "/payment-gateways", module, permission: manage, load: () => import("./List.tsx") },
  { path: "/payment-gateways/new", module, permission: manage, load: () => import("./Create.tsx") },
  { path: "/payment-gateways/payment-success/:invoice_id", module, sample: "/payment-gateways/payment-success/1", load: () => import("./Success.tsx") },
  { path: "/invoices/:id/pay", module, sample: "/invoices/1/pay", load: () => import("./Pay.tsx") },
];

export const menu: Area["menu"] = [
  { id: "payment_gateways", group: "money", label: msg("Payment Gateways"), to: "/payment-gateways", module, permission: manage },
];

export const commands: Area["commands"] = [];
