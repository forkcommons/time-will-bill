import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "projects";

export const routes: Area["routes"] = [
  { path: "/projects", module, load: () => import("./List.tsx") },
  { path: "/projects/new", module, load: () => import("./Create.tsx") },
  { path: "/projects/:id", module, sample: "/projects/1", load: () => import("./Detail.tsx") },
  { path: "/projects/:id/edit", module, sample: "/projects/1/edit", load: () => import("./Edit.tsx") },
  { path: "/projects/:id/archive", module, sample: "/projects/1/archive", load: () => import("./Archive.tsx") },
  { path: "/projects/:id/health", module, sample: "/projects/1/health", load: () => import("./Health.tsx") },
  { path: "/projects/:id/dashboard", module, sample: "/projects/1/dashboard", load: () => import("./Dashboard.tsx") },
  { path: "/projects/:id/time-entries", module, sample: "/projects/1/time-entries", load: () => import("./Entries.tsx") },
];

export const menu: Area["menu"] = [{ id: "projects", group: "work", label: msg("Projects"), to: "/projects", module }];

export const commands: Area["commands"] = [
  { id: "projects.new", label: msg("New Project"), keys: "c p", to: "/projects/new", module },
  { id: "projects.goto", label: msg("Go to Projects"), keys: "g p", to: "/projects", module },
];
