//! Peppol BIS Billing 3.0 (UBL 2.1) invoice and credit note XML.

use base64::Engine as _;
use twb_core::{Dec4, Result};

use crate::model::{Attachment, ECreditNote, EInvoice, EItem, Party};
use crate::util::{price_rate_text, quantity_text, rate_text_currency, sha256_hex, take_chars};
use crate::xml::Xml;

pub const PEPPOL_BIS3_CUSTOMIZATION_ID: &str =
    "urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0";
pub const PEPPOL_BIS3_PROFILE_ID: &str = "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0";
pub const UBL_INVOICE_NS: &str = "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2";
pub const UBL_CREDIT_NOTE_NS: &str = "urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2";
pub const CAC_NS: &str = "urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2";
pub const CBC_NS: &str = "urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2";

fn money(v: Dec4, decimals: u32) -> String {
    v.format(decimals).unwrap_or_else(|_| v.to_string())
}

fn qty(v: Dec4) -> String {
    quantity_text(v)
}

/// What differs between a plain Peppol invoice and an XRechnung invoice.
#[derive(Debug, Clone, Default)]
pub struct UblOptions {
    pub customization_id: Option<String>,
    /// Structured address parts (XRechnung).
    pub structured_address: bool,
    pub supplier_contact_name: Option<String>,
    pub payment_means: Option<PaymentMeans>,
    pub emit_payment_terms: bool,
    pub payment_terms_note: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PaymentMeans {
    pub iban: String,
    pub bic: Option<String>,
    pub payment_id: Option<String>,
}

fn party(x: &mut Xml, kind: &str, party: &Party, options: &UblOptions, contact_name: Option<&str>) {
    x.open(&format!("cac:{kind}"), &[]);
    x.open("cac:Party", &[]);
    x.leaf(
        "cbc:EndpointID",
        &party.endpoint_id,
        &[("schemeID", &party.endpoint_scheme_id)],
    );
    if !party.name.trim().is_empty() {
        x.open("cac:PartyName", &[]);
        x.leaf("cbc:Name", party.name.trim(), &[]);
        x.close("cac:PartyName");
    }
    let has_address = party.street.is_some()
        || party.city.is_some()
        || party.postcode.is_some()
        || party.address_line.is_some()
        || party.country_code.is_some();
    if has_address {
        // UBL 2.1 AddressType order: StreetName, CityName, PostalZone, AddressLine, Country.
        x.open("cac:PostalAddress", &[]);
        if let Some(street) = party
            .street
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.leaf("cbc:StreetName", street, &[]);
        }
        if let Some(city) = party
            .city
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.leaf("cbc:CityName", city, &[]);
        }
        if let Some(postcode) = party
            .postcode
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.leaf("cbc:PostalZone", postcode, &[]);
        }
        let street = party
            .street
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let address_line = party
            .address_line
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .or(street);
        // A structured address (XRechnung) keeps the extra AddressLine of the old builder;
        // a plain Peppol address prints the street once, in StreetName.
        let emit_line = match address_line {
            Some(line) if options.structured_address => Some(line),
            Some(line) if street != Some(line) => Some(line),
            _ => None,
        };
        if let Some(line) = emit_line {
            x.open("cac:AddressLine", &[]);
            x.leaf("cbc:Line", line, &[]);
            x.close("cac:AddressLine");
        }
        if let Some(country) = party
            .country_code
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.open("cac:Country", &[]);
            x.leaf("cbc:IdentificationCode", country, &[]);
            x.close("cac:Country");
        }
        x.close("cac:PostalAddress");
    }
    if let Some(tax_id) = party
        .tax_id
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        x.open("cac:PartyTaxScheme", &[]);
        x.leaf("cbc:CompanyID", tax_id, &[]);
        x.open("cac:TaxScheme", &[]);
        x.leaf("cbc:ID", "VAT", &[]);
        x.close("cac:TaxScheme");
        x.close("cac:PartyTaxScheme");
    }
    x.open("cac:PartyLegalEntity", &[]);
    x.leaf("cbc:RegistrationName", party.name.trim(), &[]);
    let scheme = party.endpoint_scheme_id.trim();
    if crate::identifiers::KNOWN_SCHEMES.contains(&scheme) && !party.endpoint_id.trim().is_empty() {
        x.leaf(
            "cbc:CompanyID",
            party.endpoint_id.trim(),
            &[("schemeID", scheme)],
        );
    }
    x.close("cac:PartyLegalEntity");
    let phone = party
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let email = party
        .email
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());
    let contact_name = contact_name.map(str::trim).filter(|n| !n.is_empty());
    if phone.is_some() || email.is_some() || contact_name.is_some() {
        x.open("cac:Contact", &[]);
        if let Some(name) = contact_name {
            x.leaf("cbc:Name", name, &[]);
        }
        if let Some(phone) = phone {
            x.leaf("cbc:Telephone", phone, &[]);
        }
        if let Some(email) = email {
            x.leaf("cbc:ElectronicMail", email, &[]);
        }
        x.close("cac:Contact");
    }
    x.close("cac:Party");
    x.close(&format!("cac:{kind}"));
}

