//! Factur-X / ZUGFeRD: embed CII XML into invoice PDFs.

use twb_pdf::{XmlEmbed, XmlRelationship, embed_xml};

use crate::cii;
use crate::model::{ClientInfo, EInvoice, Office};
use crate::parties::{cii_buyer, cii_seller};
use crate::pdfa3::FACTURX_EMBEDDED_FILENAME;

/// Standard embedded filename per Factur-X specification.
pub use crate::pdfa3::FACTURX_EMBEDDED_FILENAME as EMBEDDED_FILENAME;
/// Legacy alias kept for backwards compatibility.
pub const ZUGFERD_EMBEDDED_FILENAME: &str = FACTURX_EMBEDDED_FILENAME;

/// Attach factur-x.xml with the full PDF/A-3 Associated File structure (via `twb_pdf::embed_xml`).
pub fn attach_facturx_xml(
    pdf: &[u8],
    cii_bytes: &[u8],
    pdfa3: bool,
) -> std::result::Result<Vec<u8>, String> {
    let document = String::from_utf8_lossy(cii_bytes);
    let conformance_level = cii::profile_name_of_document(&document)
        .unwrap_or("EN 16931")
        .to_owned();
    let options = XmlEmbed {
        file_name: FACTURX_EMBEDDED_FILENAME.to_owned(),
        mime_type: "text/xml".to_owned(),
        relationship: XmlRelationship::Alternative,
        description: Some("Factur-X Invoice".to_owned()),
        pdfa3,
        facturx: true,
        conformance_level,
    };
    embed_xml(pdf, cii_bytes, &options).map_err(|e| e.to_string())
}

/// Embed Factur-X CII XML into the given invoice PDF bytes.
/// Returns `(new_pdf_bytes, None)` on success, or `(original_pdf_bytes, error_message)`.
pub fn embed_zugferd_xml_in_pdf(
    pdf_bytes: &[u8],
    invoice: &EInvoice,
    office: &Office,
    client: Option<&ClientInfo>,
    pdfa3: bool,
) -> (Vec<u8>, Option<String>) {
    if let Err(e) = twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount) {
        return (pdf_bytes.to_vec(), Some(e.message));
    }
    let seller = cii_seller(office);
    let buyer = cii_buyer(invoice, client);
    let cii_xml = match cii::build_invoice(invoice, &seller, &buyer, Some(office), "380") {
        Ok((xml, _)) => xml,
        Err(e) => {
            return (
                pdf_bytes.to_vec(),
                Some(format!(
                    "Failed to build CII XML for Factur-X: {}",
                    e.message
                )),
            );
        }
    };
    match attach_facturx_xml(pdf_bytes, cii_xml.as_bytes(), pdfa3) {
        Ok(out) => (out, None),
        Err(e) => (
            pdf_bytes.to_vec(),
            Some(format!("Failed to embed Factur-X CII XML in PDF: {e}")),
        ),
    }
}

/// Build the PDF bytes of a bill with Factur-X embedded when the option is on.
pub fn postprocess_pdf(
    pdf_bytes: Vec<u8>,
    invoice: &EInvoice,
    office: &Office,
    client: Option<&ClientInfo>,
) -> (Vec<u8>, Option<String>, Option<String>) {
    if !office.invoices_zugferd_pdf {
        return (pdf_bytes, None, None);
    }
    let want_pdfa3 = office.invoices_pdfa3_compliant;
    let (out, err) = embed_zugferd_xml_in_pdf(&pdf_bytes, invoice, office, client, want_pdfa3);
    match err {
        Some(message) if want_pdfa3 && message.contains("PDF/A") => (out, None, Some(message)),
        Some(message) => (out, Some(message), None),
        None => (out, None, None),
    }
}
