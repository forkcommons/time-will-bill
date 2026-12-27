import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";
import { withPortal } from "../portal/parts.tsx";

const module = "quotes";
const portalModule = "client_portal";

export const routes: Area["routes"] = [
  { path: "/quotes", module, load: () => import("./List.tsx") },
  { path: "/quotes/new", module, permission: "create_quotes", load: () => import("./Create.tsx") },
  { path: "/quotes/templates", module, load: () => import("./Templates.tsx") },
  { path: "/quotes/templates/new", module, permission: "create_quotes", load: () => import("./TemplateForm.tsx") },
  { path: "/quotes/pdf-layout", module, permission: "manage_settings", load: () => import("./PdfLayout.tsx") },
  { path: "/quotes/:id", module, sample: "/quotes/1", load: () => import("./Detail.tsx") },
  { path: "/quotes/:id/edit", module, permission: "edit_quotes", sample: "/quotes/1/edit", load: () => import("./Edit.tsx") },
  { path: "/quotes/:id/accept", module, permission: "accept_quotes", sample: "/quotes/2/accept", load: () => import("./Accept.tsx") },
];

// Client quote pages live outside the office frame, inside the portal layout.
export const publicRoutes: Area["publicRoutes"] = [
  { path: "/client-portal/quotes", module: portalModule, load: withPortal(() => import("./PortalList.tsx")) },
  { path: "/client-portal/quotes/:id", module: portalModule, sample: "/client-portal/quotes/2", load: withPortal(() => import("./PortalDetail.tsx")) },
];

export const menu: Area["menu"] = [
  { id: "quotes", group: "money", label: msg("Quotes"), to: "/quotes", module },
  { id: "quote_pdf", group: "office", label: msg("Quote PDF Layout"), to: "/quotes/pdf-layout", module, permission: "manage_settings" },
];

export const commands: Area["commands"] = [
  { id: "goto-quotes", label: msg("Go to Quotes"), keys: "g q", to: "/quotes", module },
  { id: "new-quote", label: msg("New Quote"), keys: "c q", to: "/quotes/new", module, permission: "create_quotes" },
  { id: "quote-templates", label: msg("Quote Templates"), keys: "g t", to: "/quotes/templates", module },
];
