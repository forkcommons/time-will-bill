//! Plain data that the e-invoice builders use. No database here.

use std::collections::BTreeMap;

use twb_core::{Date, Dec4};

/// The office settings an e-invoice needs.
#[derive(Debug, Clone, Default)]
pub struct Office {
    pub company_name: String,
    pub company_address: String,
    pub company_email: String,
    pub company_phone: String,
    pub company_website: String,
    pub company_tax_id: String,
    pub company_street: String,
    pub company_postcode: String,
    pub company_city: String,
    pub company_country: String,
    pub company_iban: String,
    pub company_bic: String,
    pub company_codice_fiscale: String,
    pub company_regime_fiscale: String,
    pub company_provincia: String,
    pub invoice_terms: String,
    pub peppol_enabled: bool,
    pub peppol_sender_endpoint_id: String,
    pub peppol_sender_scheme_id: String,
    pub peppol_sender_country: String,
    pub peppol_provider: String,
    pub peppol_transport_mode: String,
    pub peppol_sml_url: String,
    pub peppol_native_cert_path: String,
    pub peppol_native_key_path: String,
    pub peppol_access_point_url: String,
    pub peppol_access_point_timeout: i64,
    pub peppol_access_point_token: String,
    pub peppol_inbox_enabled: bool,
    pub invoices_peppol_compliant: bool,
    pub invoices_zugferd_pdf: bool,
    pub invoices_pdfa3_compliant: bool,
    pub invoices_validate_export: bool,
    pub invoices_verapdf_path: String,
    pub invoices_default_vat_category: String,
    pub invoices_default_vat_exemption_reason: String,
    pub invoices_default_vat_exemption_code: String,
    pub sdi_enabled: bool,
    pub sdi_transport_url: String,
    pub sdi_transport_token: String,
    pub sdi_timeout: i64,
    pub sdi_transmitter_id: String,
}

/// A client as the builders see it, with the Peppol fields kept in `custom_fields`.
#[derive(Debug, Clone, Default)]
pub struct ClientInfo {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub street: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub vat_id: Option<String>,
    pub leitweg_id: Option<String>,
    pub sdi_codice_destinatario: Option<String>,
    pub pec_email: Option<String>,
    pub codice_fiscale: Option<String>,
    pub provincia: Option<String>,
    pub custom_fields: BTreeMap<String, String>,
}

impl ClientInfo {
    pub fn custom(&self, key: &str) -> String {
        self.custom_fields.get(key).cloned().unwrap_or_default()
    }
}

/// A party of a Peppol or CII document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Party {
    pub endpoint_id: String,
    pub endpoint_scheme_id: String,
    pub name: String,
    pub tax_id: Option<String>,
    pub address_line: Option<String>,
    pub street: Option<String>,
    pub city: Option<String>,
    pub postcode: Option<String>,
    pub country_code: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub iban: Option<String>,
    pub bic: Option<String>,
}

/// A file attached to a UBL invoice (BG-24 / BT-125).
#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    pub document_id: String,
    pub filename: String,
    pub mime_code: String,
    pub content: Vec<u8>,
    pub description: Option<String>,
}

/// One line of an electronic invoice.
#[derive(Debug, Clone, Default)]
pub struct EItem {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub line_total: Dec4,
    pub tax_rate: Option<Dec4>,
    pub vat_category: Option<String>,
    pub discount_percent: Dec4,
    pub discount_amount: Dec4,
    pub unit_code: Option<String>,
    pub time_entry_id: Option<i64>,
}

/// One group of the first tax.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaxGroup {
    pub category: String,
    pub rate: Dec4,
    pub taxable: Dec4,
    pub tax: Dec4,
}

/// An invoice as the XML builders see it.
#[derive(Debug, Clone, Default)]
pub struct EInvoice {
    pub id: i64,
    pub number: String,
    pub issue_date: Option<Date>,
    pub due_date: Option<Date>,
    pub currency_code: String,
    pub subtotal: Dec4,
    pub tax_rate: Dec4,
    pub tax_amount: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_amount: Dec4,
    pub total_amount: Dec4,
    pub amount_paid: Dec4,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub buyer_reference: Option<String>,
    pub payment_terms: Option<String>,
    pub vat_category: Option<String>,
    pub vat_exemption_reason: Option<String>,
    pub vat_exemption_code: Option<String>,
    pub cig: Option<String>,
    pub cup: Option<String>,
    pub project_name: Option<String>,
    pub client_id: Option<i64>,
    pub client_name: String,
    pub client_email: Option<String>,
    pub client_address: Option<String>,
    pub items: Vec<EItem>,
    /// Goods and expenses charged on the bill, in order: expenses first, then goods (as the old program).
    pub others: Vec<EItem>,
    pub tax_groups: Vec<TaxGroup>,
}

/// A credit note with its original invoice.
#[derive(Debug, Clone, Default)]
pub struct ECreditNote {
    pub id: i64,
    pub number: String,
    pub issue_date: Option<Date>,
    pub currency_code: String,
    pub subtotal: Dec4,
    pub tax_rate: Dec4,
    pub tax_amount: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_amount: Dec4,
    pub total_amount: Dec4,
    pub vat_category: Option<String>,
    pub reason: Option<String>,
    pub notes: Option<String>,
    pub items: Vec<EItem>,
}

/// Text of a date as the builders write it, `None` when absent.
pub fn iso_date(date: Option<Date>) -> Option<String> {
    date.map(|d| d.to_string())
}

/// `2.00` with the decimals of the money.
pub fn money(value: Dec4, decimals: u32) -> String {
    value.format(decimals).unwrap_or_else(|_| value.to_string())
}

/// A date as `YYYYMMDD` (format code 102).
pub fn date_102(date: Date) -> String {
    date.format("%Y%m%d")
}
