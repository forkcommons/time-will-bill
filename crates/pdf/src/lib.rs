#![recursion_limit = "256"]
//! Bill, design and report PDFs for Time Will Bill.
//!
//! All documents are built with Typst as a library, from data in memory only.
//! No system fonts, no network, no file access outside what the caller gives.

pub mod error;
pub mod model;

mod bill;
mod context;
mod design;
mod engine;
mod format;
mod html;
mod merge;
mod report;

pub use error::PdfError;
pub use model::*;

#[doc(hidden)]
pub mod test_support {
    /// Resolved design data (after field replacement), for tests.
    pub fn design_data_for_test(
        design: &crate::Design,
        doc: &crate::BillDoc,
    ) -> Result<serde_json::Value, crate::PdfError> {
        let (_, files) = crate::design::design_document(design, doc)?;
        let data = files
            .iter()
            .find(|(name, _)| name == "data.json")
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| crate::PdfError::Invalid("design data missing".into()))?;
        serde_json::from_slice(&data).map_err(|e| crate::PdfError::Invalid(e.to_string()))
    }
}

/// Render a bill, quote or credit note PDF.
pub fn render_bill(doc: &BillDoc, look: &Look) -> Result<Vec<u8>, PdfError> {
    bill::render_bill_pdf(doc, look)
}

/// Render a free-placement design (old template JSON) filled with a bill.
pub fn render_design(design: &Design, doc: &BillDoc) -> Result<Vec<u8>, PdfError> {
    design::render_design_pdf(design, doc)
}

pub use html::{
    available_fonts, builtin_html, builtin_names, html_context, html_font_bytes, render_html_bill,
    render_html_bill_checked, render_html_preview, render_html_source, validate_html_template,
    MAX_DATA_URI_BYTES, MAX_TEMPLATE_BYTES, TEMPLATE_VARIABLES,
};
pub use merge::{append_receipts, embed_xml, Receipt, XmlEmbed, XmlRelationship};

/// Render a report PDF (time entries, mileage, per diem, summary, forms).
pub fn render_report(report: &ReportDoc) -> Result<Vec<u8>, PdfError> {
    report::render_report_pdf(report)
}

/// Turn the pages of a report PDF into PNG pictures.
pub fn preview_report_png(report: &ReportDoc, pixel_per_pt: f32) -> Result<Vec<Vec<u8>>, PdfError> {
    report::report_pages_png(report, pixel_per_pt)
}

/// Turn the pages of a design PDF into PNG pictures.
pub fn preview_design_png(
    design: &Design,
    doc: &BillDoc,
    pixel_per_pt: f32,
) -> Result<Vec<Vec<u8>>, PdfError> {
    design::design_pages_png(design, doc, pixel_per_pt)
}

/// Turn the pages of a bill PDF into PNG pictures (same pages as [`render_bill`]).
/// For checking the look and for the sample program.
pub fn preview_bill_png(
    doc: &BillDoc,
    look: &Look,
    pixel_per_pt: f32,
) -> Result<Vec<Vec<u8>>, PdfError> {
    bill::bill_pages_png(doc, look, pixel_per_pt)
}
