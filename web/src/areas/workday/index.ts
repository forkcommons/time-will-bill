import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "workday";
const admin = "admin";

export const routes: Area["routes"] = [
  { path: "/workday", module, load: () => import("./History.tsx") },
  { path: "/workday/violations", module, load: () => import("./Violations.tsx") },
  { path: "/workday/corrections", permission: admin, module, load: () => import("./AdminCorrections.tsx") },
  { path: "/workday/violations-admin", permission: admin, module, load: () => import("./AdminViolations.tsx") },
];

export const menu: Area["menu"] = [
  { id: "workday", group: "time", label: msg("Workday"), to: "/workday", module },
  { id: "attendance_corrections", group: "office", label: msg("Attendance corrections"), to: "/workday/corrections", permission: admin, module },
  { id: "working_time_reviews", group: "office", label: msg("Working time reviews"), to: "/workday/violations-admin", permission: admin, module },
];

export const commands: Area["commands"] = [
  { id: "workday.go", label: msg("Go to Workday"), keys: "g w", to: "/workday", module },
  { id: "workday.violations", label: msg("Go to Working time limits"), to: "/workday/violations", module },
  { id: "workday.corrections", label: msg("Go to Attendance corrections"), to: "/workday/corrections", permission: admin, module },
  { id: "workday.reviews", label: msg("Go to Working time reviews"), to: "/workday/violations-admin", permission: admin, module },
];

export const widgets: Area["widgets"] = [
  { id: "workday", slot: "dashboard", label: msg("Workday"), module, load: () => import("./Widget.tsx") },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "workday",
    title: msg("Workday reminders"),
    intro: msg("Choose when the program reminds you about your workday."),
    scope: "you",
    path: "/api/v1/settings/workday",
    fields: () => [
      { name: "smart_notify_break_reminder", label: t("Remind me to take a break"), type: "switch" },
      { name: "smart_notify_break_interval_minutes", label: t("Break reminder every minutes"), type: "number", required: true, help: t("A number from 15 to 240.") },
      { name: "smart_notify_missed_clock_in", label: t("Tell me when I have not started my workday"), type: "switch" },
      { name: "smart_notify_missed_clock_in_at", label: t("Time of the reminder to start my workday"), type: "text", placeholder: t("09:30"), help: t("HH:MM. Leave empty for 09:30.") },
      { name: "notification_missed_clock_in", label: t("Email me when I have not started my workday"), type: "switch" },
    ],
  },
  {
    id: "workday_breaks",
    title: msg("Break rules for time entries"),
    intro: msg("How long a break the manual time entry suggests after hours of work."),
    scope: "office",
    path: "/api/v1/settings/workday_breaks",
    permission: "manage_settings",
    fields: () => [
      { name: "break_after_hours_1", label: t("Default break 1: after hours"), type: "number", required: true },
      { name: "break_minutes_1", label: t("Default break 1: minutes"), type: "number", required: true },
      { name: "break_after_hours_2", label: t("Default break 2: after hours"), type: "number", required: true },
      { name: "break_minutes_2", label: t("Default break 2: minutes"), type: "number", required: true },
    ],
  },
];
