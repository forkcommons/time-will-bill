import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const billing = { module: "billing_entities", permission: "manage_settings" } as const;
const client = { module: "client_entities" } as const;

export const routes: Area["routes"] = [
  { path: "/legal-entities", ...billing, load: () => import("./List.tsx") },
  { path: "/legal-entities/new", ...billing, load: () => import("./New.tsx") },
  { path: "/legal-entities/:id", ...billing, sample: "/legal-entities/1", load: () => import("./Entity.tsx") },
  { path: "/legal-entities/:id/accounts/new", ...billing, sample: "/legal-entities/1/accounts/new", load: () => import("./Account.tsx") },
  {
    path: "/legal-entities/:id/accounts/:account_id",
    ...billing,
    sample: "/legal-entities/1/accounts/1",
    load: () => import("./Account.tsx"),
  },
  { path: "/legal-entities/:id/series/new", ...billing, sample: "/legal-entities/1/series/new", load: () => import("./Series.tsx") },
  {
    path: "/legal-entities/:id/series/:series_id",
    ...billing,
    sample: "/legal-entities/1/series/1",
    load: () => import("./Series.tsx"),
  },
  { path: "/clients/:client_id/legal-entities", ...client, sample: "/clients/1/legal-entities", load: () => import("./ClientList.tsx") },
  {
    path: "/clients/:client_id/legal-entities/new",
    ...client,
    sample: "/clients/1/legal-entities/new",
    load: () => import("./ClientEntity.tsx"),
  },
  {
    path: "/clients/:client_id/legal-entities/:entity_id",
    ...client,
    sample: "/clients/1/legal-entities/1",
    load: () => import("./ClientEntity.tsx"),
  },
];

export const menu: Area["menu"] = [
  { id: "billing_entities", group: "office", label: msg("Legal entities"), to: "/legal-entities", ...billing },
];

export const commands: Area["commands"] = [];
