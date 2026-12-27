import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "custom_reports";

export const routes: Area["routes"] = [
  { path: "/reports/builder", module, load: () => import("./Builder.tsx") },
  { path: "/reports/builder/saved", module, load: () => import("./SavedViews.tsx") },
  { path: "/reports/builder/:id", module, sample: "/reports/builder/1", load: () => import("./View.tsx") },
  { path: "/reports/builder/:id/edit", module, sample: "/reports/builder/1/edit", load: () => import("./Builder.tsx") },
];

export const publicRoutes: Area["publicRoutes"] = [
  { path: "/reports/shared/:token", sample: "/reports/shared/demo-token", load: () => import("./SharedView.tsx") },
];

export const menu: Area["menu"] = [
  { id: "custom_reports", group: "reports", label: msg("Report Builder"), to: "/reports/builder", module },
  { id: "saved_views", group: "reports", label: msg("Saved Views"), to: "/reports/builder/saved", module },
];

export const commands: Area["commands"] = [
  { id: "ownreports.new", label: msg("New Custom Report"), to: "/reports/builder", module },
];
