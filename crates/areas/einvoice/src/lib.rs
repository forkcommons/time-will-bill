//! Area `einvoice`: Peppol, Italian FatturaPA/SDI, German XRechnung and ZUGFeRD/Factur-X e-bills,
//! the Peppol bridge and the DATEV export.

pub mod api;
pub mod bridge;
pub mod cii;
pub mod data;
pub mod datev;
pub mod fatturapa;
pub mod identifiers;
pub mod inbound;
pub mod model;
pub mod parties;
pub mod pdfa3;
pub mod records;
pub mod service;
pub mod transport;
pub mod ubl;
pub mod util;
pub mod validators;
pub mod xml;
pub mod xrechnung;
pub mod zugferd;

use twb_core::serde_json::Value;
use twb_core::{Area, Error, Job, Need, Setting};

const fn inv_read() -> Need {
    Need::signed_in().token("read:invoices").module("invoices")
}

const fn inv_write() -> Need {
    Need::signed_in().token("write:invoices").module("invoices")
}

const BEHAVIOUR: &[Setting] = &[
    Setting::bool(
        "peppol_embed_invoice_pdf",
        true,
        "Put the bill PDF in the Peppol UBL",
    ),
    Setting::int(
        "peppol_embed_pdf_max_mb",
        "5",
        "Largest bill PDF to embed in MB",
    ),
    Setting::bool(
        "peppol_verify_after_send",
        true,
        "Check the access point after sending",
    ),
];

const BRIDGE: &[Setting] = &[
    Setting::text(
        "einvoice_base_url",
        "https://api.e-invoice.be",
        "e-invoice.be address",
    ),
    Setting::secret("einvoice_api_key", "e-invoice.be API key"),
    Setting::text(
        "peppyrus_base_url",
        "https://api.peppyrus.be/v1",
        "Peppyrus address",
    ),
    Setting::secret("peppyrus_api_key", "Peppyrus API key"),
    Setting::text(
        "getpeppr_base_url",
        "https://api.getpeppr.dev/v1",
        "getpeppr address",
    ),
    Setting::secret("getpeppr_api_key", "getpeppr API key"),
    Setting::text(
        "letspeppol_base_url",
        "https://be.letspeppol.org",
        "Let’s Peppol address",
    ),
    Setting::text("letspeppol_client_id", "", "Let’s Peppol client id"),
    Setting::secret("letspeppol_client_secret", "Let’s Peppol client secret"),
    Setting::text("letspeppol_peppol_id", "", "Let’s Peppol Peppol ID"),
    Setting::text("letspeppol_token_url", "", "Let’s Peppol token address"),
    Setting::text(
        "generic_forward_url",
        "",
        "Forward address for the generic bridge provider",
    ),
    Setting::secret(
        "generic_forward_token",
        "Forward token for the generic bridge provider",
    ),
];

const DATEV: &[Setting] = &[
    Setting::text(
        "datev_consultant_number",
        "00000",
        "DATEV consultant number",
    ),
    Setting::text("datev_client_number", "00000", "DATEV client number"),
    Setting::text("datev_account_revenue", "8400", "DATEV revenue account"),
    Setting::text(
        "datev_account_receivable",
        "10000",
        "DATEV receivables account",
    ),
];