fn buyer_reference(invoice: &EInvoice) -> String {
    let pick = |v: Option<&str>| {
        v.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    pick(invoice.buyer_reference.as_deref())
        .or_else(|| pick(invoice.project_name.as_deref()))
        .or_else(|| pick(Some(invoice.number.as_str())))
        .unwrap_or_else(|| invoice.id.to_string())
}

fn add_attachment(x: &mut Xml, att: &Attachment) {
    x.open("cac:AdditionalDocumentReference", &[]);
    x.leaf(
        "cbc:ID",
        if att.document_id.trim().is_empty() {
            &att.filename
        } else {
            &att.document_id
        },
        &[],
    );
    if let Some(desc) = att
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        x.leaf("cbc:DocumentDescription", desc, &[]);
    }
    x.open("cac:Attachment", &[]);
    let encoded = base64::engine::general_purpose::STANDARD.encode(&att.content);
    x.leaf(
        "cbc:EmbeddedDocumentBinaryObject",
        &encoded,
        &[
            (
                "mimeCode",
                if att.mime_code.trim().is_empty() {
                    "application/pdf"
                } else {
                    att.mime_code.trim()
                },
            ),
            ("filename", att.filename.trim()),
        ],
    );
    x.close("cac:Attachment");
    x.close("cac:AdditionalDocumentReference");
}

#[allow(clippy::too_many_arguments)]
fn invoice_line(
    x: &mut Xml,
    id: usize,
    line: &EItem,
    currency: &str,
    decimals: u32,
    default_rate: Dec4,
    default_category: Option<&str>,
) {
    x.open("cac:InvoiceLine", &[]);
    x.leaf("cbc:ID", &id.to_string(), &[]);
    x.leaf(
        "cbc:InvoicedQuantity",
        &qty(line.quantity),
        &[("unitCode", "C62")],
    );
    x.leaf(
        "cbc:LineExtensionAmount",
        &money(line.line_total, decimals),
        &[("currencyID", currency)],
    );
    x.open("cac:Item", &[]);
    x.leaf("cbc:Name", &take_chars(&line.description, 200), &[]);
    let eff_rate = line.tax_rate.unwrap_or(default_rate);
    let eff_cat = line
        .vat_category
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .or_else(|| default_category.map(str::to_owned))
        .unwrap_or_else(|| {
            if eff_rate > Dec4::ZERO {
                "S".to_owned()
            } else {
                "Z".to_owned()
            }
        });
    x.open("cac:ClassifiedTaxCategory", &[]);
    x.leaf("cbc:ID", &eff_cat, &[]);
    x.leaf("cbc:Percent", &rate_text_currency(eff_rate, decimals), &[]);
    x.open("cac:TaxScheme", &[]);
    x.leaf("cbc:ID", "VAT", &[]);
    x.close("cac:TaxScheme");
    x.close("cac:ClassifiedTaxCategory");
    x.close("cac:Item");
    x.open("cac:Price", &[]);
    x.leaf(
        "cbc:PriceAmount",
        &price_rate_text(line.unit_price, decimals),
        &[("currencyID", currency)],
    );
    x.close("cac:Price");
    x.close("cac:InvoiceLine");
}

