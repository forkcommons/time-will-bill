import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/ai", load: () => import("./Assistant.tsx") },
  { path: "/settings/ai", permission: "manage_settings", load: () => import("./Settings.tsx") },
];

export const menu: Area["menu"] = [
  { id: "ai_helper", group: "more", label: msg("AI Helper"), to: "/ai" },
];

export const commands: Area["commands"] = [];

export const widgets: Area["widgets"] = [
  { id: "ai.helper", slot: "dashboard", label: msg("AI Helper"), order: 20, load: () => import("./HelperCard.tsx") },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "ai",
    title: msg("AI Helper"),
    intro: msg("Choose the AI service, the model and the key. Off until you turn it on."),
    scope: "office",
    path: "/api/v1/settings/ai",
    permission: "manage_settings",
    fields: () => [
      { name: "ai_enabled", label: t("AI helper"), type: "switch", help: t("Off until you turn it on.") },
      { name: "ai_provider", label: t("AI provider"), type: "text" },
      { name: "ai_base_url", label: t("AI server address"), type: "text" },
      { name: "ai_model", label: t("AI model"), type: "text" },
      { name: "ai_api_key", label: t("AI API key"), type: "password" },
      { name: "ai_routing_strategy", label: t("AI routing strategy"), type: "text" },
      { name: "ai_timeout_seconds", label: t("AI timeout in seconds"), type: "number" },
      { name: "ai_context_limit", label: t("Context limit"), type: "number" },
      { name: "ai_system_prompt", label: t("System prompt"), type: "textarea" },
      { name: "allow_private_addresses", label: t("Allow addresses in your own network"), type: "switch" },
    ],
  },
];
