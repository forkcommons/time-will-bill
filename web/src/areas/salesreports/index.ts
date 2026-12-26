import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  {
    path: "/admin/salesman-email-mappings",
    permission: "admin",
    load: () => import("./List.tsx"),
  },
];

export const menu: Area["menu"] = [
  {
    id: "salesman_email_mappings",
    group: "office",
    label: msg("Salesman Email Mappings"),
    to: "/admin/salesman-email-mappings",
    permission: "admin",
  },
];

export const commands: Area["commands"] = [];
