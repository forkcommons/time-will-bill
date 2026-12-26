import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/prices", permission: "admin", load: () => import("./Prices.tsx") },
  { path: "/prices/costs", permission: "admin", load: () => import("./Costs.tsx") },
  { path: "/prices/currencies", permission: "admin", load: () => import("./Currencies.tsx") },
  { path: "/prices/clients/:id", permission: "view_clients", sample: "/prices/clients/1", load: () => import("./ClientPrices.tsx") },
  { path: "/projects/:id/costs", sample: "/projects/1/costs", load: () => import("./ProjectCosts.tsx") },
  { path: "/projects/:id/fees", sample: "/projects/1/fees", load: () => import("./Fees.tsx") },
  { path: "/projects/:id/goods", sample: "/projects/1/goods", load: () => import("./Goods.tsx") },
  { path: "/projects/:id/rates", sample: "/projects/1/rates", load: () => import("./Rates.tsx") },
  { path: "/projects/:id/reprice", sample: "/projects/1/reprice", load: () => import("./Reprice.tsx") },
];

export const menu: Area["menu"] = [{ id: "prices", group: "money", label: msg("Prices and costs"), to: "/prices", permission: "admin" }];

export const commands: Area["commands"] = [{ id: "prices.open", label: msg("Prices and costs"), to: "/prices", permission: "admin" }];
