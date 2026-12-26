import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/comments", load: () => import("./Comments.tsx") },
  { path: "/settings/custom-fields", permission: "manage_settings", load: () => import("./CustomFields.tsx") },
  { path: "/settings/link-templates", permission: "manage_settings", load: () => import("./LinkTemplates.tsx") },
];

export const menu: Area["menu"] = [
  { id: "custom_fields", group: "office", label: msg("Custom Fields"), to: "/settings/custom-fields", permission: "manage_settings" },
  { id: "link_templates", group: "office", label: msg("Link Templates"), to: "/settings/link-templates", permission: "manage_settings" },
];

export const commands: Area["commands"] = [];
