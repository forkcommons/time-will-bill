import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const leadsModule = "leads";
const dealsModule = "deals";

export const routes: Area["routes"] = [
  { path: "/leads", module: leadsModule, load: () => import("./LeadList.tsx") },
  { path: "/leads/new", module: leadsModule, load: () => import("./LeadCreate.tsx") },
  { path: "/leads/analytics/sources", module: leadsModule, load: () => import("./LeadSources.tsx") },
  { path: "/leads/:id", module: leadsModule, sample: "/leads/1", load: () => import("./LeadDetail.tsx") },
  { path: "/leads/:id/edit", module: leadsModule, sample: "/leads/1/edit", load: () => import("./LeadEdit.tsx") },
  { path: "/deals", module: dealsModule, load: () => import("./DealList.tsx") },
  { path: "/deals/new", module: dealsModule, load: () => import("./DealCreate.tsx") },
  { path: "/deals/pipeline", module: dealsModule, load: () => import("./DealPipeline.tsx") },
  { path: "/deals/forecast", module: dealsModule, load: () => import("./DealForecast.tsx") },
  { path: "/deals/:id", module: dealsModule, sample: "/deals/1", load: () => import("./DealDetail.tsx") },
  { path: "/deals/:id/edit", module: dealsModule, sample: "/deals/1/edit", load: () => import("./DealEdit.tsx") },
];

export const menu: Area["menu"] = [
  { id: "deals", group: "work", label: msg("Deals"), to: "/deals", module: dealsModule },
  { id: "leads", group: "work", label: msg("Leads"), to: "/leads", module: leadsModule },
];

export const commands: Area["commands"] = [
  { id: "crm.new-lead", label: msg("New Lead"), keys: "c l", to: "/leads/new", module: leadsModule },
  { id: "crm.new-deal", label: msg("New Deal"), keys: "c d", to: "/deals/new", module: dealsModule },
  { id: "crm.goto-leads", label: msg("Go to Leads"), to: "/leads", module: leadsModule },
  { id: "crm.goto-deals", label: msg("Go to Deals"), to: "/deals", module: dealsModule },
  { id: "crm.goto-pipeline", label: msg("Go to Pipeline"), to: "/deals/pipeline", module: dealsModule },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "crm",
    title: msg("Deals and leads"),
    intro: msg("Choose what the menu shows."),
    scope: "you",
    path: "/api/v1/settings/crm",
    fields: () => [
      { name: "ui_show_deals", label: t("Show Deals in the menu"), type: "switch" },
      { name: "ui_show_leads", label: t("Show Leads in the menu"), type: "switch" },
    ],
  },
];
