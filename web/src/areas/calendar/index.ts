import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "calendar";

export const routes: Area["routes"] = [
  { path: "/calendar", module, load: () => import("./View.tsx") },
  { path: "/calendar/new", module, load: () => import("./EventForm.tsx") },
  { path: "/calendar/:id", module, sample: "/calendar/1", load: () => import("./EventDetail.tsx") },
  { path: "/calendar/:id/edit", module, sample: "/calendar/1/edit", load: () => import("./EventForm.tsx") },
];

export const menu: Area["menu"] = [
  { id: "calendar", group: "time", label: msg("Calendar"), to: "/calendar", module },
];

export const commands: Area["commands"] = [{ id: "goto-calendar", label: msg("Go to Calendar"), to: "/calendar", module }];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "calendar",
    title: msg("Calendar"),
    intro: msg("Choose your calendar colours and the view it opens in."),
    scope: "you",
    path: "/api/v1/settings/calendar",
    fields: () => [
      { name: "calendar_color_events", label: t("Event colour"), type: "color" },
      { name: "calendar_color_tasks", label: t("Task colour"), type: "color" },
      { name: "calendar_color_time_entries", label: t("Time entry colour"), type: "color" },
      {
        name: "calendar_default_view",
        label: t("Default calendar view"),
        type: "choice",
        options: [
          { value: "", label: t("Last view used") },
          { value: "day", label: t("Day") },
          { value: "week", label: t("Week") },
          { value: "month", label: t("Month") },
        ],
      },
    ],
  },
];