/// Build UBL 2.1 Invoice XML shaped for Peppol BIS Billing 3.0 (or XRechnung).
pub fn build_invoice(
    invoice: &EInvoice,
    supplier: &Party,
    customer: &Party,
    attachments: &[Attachment],
    options: &UblOptions,
) -> Result<(String, String)> {
    twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount)?;
    let currency = if invoice.currency_code.trim().is_empty() {
        "EUR"
    } else {
        invoice.currency_code.trim()
    };
    let decimals = twb_core::currency_decimals(currency);
    let customization = options
        .customization_id
        .as_deref()
        .unwrap_or(PEPPOL_BIS3_CUSTOMIZATION_ID);
    let mut x = Xml::new();
    x.open(
        "Invoice",
        &[
            ("xmlns", UBL_INVOICE_NS),
            ("xmlns:cac", CAC_NS),
            ("xmlns:cbc", CBC_NS),
        ],
    );
    x.leaf("cbc:CustomizationID", customization, &[]);
    x.leaf("cbc:ProfileID", PEPPOL_BIS3_PROFILE_ID, &[]);
    let doc_id = if invoice.number.trim().is_empty() {
        invoice.id.to_string()
    } else {
        invoice.number.trim().to_owned()
    };
    x.leaf("cbc:ID", &doc_id, &[]);
    let issue = invoice
        .issue_date
        .map(|d| d.to_string())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
    x.leaf("cbc:IssueDate", &issue, &[]);
    if let Some(due) = invoice.due_date {
        x.leaf("cbc:DueDate", &due.to_string(), &[]);
    }
    x.leaf("cbc:InvoiceTypeCode", "380", &[]);
    if let Some(note) = invoice
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        x.leaf("cbc:Note", note, &[]);
    }
    x.leaf("cbc:DocumentCurrencyCode", currency, &[]);
    let buyer_ref = buyer_reference(invoice);
    if !buyer_ref.is_empty() {
        x.leaf("cbc:BuyerReference", &buyer_ref, &[]);
    }

    let mut seen = std::collections::HashSet::new();
    for att in attachments {
        let filename = att.filename.trim();
        if att.content.is_empty() || filename.is_empty() || !seen.insert(filename.to_lowercase()) {
            continue;
        }
        add_attachment(&mut x, att);
    }

    party(
        &mut x,
        "AccountingSupplierParty",
        supplier,
        options,
        options.supplier_contact_name.as_deref(),
    );
    party(&mut x, "AccountingCustomerParty", customer, options, None);

    if let Some(pm) = &options.payment_means {
        x.open("cac:PaymentMeans", &[]);
        x.leaf("cbc:PaymentMeansCode", "30", &[]);
        if let Some(id) = pm
            .payment_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.leaf("cbc:PaymentID", id, &[]);
        }
        x.open("cac:PayeeFinancialAccount", &[]);
        x.leaf("cbc:ID", &pm.iban.replace(' ', ""), &[]);
        if let Some(bic) = pm
            .bic
            .as_deref()
            .map(|b| b.replace(' ', ""))
            .filter(|b| !b.is_empty())
        {
            x.open("cac:FinancialInstitutionBranch", &[]);
            x.leaf("cbc:ID", &bic, &[]);
            x.close("cac:FinancialInstitutionBranch");
        }
        x.close("cac:PayeeFinancialAccount");
        x.close("cac:PaymentMeans");
    }
    if options.emit_payment_terms {
        x.open("cac:PaymentTerms", &[]);
        if let Some(note) = options
            .payment_terms_note
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            x.leaf("cbc:Note", note, &[]);
        }
        x.close("cac:PaymentTerms");
    }

    // Tax total
    x.open("cac:TaxTotal", &[]);
    x.leaf(
        "cbc:TaxAmount",
        &money(invoice.tax_amount, decimals),
        &[("currencyID", currency)],
    );
    if !invoice.tax_groups.is_empty() {
        for grp in &invoice.tax_groups {
            x.open("cac:TaxSubtotal", &[]);
            x.leaf(
                "cbc:TaxableAmount",
                &money(grp.taxable, decimals),
                &[("currencyID", currency)],
            );
            x.leaf(
                "cbc:TaxAmount",
                &money(grp.tax, decimals),
                &[("currencyID", currency)],
            );
            x.open("cac:TaxCategory", &[]);
            let cat = if grp.category.trim().is_empty() {
                if grp.rate > Dec4::ZERO { "S" } else { "Z" }.to_owned()
            } else {
                grp.category.trim().to_uppercase()
            };
            x.leaf("cbc:ID", &cat, &[]);
            x.leaf("cbc:Percent", &rate_text_currency(grp.rate, decimals), &[]);
            x.open("cac:TaxScheme", &[]);
            x.leaf("cbc:ID", "VAT", &[]);
            x.close("cac:TaxScheme");
            x.close("cac:TaxCategory");
            x.close("cac:TaxSubtotal");
        }
    } else {
        x.open("cac:TaxSubtotal", &[]);
        x.leaf(
            "cbc:TaxableAmount",
            &money(invoice.subtotal, decimals),
            &[("currencyID", currency)],
        );
        x.leaf(
            "cbc:TaxAmount",
            &money(invoice.tax_amount, decimals),
            &[("currencyID", currency)],
        );
        x.open("cac:TaxCategory", &[]);
        x.leaf(
            "cbc:ID",
            if invoice.tax_rate > Dec4::ZERO {
                "S"
            } else {
                "Z"
            },
            &[],
        );
        x.leaf(
            "cbc:Percent",
            &rate_text_currency(invoice.tax_rate, decimals),
            &[],
        );
        x.open("cac:TaxScheme", &[]);
        x.leaf("cbc:ID", "VAT", &[]);
        x.close("cac:TaxScheme");
        x.close("cac:TaxCategory");
        x.close("cac:TaxSubtotal");
    }
    x.close("cac:TaxTotal");

    // Legal monetary total
    let total = invoice.total_amount;
    let paid = invoice.amount_paid;
    let prepaid = if paid < Dec4::ZERO {
        Dec4::ZERO
    } else if total > Dec4::ZERO && paid > total {
        total
    } else {
        paid
    };
    x.open("cac:LegalMonetaryTotal", &[]);
    x.leaf(
        "cbc:LineExtensionAmount",
        &money(invoice.subtotal, decimals),
        &[("currencyID", currency)],
    );
    x.leaf(
        "cbc:TaxExclusiveAmount",
        &money(invoice.subtotal, decimals),
        &[("currencyID", currency)],
    );
    x.leaf(
        "cbc:TaxInclusiveAmount",
        &money(total, decimals),
        &[("currencyID", currency)],
    );
    if prepaid > Dec4::ZERO {
        x.leaf(
            "cbc:PrepaidAmount",
            &money(prepaid, decimals),
            &[("currencyID", currency)],
        );
    }
    x.leaf(
        "cbc:PayableAmount",
        &money(total.sub(prepaid)?, decimals),
        &[("currencyID", currency)],
    );
    x.close("cac:LegalMonetaryTotal");

    let mut line_id = 1usize;
    for item in &invoice.items {
        invoice_line(
            &mut x,
            line_id,
            item,
            currency,
            decimals,
            invoice.tax_rate,
            None,
        );
        line_id += 1;
    }
    for item in &invoice.others {
        invoice_line(
            &mut x,
            line_id,
            item,
            currency,
            decimals,
            invoice.tax_rate,
            None,
        );
        line_id += 1;
    }

    x.close("Invoice");
    let xml = x.finish();
    let sha = sha256_hex(&xml);
    Ok((xml, sha))
}

