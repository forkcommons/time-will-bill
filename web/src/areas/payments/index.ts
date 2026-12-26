import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "payments";

export const routes: Area["routes"] = [
  { path: "/payments", module, load: () => import("./List.tsx") },
  { path: "/payments/new", module, load: () => import("./Create.tsx") },
  { path: "/payments/:id", module, sample: "/payments/1", load: () => import("./Detail.tsx") },
  { path: "/payments/:id/edit", module, sample: "/payments/1/edit", load: () => import("./Edit.tsx") },
];

export const menu: Area["menu"] = [
  { id: "payments", group: "money", label: msg("Payments"), to: "/payments", module },
];

export const commands: Area["commands"] = [
  { id: "payments.new", label: msg("Record Payment"), to: "/payments/new", module },
];
