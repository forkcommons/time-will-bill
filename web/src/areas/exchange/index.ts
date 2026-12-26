import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "import_export";

export const routes: Area["routes"] = [
  { path: "/exchange", module, load: () => import("./Hub.tsx") },
  { path: "/exchange/export", module, load: () => import("./ExportTime.tsx") },
];

export const menu: Area["menu"] = [
  { id: "import_export", group: "more", label: msg("Import/Export"), to: "/exchange", module },
];

export const commands: Area["commands"] = [
  { id: "exchange.export-time", label: msg("Export Time Entries"), keys: "g x", to: "/exchange/export", module },
];
