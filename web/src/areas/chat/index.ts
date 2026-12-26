import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "team_chat";

export const routes: Area["routes"] = [
  { path: "/chat", module, load: () => import("./Workspace.tsx") },
  { path: "/chat/channels/:id", module, sample: "/chat/channels/1", load: () => import("./Workspace.tsx") },
];

export const menu: Area["menu"] = [
  { id: "team_chat", group: "team", label: msg("Team Chat"), to: "/chat", module },
];

export const commands: Area["commands"] = [];

export const widgets: Area["widgets"] = [
  { id: "team_chat_widget", slot: "topbar-notices", label: msg("Chat"), order: 10, module, load: () => import("./ChatWidget.tsx") },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "chat",
    title: msg("Team Chat"),
    intro: msg("Choose what the Team Chat shows you."),
    scope: "you",
    path: "/api/v1/settings/chat",
    fields: () => [
      {
        name: "ui_show_team_chat",
        label: t("Show Team Chat in the menu"),
        type: "switch",
      },
    ],
  },
];