/// Build a Peppol BIS 3 UBL CreditNote (document type 381) with BillingReference.
/// Returns `(xml_string, document_id)`.
pub fn build_credit_note(
    credit: &ECreditNote,
    invoice: &EInvoice,
    supplier: &Party,
    customer: &Party,
) -> Result<(String, String)> {
    twb_taxes::words::refuse_second_tax(credit.tax2_rate, credit.tax2_amount)?;
    twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount)?;
    let currency = if credit.currency_code.trim().is_empty() {
        if invoice.currency_code.trim().is_empty() {
            "EUR"
        } else {
            invoice.currency_code.trim()
        }
    } else {
        credit.currency_code.trim()
    };
    let decimals = twb_core::currency_decimals(currency);
    let doc_id = if credit.number.trim().is_empty() {
        credit.id.to_string()
    } else {
        credit.number.trim().to_owned()
    };
    let mut x = Xml::new();
    x.open(
        "CreditNote",
        &[
            ("xmlns", UBL_CREDIT_NOTE_NS),
            ("xmlns:cac", CAC_NS),
            ("xmlns:cbc", CBC_NS),
        ],
    );
    x.leaf("cbc:CustomizationID", PEPPOL_BIS3_CUSTOMIZATION_ID, &[]);
    x.leaf("cbc:ProfileID", PEPPOL_BIS3_PROFILE_ID, &[]);
    x.leaf("cbc:ID", &doc_id, &[]);
    let issue = credit
        .issue_date
        .map(|d| d.to_string())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
    x.leaf("cbc:IssueDate", &issue, &[]);
    x.leaf("cbc:CreditNoteTypeCode", "381", &[]);
    if let Some(note) = credit
        .reason
        .as_deref()
        .or(credit.notes.as_deref())
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        x.leaf("cbc:Note", note, &[]);
    }
    x.leaf("cbc:DocumentCurrencyCode", currency, &[]);

    let inv_number = if invoice.number.trim().is_empty() {
        invoice.id.to_string()
    } else {
        invoice.number.trim().to_owned()
    };
    x.open("cac:BillingReference", &[]);
    x.open("cac:InvoiceDocumentReference", &[]);
    x.leaf("cbc:ID", &inv_number, &[]);
    if let Some(issue) = invoice.issue_date {
        x.leaf("cbc:IssueDate", &issue.to_string(), &[]);
    }
    x.close("cac:InvoiceDocumentReference");
    x.close("cac:BillingReference");

    let options = UblOptions::default();
    party(&mut x, "AccountingSupplierParty", supplier, &options, None);
    party(&mut x, "AccountingCustomerParty", customer, &options, None);

    x.open("cac:TaxTotal", &[]);
    x.leaf(
        "cbc:TaxAmount",
        &money(credit.tax_amount, decimals),
        &[("currencyID", currency)],
    );
    let tax_rate = if credit.tax_rate > Dec4::ZERO {
        credit.tax_rate
    } else {
        invoice.tax_rate
    };
    x.open("cac:TaxSubtotal", &[]);
    x.leaf(
        "cbc:TaxableAmount",
        &money(credit.subtotal, decimals),
        &[("currencyID", currency)],
    );
    x.leaf(
        "cbc:TaxAmount",
        &money(credit.tax_amount, decimals),
        &[("currencyID", currency)],
    );
    x.open("cac:TaxCategory", &[]);
    x.leaf("cbc:ID", if tax_rate > Dec4::ZERO { "S" } else { "Z" }, &[]);
    x.leaf("cbc:Percent", &rate_text_currency(tax_rate, decimals), &[]);
    x.open("cac:TaxScheme", &[]);
    x.leaf("cbc:ID", "VAT", &[]);
    x.close("cac:TaxScheme");
    x.close("cac:TaxCategory");
    x.close("cac:TaxSubtotal");
    x.close("cac:TaxTotal");

    x.open("cac:LegalMonetaryTotal", &[]);
    for (tag, value) in [
        ("LineExtensionAmount", credit.subtotal),
        ("TaxExclusiveAmount", credit.subtotal),
        ("TaxInclusiveAmount", credit.total_amount),
        ("PayableAmount", credit.total_amount),
    ] {
        x.leaf(
            &format!("cbc:{tag}"),
            &money(value, decimals),
            &[("currencyID", currency)],
        );
    }
    x.close("cac:LegalMonetaryTotal");

    // The query returns the lines in position order.
    let items: Vec<&EItem> = credit.items.iter().collect();
    for (idx, item) in items.iter().enumerate() {
        let id = idx + 1;
        x.open("cac:CreditNoteLine", &[]);
        x.leaf("cbc:ID", &id.to_string(), &[]);
        x.leaf(
            "cbc:CreditedQuantity",
            &qty(item.quantity),
            &[("unitCode", "C62")],
        );
        x.leaf(
            "cbc:LineExtensionAmount",
            &money(item.line_total, decimals),
            &[("currencyID", currency)],
        );
        x.open("cac:Item", &[]);
        let name = if item.description.trim().is_empty() {
            format!("Line {id}")
        } else {
            item.description.trim().to_owned()
        };
        x.leaf("cbc:Name", &name, &[]);
        let item_rate = item.tax_rate.unwrap_or(tax_rate);
        x.open("cac:ClassifiedTaxCategory", &[]);
        x.leaf(
            "cbc:ID",
            if item_rate > Dec4::ZERO { "S" } else { "Z" },
            &[],
        );
        x.leaf("cbc:Percent", &rate_text_currency(item_rate, decimals), &[]);
        x.open("cac:TaxScheme", &[]);
        x.leaf("cbc:ID", "VAT", &[]);
        x.close("cac:TaxScheme");
        x.close("cac:ClassifiedTaxCategory");
        x.close("cac:Item");
        x.open("cac:Price", &[]);
        x.leaf(
            "cbc:PriceAmount",
            &price_rate_text(item.unit_price, decimals),
            &[("currencyID", currency)],
        );
        x.close("cac:Price");
        x.close("cac:CreditNoteLine");
    }
    if credit.items.is_empty() {
        let amount = credit.subtotal;
        x.open("cac:CreditNoteLine", &[]);
        x.leaf("cbc:ID", "1", &[]);
        x.leaf("cbc:CreditedQuantity", "1.00", &[("unitCode", "C62")]);
        x.leaf(
            "cbc:LineExtensionAmount",
            &money(amount, decimals),
            &[("currencyID", currency)],
        );
        x.open("cac:Item", &[]);
        x.leaf(
            "cbc:Name",
            credit
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .unwrap_or("Credit"),
            &[],
        );
        x.open("cac:ClassifiedTaxCategory", &[]);
        x.leaf("cbc:ID", if tax_rate > Dec4::ZERO { "S" } else { "Z" }, &[]);
        x.leaf("cbc:Percent", &rate_text_currency(tax_rate, decimals), &[]);
        x.open("cac:TaxScheme", &[]);
        x.leaf("cbc:ID", "VAT", &[]);
        x.close("cac:TaxScheme");
        x.close("cac:ClassifiedTaxCategory");
        x.close("cac:Item");
        x.open("cac:Price", &[]);
        x.leaf(
            "cbc:PriceAmount",
            &price_rate_text(amount, decimals),
            &[("currencyID", currency)],
        );
        x.close("cac:Price");
        x.close("cac:CreditNoteLine");
    }

    x.close("CreditNote");
    Ok((x.finish(), doc_id))
}
