// Finds every area by itself: src/areas/<area>/index.ts. Nothing here changes when an area is added.
import { lazy } from "react";
import type { Area } from "../kit/area.ts";

const found = import.meta.glob<Partial<Area>>("../areas/*/index.ts", { eager: true });
const all = Object.values(found);

export const routes = all.flatMap((a) => a.routes ?? []);
export const publicRoutes = all.flatMap((a) => a.publicRoutes ?? []);
export const menu = all.flatMap((a) => a.menu ?? []);
export const commands = all.flatMap((a) => a.commands ?? []);
export const widgets = all.flatMap((a) => a.widgets ?? []).map((w) => ({ ...w, component: lazy(w.load) }));
export const settingsPages = all.flatMap((a) => a.settingsPages ?? []);
export const searches = all.flatMap((a) => (a.search ? [a.search] : []));
