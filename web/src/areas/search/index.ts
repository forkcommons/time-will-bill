import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [{ path: "/search", load: () => import("./Search.tsx") }];

export const menu: Area["menu"] = [];

export const commands: Area["commands"] = [];

export const search: Area["search"] = (query: string) => import("./hits.ts").then((m) => m.searchHits(query));
