import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const permission = "manage_webhooks";

export const routes: Area["routes"] = [
  { path: "/admin/webhooks", permission, load: () => import("./List.tsx") },
  { path: "/admin/webhooks/new", permission, load: () => import("./Form.tsx") },
  { path: "/admin/webhooks/:id", permission, sample: "/admin/webhooks/1", load: () => import("./Detail.tsx") },
  { path: "/admin/webhooks/:id/edit", permission, sample: "/admin/webhooks/1/edit", load: () => import("./Form.tsx") },
];

export const menu: Area["menu"] = [
  { id: "webhooks", group: "office", label: msg("Webhooks"), to: "/admin/webhooks", permission },
];

export const commands: Area["commands"] = [
  { id: "webhooks.new", label: msg("New Webhook"), keys: "c w", to: "/admin/webhooks/new", permission },
];
