import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const manage = "manage_settings";

export const routes: Area["routes"] = [
  { path: "/bill-design", permission: manage, load: () => import("./Look.tsx") },
  { path: "/bill-design/designer", permission: manage, load: () => import("./Designer.tsx") },
  { path: "/bill-design/templates", permission: manage, load: () => import("./Templates.tsx") },
  { path: "/bill-design/templates/new", permission: manage, load: () => import("./TemplateEdit.tsx") },
  { path: "/bill-design/templates/:id", sample: "/bill-design/templates/1", permission: manage, load: () => import("./TemplateEdit.tsx") },
  { path: "/bill-design/code", permission: manage, load: () => import("./CodeEditor.tsx") },
];

export const menu: Area["menu"] = [
  { id: "invoice_templates", group: "office", label: msg("Bill design"), to: "/bill-design", permission: manage },
];

export const commands: Area["commands"] = [
  { id: "bill_design.open", label: msg("Go to Bill design"), to: "/bill-design", permission: manage },
  { id: "bill_design.designer", label: msg("Open the Bill designer"), to: "/bill-design/designer", permission: manage },
];
