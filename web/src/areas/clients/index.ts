import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "clients";
const contactsModule = "contacts";
const viewClients = [
  "view_clients",
  "view_all_clients",
  "view_own_clients",
  "create_clients",
  "edit_clients",
  "edit_all_clients",
  "edit_own_clients",
];

export const routes: Area["routes"] = [
  { path: "/clients", module, permission: viewClients, load: () => import("./List.tsx") },
  { path: "/clients/new", module, permission: "create_clients", load: () => import("./Create.tsx") },
  { path: "/clients/:id", module, permission: viewClients, sample: "/clients/1", load: () => import("./Detail.tsx") },
  { path: "/clients/:id/edit", module, permission: ["edit_clients", "edit_all_clients", "edit_own_clients"], sample: "/clients/1/edit", load: () => import("./Edit.tsx") },
  { path: "/clients/:id/messages", module, permission: viewClients, sample: "/clients/1/messages", load: () => import("./Messages.tsx") },
  { path: "/contacts/:id", module: contactsModule, permission: viewClients, sample: "/contacts/1", load: () => import("./Contact.tsx") },
  { path: "/communication-templates", module: contactsModule, permission: viewClients, load: () => import("./Templates.tsx") },
];

export const menu: Area["menu"] = [
  { id: "clients", group: "work", label: msg("Clients"), to: "/clients", module, permission: viewClients },
  { id: "contacts", group: "work", label: msg("Contacts"), to: "/clients", module: contactsModule, permission: viewClients },
];

export const commands: Area["commands"] = [
  { id: "goto-clients", label: msg("Go to Clients"), to: "/clients", module, permission: viewClients },
  { id: "create_client", label: msg("Create new client"), keys: "c c", to: "/clients/new", module, permission: "create_clients" },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "contacts",
    title: msg("Contacts"),
    intro: msg("Choose what the menu shows."),
    scope: "you",
    path: "/api/v1/settings/contacts",
    fields: () => [{ name: "ui_show_contacts", label: t("Show Contacts in the menu"), type: "switch" }],
  },
];
