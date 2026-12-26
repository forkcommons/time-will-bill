// What the index.ts of an area may export. Keep index.ts light: screens are loaded with import().
import { createContext, useContext, type ComponentType } from "react";
import type { Access } from "./me.ts";
import type { GroupId } from "./menu.ts";
import type { SettingsPageDef } from "./settings.tsx";

type Load = () => Promise<{ default: ComponentType }>;

export interface AreaRoute extends Access {
  path: string;
  load: Load;
  /** For a path with a parameter: one real address for the walk, e.g. "/goals/1". */
  sample?: string;
}

export interface MenuEntry extends Access {
  /** The id of the old program, see menu.ts. */
  id: string;
  group: GroupId;
  /** English text, written with msg(). */
  label: string;
  to: string;
  /** Also shown in the bar at the bottom of a phone (the first four win). */
  phone?: boolean;
}

export interface Command extends Access {
  id: string;
  label: string;
  /** Keys pressed one after the other, e.g. "g p". */
  keys?: string;
  to: string;
}

export interface Widget extends Access {
  id: string;
  slot: "dashboard" | "topbar-timer" | "topbar-notices";
  label: string;
  order?: number;
  component: ComponentType;
}

export interface SearchHit {
  label: string;
  to: string;
}

export interface Area {
  routes: AreaRoute[];
  menu: MenuEntry[];
  commands: Command[];
  widgets?: Widget[];
  settingsPages?: SettingsPageDef[];
  /** Results for the search box and Ctrl+K. */
  search?: (query: string) => Promise<SearchHit[]>;
}

export const WidgetsContext = createContext<Widget[]>([]);
/** The widgets of a slot that this person may see; the dashboard area shows slot "dashboard". */
export function useWidgets(slot: Widget["slot"]): Widget[] {
  return useContext(WidgetsContext)
    .filter((w) => w.slot === slot)
    .sort((a, b) => (a.order ?? 100) - (b.order ?? 100));
}
