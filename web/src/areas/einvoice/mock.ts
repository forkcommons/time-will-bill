// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { InboundDocument, InvoiceEinvoice, SdiTransmission, WizardView } from "./types/index.ts";

const iso = "2026-03-04T10:00:00Z";

const sampleUbl = `<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"
         xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2"
         xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
  <cbc:ID>SUP-42</cbc:ID>
  <cbc:IssueDate>2026-03-01</cbc:IssueDate>
  <cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>
  <cac:AccountingSupplierParty><cac:Party><cbc:EndpointID schemeID="0208">0999999999</cbc:EndpointID></cac:Party></cac:AccountingSupplierParty>
  <cac:LegalMonetaryTotal><cbc:PayableAmount currencyID="EUR">121.00</cbc:PayableAmount></cac:LegalMonetaryTotal>
</Invoice>`;

export function mock(): MockRoute[] {
  let documents: InboundDocument[] = [
    {
      id: 1,
      external_id: "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
      provider: "letspeppol",
      direction: "inbound",
      partner_peppol_id: "0208:0999999999",
      owner_peppol_id: "0208:0123456789",
      document_type: "invoice",
      document_number: "SUP-42",
      issue_date: "2026-03-01",
      currency: "EUR",
      total_amount: 121,
      ubl_sha256: "a".repeat(64),
      processed_status: "delivered",
      status: "acknowledged",
      error_message: null,
      matched_client_id: 1,
      matched_client_name: "Inbox Supplier",
      created_at: iso,
      updated_at: iso,
      acknowledged_at: iso,
      has_ubl: true,
      ubl_xml: sampleUbl,
    },
    {
      id: 2,
      external_id: "cccccccc-cccc-cccc-cccc-cccccccccccc",
      provider: "letspeppol",
      direction: "inbound",
      partner_peppol_id: "0208:0888888888",
      owner_peppol_id: "0208:0123456789",
      document_type: "credit_note",
      document_number: "CN-7",
      issue_date: "2026-03-02",
      currency: "EUR",
      total_amount: 60.5,
      ubl_sha256: "b".repeat(64),
      processed_status: "received",
      status: "new",
      error_message: null,
      matched_client_id: null,
      matched_client_name: null,
      created_at: iso,
      updated_at: iso,
      acknowledged_at: null,
      has_ubl: true,
      ubl_xml: sampleUbl.replace("SUP-42", "CN-7"),
    },
  ];

  let bridgeSettings: Record<string, unknown> = {
    peppol_embed_invoice_pdf: true,
    peppol_embed_pdf_max_mb: 5,
    peppol_verify_after_send: true,
    einvoice_base_url: "https://api.e-invoice.be",
    einvoice_api_key: "",
    peppyrus_base_url: "https://api.peppyrus.be/v1",
    peppyrus_api_key: "",
    getpeppr_base_url: "https://api.getpeppr.dev/v1",
    getpeppr_api_key: "",
    letspeppol_base_url: "https://be.letspeppol.org",
    letspeppol_client_id: "",
    letspeppol_client_secret: "",
    letspeppol_peppol_id: "",
    letspeppol_token_url: "",
    generic_forward_url: "https://forward.example.test/send",
    generic_forward_token: "",
  };
  let datevSettings: Record<string, unknown> = {
    datev_consultant_number: "00000",
    datev_client_number: "00000",
    datev_account_revenue: "8400",
    datev_account_receivable: "10000",
  };

  const sdiRow: SdiTransmission = {
    id: 1,
    invoice_id: 1,
    filename: "IT01234567890_00001.xml",
    progressivo: "00001",
    formato: "FPR12",
    xml_sha256: "c".repeat(64),
    status: "sent",
    sdi_identifier: "SDI99",
    message_id: "m-99",
    error_message: null,
    notifications: [{ type: "send_response", payload: { message_id: "m-99" }, date: iso }],
    created_at: iso,
    sent_at: iso,
    updated_at: iso,
  };
  let sdiHistory: SdiTransmission[] = [sdiRow];

  const einvoiceFor = (id: string): InvoiceEinvoice => ({
    invoice_id: Number(id),
    number: "INV-2026-0001",
    status: "sent",
    currency_code: "EUR",
    peppol_enabled: true,
    peppol_recipient_ready: true,
    peppol_compliant: false,
    sdi_enabled: true,
    sdi_recipient_ready: true,
    peppol_history: [
      {
        id: 1,
        invoice_id: Number(id),
        provider: "letspeppol",
        status: "sent",
        sender_endpoint_id: "0208:0123456789",
        sender_scheme_id: "0208",
        recipient_endpoint_id: "0088:1234567890123",
        recipient_scheme_id: "0088",
        document_id: "INV-2026-0001",
        ubl_sha256: "d".repeat(64),
        message_id: "MSG-123",
        error_message: null,
        created_at: iso,
        sent_at: iso,
      },
    ],
    sdi_history: sdiHistory,
    peppol_compliance_warnings: [],
  });

  const wizard: WizardView = {
    settings: {
      peppol_enabled: true,
      peppol_provider: "generic_custom",
      peppol_sender_endpoint_id: "0208:BE0123456789",
      peppol_sender_scheme_id: "0208",
      peppol_sender_country: "BE",
      peppol_access_point_url: "http://peppol-bridge:8088/send",
      peppol_inbox_enabled: true,
    },
    invoices: [
      { id: 1, number: "INV-2026-0001", client_name: "Peppol Buyer", status: "sent" },
      { id: 2, number: "INV-2026-0002", client_name: "Other Buyer", status: "draft" },
    ],
  };

  return [
    ["GET", "/api/v1/peppol-inbox", ({ query }) => {
      const status = query.get("status");
      return ok(paged(documents.filter((d) => !status || d.status === status), query));
    }],
    ["GET", "/api/v1/peppol-inbox/:id", ({ params }) => {
      const doc = documents.find((d) => d.id === Number(params.id));
      return doc ? ok({ document: doc }) : problem(404, "Inbound document not found");
    }],
    ["POST", "/api/v1/peppol-inbox/poll", () => {
      const fresh: InboundDocument = {
        ...documents[1]!,
        id: 3,
        external_id: "dddddddd-dddd-dddd-dddd-dddddddddddd",
        document_number: "SUP-43",
        status: "acknowledged",
        created_at: iso,
        updated_at: iso,
        acknowledged_at: iso,
      };
      documents = [fresh, ...documents];
      return ok({ ok: true, fetched: 1, created: 1, updated: 0, acked: 1, errors: [] });
    }],
    ["GET", "/api/v1/invoices/:id/einvoice", ({ params }) => ok(einvoiceFor(params.id ?? "1"))],
    ["POST", "/api/v1/invoices/:id/send-peppol", () => ok({
      success: true,
      message: "Invoice sent via Peppol",
      peppol_tx_id: 2,
      pdf_attached: true,
      pdf_status: "embedded",
      attachment_filenames: ["INV-2026-0001.pdf"],
    })],
    ["POST", "/api/v1/invoices/:id/send-sdi", () => ok({
      success: true,
      sdi_tx_id: 2,
      status: "sent",
      filename: "IT01234567890_00002.xml",
      message: "Invoice sent via SDI",
    })],
    ["POST", "/api/v1/invoices/sdi/:id/refresh", ({ params }) => {
      sdiHistory = sdiHistory.map((row) => (row.id === Number(params.id)
        ? { ...row, status: "delivered", notifications: [...(Array.isArray(row.notifications) ? row.notifications : []), { type: "RC", detail: "ok", date: iso }] }
        : row));
      return ok({ success: true, status: "delivered", transmission: sdiHistory[0] });
    }],
    ["GET", "/api/v1/peppol/setup-wizard", () => ok(wizard)],
    ["POST", "/api/v1/peppol/setup-wizard/check-bridge", () => ok({
      ok: true,
      health: { ok: true, service: "peppol-bridge", provider: "generic_custom" },
      test: { ok: true, provider: "generic_custom", data: { ok: true } },
    })],
    ["POST", "/api/v1/peppol/setup-wizard/apply", ({ body }) => {
      const input = body as { bridge_base_url?: string; provider_label?: string };
      const base = (input.bridge_base_url ?? "").replace(/\/+$/, "");
      return ok({
        ok: true,
        message: "Peppol settings saved",
        peppol_access_point_url: `${base}/send`,
      });
    }],
    ["POST", "/api/v1/peppol/setup-wizard/send-test", () => {
      const fail = false;
      return fail ? problem(400, "Failed to send invoice via Peppol") : ok({ ok: true, message: "Invoice sent via Peppol", peppol_tx_id: 2 });
    }],
    ["GET", "/api/v1/settings/einvoice_bridge", () => ok(bridgeSettings)],
    ["PUT", "/api/v1/settings/einvoice_bridge", ({ body }) => {
      bridgeSettings = { ...bridgeSettings, ...(body as Record<string, unknown>) };
      return ok(bridgeSettings);
    }],
    ["GET", "/api/v1/settings/datev", () => ok(datevSettings)],
    ["PUT", "/api/v1/settings/datev", ({ body }) => {
      datevSettings = { ...datevSettings, ...(body as Record<string, unknown>) };
      return ok(datevSettings);
    }],
  ];
}
