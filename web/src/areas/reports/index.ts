import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "reports";
const analytics = "analytics";

export const routes: Area["routes"] = [
  { path: "/reports", module, load: () => import("./Reports.tsx") },
  { path: "/reports/time", module, load: () => import("./TimeReport.tsx") },
  { path: "/reports/uninvoiced", module, load: () => import("./Uninvoiced.tsx") },
  { path: "/reports/receivables", module, load: () => import("./Receivables.tsx") },
  { path: "/reports/profit", module, load: () => import("./Profit.tsx") },
  { path: "/reports/project", module, load: () => import("./ProjectReport.tsx") },
  { path: "/reports/user", module, load: () => import("./UserReport.tsx") },
  { path: "/reports/tasks", module, load: () => import("./TaskReport.tsx") },
  { path: "/reports/time-entries", module, load: () => import("./TimeEntries.tsx") },
  { path: "/reports/unpaid-hours", module, load: () => import("./UnpaidHours.tsx") },
  { path: "/reports/summary", module, load: () => import("./Summary.tsx") },
  { path: "/reports/week-in-review", module, load: () => import("./WeekInReview.tsx") },
  { path: "/reports/estimates-vs-actuals", module, load: () => import("./Estimates.tsx") },
  { path: "/reports/comparison", module, load: () => import("./Comparison.tsx") },
  { path: "/analytics", module: analytics, load: () => import("./Analytics.tsx") },
];

export const menu: Area["menu"] = [
  { id: "reports", group: "reports", label: msg("Reports"), to: "/reports", module },
  { id: "analytics", group: "reports", label: msg("Analytics"), to: "/analytics", module: analytics },
];

export const commands: Area["commands"] = [
  { id: "reports.goto", label: msg("Go to Reports"), keys: "g r", to: "/reports", module },
  { id: "analytics.goto", label: msg("Go to Analytics"), to: "/analytics", module: analytics },
];
