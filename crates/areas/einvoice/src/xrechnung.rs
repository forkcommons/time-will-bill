//! XRechnung 3.0 (CIUS-DE) UBL export helpers.

use twb_core::{Dec4, Result};

use crate::model::{ClientInfo, ECreditNote, EInvoice, Office};
use crate::parties::{xrechnung_customer, xrechnung_supplier};
use crate::ubl::{PaymentMeans, UblOptions, build_credit_note, build_invoice};
use crate::util::sha256_hex;

pub const XRECHNUNG_30_CUSTOMIZATION_ID: &str =
    "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0";
pub const LEITWEG_SCHEME_ID: &str = "0204";
pub const DE_VAT_SCHEME_ID: &str = "9930";

fn clean(value: Option<&str>) -> &str {
    value.map(str::trim).unwrap_or("")
}

pub fn xrechnung_export_available() -> bool {
    true
}

/// BT-10: invoice buyer_reference, else client Leitweg-ID.
pub fn effective_buyer_reference(invoice: &EInvoice, client: &ClientInfo) -> String {
    let br = invoice
        .buyer_reference
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    if !br.is_empty() {
        return br.to_owned();
    }
    client
        .leitweg_id
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

/// Human-readable messages for missing mandatory XRechnung fields.
pub fn validate_xrechnung_ready(
    invoice: &EInvoice,
    office: &Office,
    client: Option<&ClientInfo>,
) -> Vec<String> {
    let mut issues = Vec::new();
    if clean(Some(&office.company_name)).is_empty() {
        issues.push("Settings: company name is required (seller).".to_owned());
    }
    if clean(Some(&office.company_street)).is_empty()
        && clean(Some(&office.company_address)).is_empty()
    {
        issues.push("Settings: company street or address is required.".to_owned());
    }
    if clean(Some(&office.company_postcode)).is_empty() {
        issues.push("Settings: company postcode is required.".to_owned());
    }
    if clean(Some(&office.company_city)).is_empty() {
        issues.push("Settings: company city is required.".to_owned());
    }
    if clean(Some(&office.company_country)).is_empty() {
        issues.push("Settings: company country (ISO 2) is required.".to_owned());
    }
    if clean(Some(&office.company_tax_id)).is_empty() {
        issues.push("Settings: company VAT ID is required.".to_owned());
    }
    if clean(Some(&office.company_phone)).is_empty() {
        issues.push("Settings: company phone is required (seller contact BG-6).".to_owned());
    }
    if clean(Some(&office.company_email)).is_empty() {
        issues.push("Settings: company email is required (seller contact BG-6).".to_owned());
    }
    if clean(Some(&office.company_iban)).is_empty() {
        issues.push("Settings: company IBAN is required (payment means BG-16).".to_owned());
    }
    match client {
        None => issues.push("Invoice must be linked to a client.".to_owned()),
        Some(client) => {
            if clean(Some(&client.name)).is_empty() {
                issues.push("Client: name is required.".to_owned());
            }
            if clean(client.street.as_deref()).is_empty()
                && clean(client.address.as_deref()).is_empty()
            {
                issues.push("Client: street or address is required.".to_owned());
            }
            if clean(client.postcode.as_deref()).is_empty() {
                issues.push("Client: postcode is required.".to_owned());
            }
            if clean(client.city.as_deref()).is_empty() {
                issues.push("Client: city is required.".to_owned());
            }
            if clean(client.country.as_deref()).is_empty() {
                issues.push("Client: country (ISO 2) is required.".to_owned());
            }
            let vat = client.vat_id.as_deref().map(str::trim).unwrap_or("");
            let vat = if vat.is_empty() {
                let custom = client.custom("vat_id");
                if custom.trim().is_empty() {
                    client.custom("tax_id")
                } else {
                    custom
                }
            } else {
                vat.to_owned()
            };
            if vat.trim().is_empty() {
                issues.push("Client: VAT ID is required.".to_owned());
            }
            if effective_buyer_reference(invoice, client).trim().is_empty() {
                issues.push("Buyer reference (BT-10) / client Leitweg-ID is required.".to_owned());
            }
        }
    }
    if clean(Some(&invoice.number)).is_empty() {
        issues.push("Invoice number is required.".to_owned());
    }
    issues
}

/// Build XRechnung 3.0 UBL XML. Returns `(xml_string, sha256_hex)`.
pub fn build_xrechnung_ubl_invoice_xml(
    invoice: &EInvoice,
    office: &Office,
    client: &ClientInfo,
) -> Result<(String, String)> {
    twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount)?;
    let buyer_reference = effective_buyer_reference(invoice, client);
    let supplier = xrechnung_supplier(office);
    let customer = xrechnung_customer(invoice, client, &buyer_reference);
    let mut inv = invoice.clone();
    if inv.buyer_reference.as_deref().map(str::trim) != Some(buyer_reference.as_str()) {
        inv.buyer_reference = Some(buyer_reference.clone());
    }
    let payment_means = {
        let iban = office.company_iban.trim();
        if iban.is_empty() {
            None
        } else {
            Some(PaymentMeans {
                iban: iban.to_owned(),
                bic: {
                    let bic = office.company_bic.trim();
                    if bic.is_empty() {
                        None
                    } else {
                        Some(bic.to_owned())
                    }
                },
                payment_id: {
                    let n = invoice.number.trim();
                    if n.is_empty() {
                        None
                    } else {
                        Some(n.to_owned())
                    }
                },
            })
        }
    };
    let note = {
        let inv_note = invoice
            .payment_terms
            .as_deref()
            .map(str::trim)
            .unwrap_or("");
        if inv_note.is_empty() {
            office.invoice_terms.trim().to_owned()
        } else {
            inv_note.to_owned()
        }
    };
    let emit_payment_terms = !note.is_empty() || invoice.due_date.is_some();
    let options = UblOptions {
        customization_id: Some(XRECHNUNG_30_CUSTOMIZATION_ID.to_owned()),
        structured_address: true,
        supplier_contact_name: {
            let name = office.company_name.trim();
            if name.is_empty() {
                None
            } else {
                Some(name.to_owned())
            }
        },
        payment_means,
        emit_payment_terms,
        payment_terms_note: if note.is_empty() { None } else { Some(note) },
    };
    let (xml, _sha) = build_invoice(&inv, &supplier, &customer, &[], &options)?;
    let sha = sha256_hex(&xml);
    Ok((xml, sha))
}

