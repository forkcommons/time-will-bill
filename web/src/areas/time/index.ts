import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const timer = "timer";
const timesheet = "timesheet";

export const routes: Area["routes"] = [
  { path: "/timer", module: timer, load: () => import("./Timer.tsx") },
  { path: "/focus", module: timer, load: () => import("./Focus.tsx") },
  { path: "/timer/manual", module: timer, load: () => import("./Manual.tsx") },
  { path: "/timer/bulk", module: timer, load: () => import("./Bulk.tsx") },
  { path: "/timer/calendar", module: timesheet, load: () => import("./TimesheetWeek.tsx") },
  { path: "/time-entries", module: timer, load: () => import("./Entries.tsx") },
  { path: "/time-entries/:id", module: timer, sample: "/time-entries/1", load: () => import("./EntryView.tsx") },
  { path: "/time-entries/:id/edit", module: timer, sample: "/time-entries/1/edit", load: () => import("./EntryEdit.tsx") },
  { path: "/timesheet", module: timesheet, load: () => import("./TimesheetDay.tsx") },
  { path: "/timesheet/week", module: timesheet, load: () => import("./TimesheetWeek.tsx") },
  { path: "/approvals", module: "time_approvals", load: () => import("./Approvals.tsx") },
];

export const menu: Area["menu"] = [
  { id: "timer", group: "time", label: msg("Timer"), to: "/timer", module: timer },
  { id: "manual_entry", group: "time", label: msg("Log Time"), to: "/timer/manual", module: timer },
  { id: "time_entries", group: "time", label: msg("Time Entries"), to: "/time-entries", module: timer },
  { id: "timesheet", group: "time", label: msg("Timesheet"), to: "/timesheet", module: timesheet },
  { id: "focus", group: "time", label: msg("Focus"), to: "/focus", module: timer },
  { id: "time_approvals", group: "time", label: msg("Time Approvals"), to: "/approvals", module: "time_approvals" },
];

export const commands: Area["commands"] = [
  { id: "start-timer", label: msg("Start Timer"), to: "/timer", module: timer },
  { id: "new-time-entry", label: msg("New Time Entry"), keys: "c t", to: "/timer/manual", module: timer },
  { id: "goto-time-entries", label: msg("Go to Time Entries"), to: "/time-entries", module: timer },
  { id: "goto-timesheet", label: msg("Go to Timesheet"), to: "/timesheet", module: timesheet },
  { id: "goto-focus", label: msg("Go to Focus"), to: "/focus", module: timer },
];

export const widgets: Area["widgets"] = [
  { id: "time.timer", slot: "topbar-timer", label: msg("Timer"), load: () => import("./TimerWidget.tsx") },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "time",
    title: msg("Timer and rounding"),
    intro: msg("Your rounding, timer notes and long timer reminders."),
    scope: "you",
    path: "/api/v1/settings/time",
    fields: () => [
      { name: "expand_time_entry_details", label: t("Show the details of time entries"), type: "switch" },
      { name: "smart_notify_long_timer", label: t("Tell me about a long running timer"), type: "switch" },
      { name: "time_rounding_enabled", label: t("Round my time entries"), type: "switch" },
      {
        name: "time_rounding_method",
        label: t("How to round my time"),
        type: "choice",
        options: [
          { value: "nearest", label: t("Round to nearest") },
          { value: "up", label: t("Always round up") },
          { value: "down", label: t("Always round down") },
          { value: "boundary", label: t("Round start/end to boundaries") },
        ],
      },
      {
        name: "time_rounding_minutes",
        label: t("Round to minutes"),
        type: "choice",
        options: [
          { value: "1", label: t("No rounding / use system default") },
          { value: "5", label: t("5 minutes") },
          { value: "10", label: t("10 minutes") },
          { value: "15", label: t("15 minutes") },
          { value: "30", label: t("30 minutes") },
          { value: "60", label: t("1 hour") },
        ],
      },
      {
        name: "time_rounding_minimum_minutes",
        label: t("Shortest entry in minutes"),
        type: "choice",
        options: [
          { value: "0", label: t("No minimum") },
          { value: "5", label: t("5 minutes") },
          { value: "10", label: t("10 minutes") },
          { value: "15", label: t("15 minutes") },
          { value: "30", label: t("30 minutes") },
          { value: "60", label: t("1 hour") },
        ],
      },
    ],
  },
];
