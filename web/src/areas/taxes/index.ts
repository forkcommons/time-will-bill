import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const permission = "admin";

export const routes: Area["routes"] = [
  { path: "/tax-rules", permission, load: () => import("./List.tsx") },
  { path: "/tax-rules/new", permission, load: () => import("./Edit.tsx") },
  { path: "/tax-rules/:id", permission, sample: "/tax-rules/1", load: () => import("./Edit.tsx") },
];

export const menu: Area["menu"] = [{ id: "tax_rules", group: "office", label: msg("Tax rules"), to: "/tax-rules", permission }];

export const commands: Area["commands"] = [{ id: "tax_rules.new", label: msg("New tax rule"), to: "/tax-rules/new", permission }];
