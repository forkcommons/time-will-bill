import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const admin = "admin";

export const routes: Area["routes"] = [
  { path: "/time-off", load: () => import("./TimeOff.tsx") },
  { path: "/time-off/new", load: () => import("./NewRequest.tsx") },
  { path: "/time-off/:id", sample: "/time-off/1", load: () => import("./RequestDetail.tsx") },
  { path: "/time-off/leave-types", permission: admin, load: () => import("./LeaveTypes.tsx") },
  { path: "/time-off/leave-types/new", permission: admin, load: () => import("./LeaveTypeForm.tsx") },
  { path: "/time-off/leave-types/:id/edit", permission: admin, sample: "/time-off/leave-types/1/edit", load: () => import("./LeaveTypeForm.tsx") },
  { path: "/time-off/holidays", permission: admin, load: () => import("./Holidays.tsx") },
];

export const menu: Area["menu"] = [{ id: "time_off", group: "team", label: msg("Time off"), to: "/time-off" }];

export const commands: Area["commands"] = [
  { id: "time_off.new", label: msg("New time-off request"), keys: "c t", to: "/time-off/new" },
  { id: "time_off.leave_types", label: msg("Leave types"), to: "/time-off/leave-types", permission: admin },
  { id: "time_off.holidays", label: msg("Holidays"), to: "/time-off/holidays", permission: admin },
];