/// Backwards compatibility for smoke tests / docs.
pub fn build_minimal_xrechnung_xml(
    invoice: &EInvoice,
    seller_name: &str,
    buyer_name: &str,
    currency: &str,
) -> Result<String> {
    let office = Office {
        company_name: seller_name.to_owned(),
        company_street: "Street 1".to_owned(),
        company_postcode: "10115".to_owned(),
        company_city: "Berlin".to_owned(),
        company_country: "DE".to_owned(),
        company_tax_id: "DE123456789".to_owned(),
        company_phone: "+49 30 123456".to_owned(),
        company_email: "seller@example.test".to_owned(),
        company_iban: "DE89370400440532013000".to_owned(),
        company_bic: "COBADEFFXXX".to_owned(),
        company_address: "Street 1".to_owned(),
        peppol_sender_country: "DE".to_owned(),
        invoice_terms: "Payable within 30 days.".to_owned(),
        ..Office::default()
    };
    let client = ClientInfo {
        name: buyer_name.to_owned(),
        street: Some("Buyer St 2".to_owned()),
        postcode: Some("80331".to_owned()),
        city: Some("Munich".to_owned()),
        country: Some("DE".to_owned()),
        vat_id: Some("DE987654321".to_owned()),
        address: Some("Buyer St 2".to_owned()),
        email: Some("buyer@example.test".to_owned()),
        phone: Some("+49 89 123456".to_owned()),
        leitweg_id: Some("993-470090002-90".to_owned()),
        ..ClientInfo::default()
    };
    let mut inv = invoice.clone();
    inv.number = if invoice.number.trim().is_empty() {
        invoice.id.to_string()
    } else {
        invoice.number.clone()
    };
    inv.currency_code = currency.to_owned();
    inv.buyer_reference = Some(effective_buyer_reference(invoice, &client));
    inv.client_name = buyer_name.to_owned();
    inv.others = Vec::new();
    let (xml, _) = build_xrechnung_ubl_invoice_xml(&inv, &office, &client)?;
    let _ = Dec4::ZERO;
    Ok(xml)
}

/// Build XRechnung-flavoured UBL CreditNote (type 381) from Peppol credit note XML.
pub fn build_xrechnung_ubl_credit_note_xml(
    credit: &ECreditNote,
    invoice: &EInvoice,
    office: &Office,
    client: &ClientInfo,
) -> Result<(String, String)> {
    let buyer_reference = effective_buyer_reference(invoice, client);
    let supplier = xrechnung_supplier(office);
    let customer = xrechnung_customer(invoice, client, &buyer_reference);
    let (xml, _doc_id) = build_credit_note(credit, invoice, &supplier, &customer)?;
    let xml = match (
        xml.find("<cbc:CustomizationID>"),
        xml.find("</cbc:CustomizationID>"),
    ) {
        (Some(start), Some(end)) if end > start => {
            let mut out = xml.clone();
            out.replace_range(
                start..end + "</cbc:CustomizationID>".len(),
                &format!(
                    "<cbc:CustomizationID>{XRECHNUNG_30_CUSTOMIZATION_ID}</cbc:CustomizationID>"
                ),
            );
            out
        }
        _ => xml,
    };
    let sha = sha256_hex(&xml);
    Ok((xml, sha))
}
