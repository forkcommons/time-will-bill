import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";
import { lookFields, notificationFields, officeFields } from "./pages.ts";
import { diagnosticsPage, networkPage } from "./corePages.ts";

export const routes: Area["routes"] = [
  { path: "/admin", permission: "manage_settings", load: () => import("./Admin.tsx") },
  { path: "/settings/office", permission: "manage_settings", load: () => import("./Office.tsx") },
  { path: "/settings/network", permission: "admin", load: () => import("./Network.tsx") },
  { path: "/settings/diagnostics", permission: "admin", load: () => import("./Diagnostics.tsx") },
  { path: "/settings/modules", permission: "manage_settings", load: () => import("./Modules.tsx") },
  { path: "/settings/email", permission: "manage_settings", load: () => import("./Email.tsx") },
  { path: "/settings/email-templates", permission: "manage_settings", load: () => import("./Templates.tsx") },
  { path: "/settings/email-templates/new", permission: "manage_settings", load: () => import("./TemplateNew.tsx") },
  { path: "/settings/email-templates/:id", sample: "/settings/email-templates/1", permission: "manage_settings", load: () => import("./TemplateView.tsx") },
  { path: "/settings/email-templates/:id/edit", sample: "/settings/email-templates/1/edit", permission: "manage_settings", load: () => import("./TemplateEdit.tsx") },
  { path: "/settings/system", permission: "view_system_info", load: () => import("./System.tsx") },
  { path: "/settings/clear-cache", permission: "manage_settings", load: () => import("./ClearCache.tsx") },
  { path: "/settings/look", load: () => import("./Look.tsx") },
  { path: "/settings/notifications", load: () => import("./Notifications.tsx") },
  { path: "/about", load: () => import("./About.tsx") },
  { path: "/help", load: () => import("./Help.tsx") },
];

export const menu: Area["menu"] = [
  { id: "admin", group: "office", label: msg("Admin"), to: "/admin", permission: "manage_settings" },
  { id: "settings", group: "office", label: msg("Settings"), to: "/settings/office", permission: "manage_settings" },
  { id: "modules", group: "office", label: msg("Modules"), to: "/settings/modules", permission: "manage_settings" },
  { id: "email", group: "office", label: msg("Email"), to: "/settings/email", permission: "manage_settings" },
  { id: "email_templates", group: "office", label: msg("Email templates"), to: "/settings/email-templates", permission: "manage_settings" },
  { id: "system_info", group: "office", label: msg("System"), to: "/settings/system", permission: "view_system_info" },
  { id: "clear_cache", group: "office", label: msg("Clear cache"), to: "/settings/clear-cache", permission: "manage_settings" },
  { id: "help", group: "more", label: msg("Help"), to: "/help" },
  { id: "about", group: "more", label: msg("About"), to: "/about" },
];

export const commands: Area["commands"] = [
  { id: "settings.go", label: msg("Go to settings"), keys: "g s", to: "/settings/office", permission: "manage_settings" },
  { id: "settings.modules", label: msg("Go to modules"), to: "/settings/modules", permission: "manage_settings" },
  { id: "settings.email", label: msg("Go to email settings"), to: "/settings/email", permission: "manage_settings" },
  { id: "settings.system", label: msg("Go to the system page"), to: "/settings/system", permission: "view_system_info" },
];

export const settingsPages: Area["settingsPages"] = [
  { id: "notifications", title: msg("Notifications"), intro: msg("Choose which mails the program sends you."), scope: "you", path: "/api/v1/settings/notifications", fields: notificationFields },
  { id: "look", title: msg("Look"), intro: msg("Choose the theme, the accent colour and the size of the letters."), scope: "you", path: "/api/v1/settings/look", fields: lookFields },
  networkPage,
  diagnosticsPage,
];

// Kept so that the office screen can build its first tab with the current time zone and currency.
export { officeFields };