pub fn area() -> Area {
    Area::new("einvoice")
        .settings(BEHAVIOUR)
        .settings(BRIDGE)
        .settings(DATEV)
        .settings_page(
            "einvoice_bridge",
            &[
                "peppol_embed_invoice_pdf",
                "peppol_embed_pdf_max_mb",
                "peppol_verify_after_send",
                "einvoice_base_url",
                "einvoice_api_key",
                "peppyrus_base_url",
                "peppyrus_api_key",
                "getpeppr_base_url",
                "getpeppr_api_key",
                "letspeppol_base_url",
                "letspeppol_client_id",
                "letspeppol_client_secret",
                "letspeppol_peppol_id",
                "letspeppol_token_url",
                "generic_forward_url",
                "generic_forward_token",
            ],
        )
        .settings_page(
            "datev",
            &[
                "datev_consultant_number",
                "datev_client_number",
                "datev_account_revenue",
                "datev_account_receivable",
            ],
        )
        .routes(|r| {
            // Invoice exports and sends
            r.get("/api/v1/invoices/{id}/ubl", inv_read(), api::export_ubl)
                .get(
                    "/api/v1/invoices/{id}/xrechnung",
                    inv_read(),
                    api::export_xrechnung,
                )
                .get(
                    "/api/v1/invoices/{id}/fatturapa",
                    inv_read(),
                    api::export_fatturapa,
                )
                .get(
                    "/api/v1/invoices/{id}/einvoice",
                    inv_read(),
                    api::invoice_einvoice,
                )
                .post(
                    "/api/v1/invoices/{id}/send-peppol",
                    inv_write(),
                    api::send_peppol,
                )
                .post("/api/v1/invoices/{id}/send-sdi", inv_write(), api::send_sdi)
                .post(
                    "/api/v1/invoices/sdi/{id}/refresh",
                    inv_write(),
                    api::refresh_sdi,
                )
                // Peppol inbox
                .get(
                    "/api/v1/peppol-inbox",
                    Need::signed_in().module("invoices"),
                    api::inbox_list,
                )
                .get(
                    "/api/v1/peppol-inbox/{id}",
                    Need::signed_in().module("invoices"),
                    api::inbox_get,
                )
                .get(
                    "/api/v1/peppol-inbox/{id}/ubl",
                    Need::signed_in().module("invoices"),
                    api::inbox_ubl,
                )
                .post(
                    "/api/v1/peppol-inbox/poll",
                    Need::admin_or("send_invoices").module("invoices"),
                    api::inbox_poll,
                )
                // Peppol setup wizard
                .get(
                    "/api/v1/peppol/setup-wizard",
                    Need::admin_or("manage_settings"),
                    api::wizard_view,
                )
                .post(
                    "/api/v1/peppol/setup-wizard/check-bridge",
                    Need::admin_or("manage_settings"),
                    api::wizard_check_bridge,
                )
                .post(
                    "/api/v1/peppol/setup-wizard/apply",
                    Need::admin_or("manage_settings"),
                    api::wizard_apply,
                )
                .post(
                    "/api/v1/peppol/setup-wizard/send-test",
                    Need::admin_or("manage_settings"),
                    api::wizard_send_test,
                )
                // DATEV export
                .get(
                    "/api/v1/datev/export.csv",
                    Need::admin_or("manage_settings").token("read:invoices"),
                    api::datev_export,
                )
                // The bridge, with its own bearer token
                .get(
                    "/api/v1/peppol-bridge",
                    Need::public("the Peppol bridge API, with its own bearer token"),
                    api::bridge_index,
                )
                .get(
                    "/api/v1/peppol-bridge/health",
                    Need::public("the Peppol bridge API, with its own bearer token"),
                    api::bridge_health,
                )
                .post(
                    "/api/v1/peppol-bridge/test",
                    Need::public("the Peppol bridge API, with its own bearer token"),
                    api::bridge_test,
                )
                .post(
                    "/api/v1/peppol-bridge/send",
                    Need::public("the Peppol bridge API, with its own bearer token"),
                    api::bridge_send,
                )
                .get(
                    "/api/v1/peppol-bridge/message/{id}/status",
                    Need::public("the Peppol bridge API, with its own bearer token"),
                    api::bridge_message_status,
                )
                .get(
                    "/api/v1/peppol-bridge/inbox",
                    Need::public("the Peppol bridge API, with its own bearer token"),
                    api::bridge_inbox,
                )
                .post(
                    "/api/v1/peppol-bridge/inbox/ack",
                    Need::public("the Peppol bridge API, with its own bearer token"),
                    api::bridge_inbox_ack,
                )
        })
        .job(Job::every("poll_peppol_inbox", 600, |app| async move {
            let result = inbound::poll_and_import(&app, 100).await;
            if result.get("ok").and_then(Value::as_bool) == Some(true) {
                Ok(())
            } else {
                Err(Error::internal(format!(
                    "Peppol inbox poll failed: {}",
                    result
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("one or more documents failed")
                )))
            }
        }))
        .job(Job::every("poll_sdi_status", 900, |app| async move {
            service::poll_pending_sdi(&app, 30).await.map(|_| ())
        }))
}

twb_core::export_types!(
    "einvoice",
    api::InvoiceEinvoice,
    api::WizardView,
    api::WizardSettings,
    api::WizardInvoice,
    records::PeppolTransmission,
    records::SdiTransmission,
    records::InboundDocument,
    twb_core::Page<records::InboundDocument>,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "einvoice");
    }
}
