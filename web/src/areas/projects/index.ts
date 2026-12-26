import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "projects";

export const routes: Area["routes"] = [
  { path: "/projects", load: () => import("./List.tsx") },
  { path: "/projects/new", load: () => import("./Create.tsx") },
  { path: "/projects/:id", sample: "/projects/1", load: () => import("./Detail.tsx") },
  { path: "/projects/:id/edit", sample: "/projects/1/edit", load: () => import("./Edit.tsx") },
  { path: "/projects/:id/archive", sample: "/projects/1/archive", load: () => import("./Archive.tsx") },
  { path: "/projects/:id/health", sample: "/projects/1/health", load: () => import("./Health.tsx") },
  { path: "/projects/:id/dashboard", sample: "/projects/1/dashboard", load: () => import("./Dashboard.tsx") },
  { path: "/projects/:id/costs", sample: "/projects/1/costs", load: () => import("./Costs.tsx") },
  { path: "/projects/:id/goods", sample: "/projects/1/goods", load: () => import("./Goods.tsx") },
  { path: "/projects/:id/rates", sample: "/projects/1/rates", load: () => import("./Rates.tsx") },
  { path: "/projects/:id/time-entries", sample: "/projects/1/time-entries", load: () => import("./Entries.tsx") },
  { path: "/projects/:id/reprice", sample: "/projects/1/reprice", load: () => import("./Reprice.tsx") },
];

export const menu: Area["menu"] = [{ id: "projects", group: "work", label: msg("Projects"), to: "/projects", module }];

export const commands: Area["commands"] = [
  { id: "projects.new", label: msg("New Project"), keys: "c p", to: "/projects/new", module },
  { id: "projects.goto", label: msg("Go to Projects"), keys: "g p", to: "/projects", module },
];
