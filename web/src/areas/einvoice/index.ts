import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "invoices";
const manage = "manage_settings";

export const routes: Area["routes"] = [
  { path: "/einvoice", module, load: () => import("./Inbox.tsx") },
  { path: "/einvoice/invoice/:id", module, sample: "/einvoice/invoice/1", load: () => import("./Invoice.tsx") },
  { path: "/einvoice/setup", permission: manage, load: () => import("./Setup.tsx") },
  { path: "/einvoice/datev", permission: manage, load: () => import("./Datev.tsx") },
];

export const menu: Area["menu"] = [
  { id: "einvoice", group: "money", label: msg("E-invoices"), to: "/einvoice", module },
  { id: "einvoice_setup", group: "office", label: msg("Peppol setup"), to: "/einvoice/setup", permission: manage },
  { id: "einvoice_datev", group: "office", label: msg("DATEV export"), to: "/einvoice/datev", permission: manage },
];

export const commands: Area["commands"] = [
  { id: "einvoice.go", label: msg("Go to E-invoices"), keys: "g e", to: "/einvoice", module },
  { id: "einvoice.setup", label: msg("Go to Peppol setup"), to: "/einvoice/setup", permission: manage },
  { id: "einvoice.datev", label: msg("Go to DATEV export"), to: "/einvoice/datev", permission: manage },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "einvoice_bridge",
    title: msg("Peppol bridge and PDF"),
    intro: msg("Which access point provider the built-in bridge uses, and how bills are put into Peppol XML."),
    scope: "office",
    permission: manage,
    path: "/api/v1/settings/einvoice_bridge",
    fields: () => [
      { name: "peppol_embed_invoice_pdf", label: t("Put the bill PDF in the Peppol UBL"), type: "switch" },
      { name: "peppol_embed_pdf_max_mb", label: t("Largest bill PDF to embed in MB"), type: "number" },
      { name: "peppol_verify_after_send", label: t("Check the access point after sending"), type: "switch" },
      { name: "einvoice_base_url", label: t("e-invoice.be address"), type: "text" },
      { name: "einvoice_api_key", label: t("e-invoice.be API key"), type: "password", help: t("Leave empty to keep the saved key.") },
      { name: "peppyrus_base_url", label: t("Peppyrus address"), type: "text" },
      { name: "peppyrus_api_key", label: t("Peppyrus API key"), type: "password", help: t("Leave empty to keep the saved key.") },
      { name: "getpeppr_base_url", label: t("getpeppr address"), type: "text" },
      { name: "getpeppr_api_key", label: t("getpeppr API key"), type: "password", help: t("Leave empty to keep the saved key.") },
      { name: "letspeppol_base_url", label: t("Let’s Peppol address"), type: "text" },
      { name: "letspeppol_client_id", label: t("Let’s Peppol client id"), type: "text" },
      { name: "letspeppol_client_secret", label: t("Let’s Peppol client secret"), type: "password", help: t("Leave empty to keep the saved secret.") },
      { name: "letspeppol_peppol_id", label: t("Let’s Peppol Peppol ID"), type: "text" },
      { name: "letspeppol_token_url", label: t("Let’s Peppol token address"), type: "text" },
      { name: "generic_forward_url", label: t("Forward address for the generic bridge provider"), type: "text" },
      { name: "generic_forward_token", label: t("Forward token for the generic bridge provider"), type: "password", help: t("Leave empty to keep the saved token.") },
    ],
  },
  {
    id: "datev",
    title: msg("DATEV export"),
    intro: msg("The firm data and accounts of the DATEV Buchungsstapel export."),
    scope: "office",
    permission: manage,
    path: "/api/v1/settings/datev",
    fields: () => [
      { name: "datev_consultant_number", label: t("Consultant number (Berater-Nr)"), type: "text", required: true, maxLength: 7 },
      { name: "datev_client_number", label: t("Client number (Mandanten-Nr)"), type: "text", required: true, maxLength: 5 },
      { name: "datev_account_revenue", label: t("Revenue account"), type: "text" },
      { name: "datev_account_receivable", label: t("Receivables account"), type: "text" },
    ],
  },
];
