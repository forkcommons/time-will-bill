import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const permission = "manage_api_tokens";

export const routes: Area["routes"] = [
  { path: "/admin/mcp", permission, load: () => import("./List.tsx") },
];

export const menu: Area["menu"] = [
  { id: "mcp", group: "office", label: msg("AI Helper Tools (MCP)"), to: "/admin/mcp", permission },
];

export const commands: Area["commands"] = [
  { id: "mcp.open", label: msg("AI Helper Tools (MCP)"), keys: "g m", to: "/admin/mcp", permission },
];
