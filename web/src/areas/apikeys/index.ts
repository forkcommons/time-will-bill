import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const permission = "manage_api_tokens";

export const routes: Area["routes"] = [
  { path: "/admin/api-tokens", permission, load: () => import("./List.tsx") },
  { path: "/admin/api-tokens/new", permission, load: () => import("./Create.tsx") },
];

export const menu: Area["menu"] = [
  { id: "api_tokens", group: "office", label: msg("API Tokens"), to: "/admin/api-tokens", permission },
];

export const commands: Area["commands"] = [
  { id: "apikeys.new", label: msg("New API Token"), keys: "c k", to: "/admin/api-tokens/new", permission },
];
