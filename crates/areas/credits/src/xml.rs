//! The two electronic credit notes: Peppol UBL CreditNote (381) and FatturaPA TD04.
//! Old: `app/integrations/peppol.py` (`build_peppol_ubl_credit_note_xml`) and
//! `app/utils/fatturapa.py` (`build_fatturapa_credit_note_xml`).

use twb_bills::store::Invoice;
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::Value;
use twb_core::{Dec4, Error, Reader, Result};

use crate::rules::TaxLineView;
use crate::store::{CreditNote, CreditNoteItem};

const PEPPOL_CUSTOMIZATION: &str =
    "urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0";
const PEPPOL_PROFILE: &str = "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0";

fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn money(v: Dec4, d: u32) -> String {
    v.format(d).unwrap_or_else(|_| v.to_string())
}

/// At least two and up to four decimals, as the old XML rate text.
fn rate_text(v: Dec4) -> String {
    let text = v.format(4).unwrap_or_else(|_| v.to_string());
    let Some((whole, frac)) = text.split_once('.') else {
        return text;
    };
    let trimmed = frac.trim_end_matches('0');
    let frac = if trimmed.len() < 2 {
        format!("{trimmed:0<2}")
    } else {
        trimmed.to_owned()
    };
    format!("{whole}.{frac}")
}

/// At least two and up to four decimals, for a quantity or a unit price.
fn number_text(v: Dec4) -> String {
    let text = v.format(4).unwrap_or_else(|_| v.to_string());
    let Some((whole, frac)) = text.split_once('.') else {
        return format!("{text}.00");
    };
    let trimmed = frac.trim_end_matches('0');
    let frac = if trimmed.len() < 2 {
        format!("{trimmed:0<2}")
    } else {
        trimmed.to_owned()
    };
    format!("{whole}.{frac}")
}

fn refuse_second_tax(note: &CreditNote, inv: &Invoice) -> Result<()> {
    if note.tax2_rate.is_some()
        || !note.tax2_amount.is_zero()
        || inv.tax2_rate.is_some()
        || !inv.tax2_amount.is_zero()
    {
        return Err(Error::invalid(
            "Electronic credit notes cannot carry a second tax.",
        ));
    }
    Ok(())
}

fn tag(name: &str, text: &str, attrs: &str) -> String {
    if attrs.is_empty() {
        format!("<{name}>{}</{name}>", esc(text))
    } else {
        format!("<{name} {attrs}>{}</{name}>", esc(text))
    }
}

fn snapshot_text(snapshot: Option<&str>, key: &str) -> Result<Option<String>> {
    let Some(text) = snapshot else {
        return Ok(None);
    };
    let value: Value = serde_json::from_str(text).map_err(Error::internal)?;
    Ok(value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|s| !s.trim().is_empty()))
}

fn iso(date: twb_core::Date) -> String {
    date.to_string()
}

// ---------------------------------------------------------------------------------------------
// Peppol UBL CreditNote (381)
// ---------------------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn ubl_party(
    kind: &str,
    endpoint: &str,
    scheme: &str,
    name: &str,
    address: &str,
    country: &str,
    tax_id: Option<&str>,
    registration: Option<&str>,
) -> String {
    let mut out = format!("<cac:{kind}><cac:Party>");
    out.push_str(&tag(
        "cbc:EndpointID",
        endpoint,
        &format!("schemeID=\"{}\"", esc(scheme)),
    ));
    out.push_str(&format!(
        "<cac:PartyName>{}</cac:PartyName>",
        tag("cbc:Name", name, "")
    ));
    if !address.trim().is_empty() || !country.trim().is_empty() {
        out.push_str("<cac:PostalAddress>");
        if !address.trim().is_empty() {
            out.push_str(&format!(
                "<cac:AddressLine>{}</cac:AddressLine>",
                tag("cbc:Line", address.trim(), "")
            ));
        }
        if !country.trim().is_empty() {
            out.push_str(&format!(
                "<cac:Country>{}</cac:Country>",
                tag("cbc:IdentificationCode", country.trim(), "")
            ));
        }
        out.push_str("</cac:PostalAddress>");
    }
    if let Some(tax) = tax_id {
        out.push_str(&format!(
            "<cac:PartyTaxScheme>{}<cac:TaxScheme>{}</cac:TaxScheme></cac:PartyTaxScheme>",
            tag("cbc:CompanyID", tax, ""),
            tag("cbc:ID", "VAT", "")
        ));
    }
    out.push_str("<cac:PartyLegalEntity>");
    out.push_str(&tag("cbc:RegistrationName", name, ""));
    if let Some(reg) = registration {
        out.push_str(&tag("cbc:CompanyID", reg, ""));
    }
    out.push_str("</cac:PartyLegalEntity></cac:Party>");
    out.push_str(&format!("</cac:{kind}>"));
    out
}

/// Peppol BIS 3 UBL CreditNote, document type 381, with a BillingReference to the bill.
pub fn ubl_credit_note(
    r: &Reader,
    note: &CreditNote,
    inv: &Invoice,
    items: &[CreditNoteItem],
) -> Result<String> {
    refuse_second_tax(note, inv)?;
    let currency = if note.currency_code.trim().is_empty() {
        inv.currency_code.clone()
    } else {
        note.currency_code.clone()
    };
    let d = inv.decimals();
    let default_text = |key: &str| -> Result<String> { r.setting::<String>(key) };
    let supplier_name = match snapshot_text(inv.seller_snapshot.as_deref(), "legal_name")? {
        Some(name) => name,
        None => default_text("company_name")?,
    };
    let supplier_address = match snapshot_text(inv.seller_snapshot.as_deref(), "address")? {
        Some(address) => address,
        None => default_text("company_address")?,
    };
    let supplier_country = match snapshot_text(inv.seller_snapshot.as_deref(), "country")? {
        Some(country) => country,
        None => default_text("company_country")?,
    };
    let supplier_tax = match snapshot_text(inv.seller_snapshot.as_deref(), "vat_number")? {
        Some(tax) => Some(tax),
        None => Some(default_text("company_tax_id")?).filter(|t| !t.is_empty()),
    };
    let supplier_reg = snapshot_text(inv.seller_snapshot.as_deref(), "registration_number")?;
    let customer_name = match snapshot_text(inv.buyer_snapshot.as_deref(), "legal_name")? {
        Some(name) => name,
        None => inv.client_name.clone(),
    };
    let customer_address = match snapshot_text(inv.buyer_snapshot.as_deref(), "address")? {
        Some(address) => address,
        None => inv.client_address.clone().unwrap_or_default(),
    };
    let customer_country =
        snapshot_text(inv.buyer_snapshot.as_deref(), "country")?.unwrap_or_default();
    let customer_tax = snapshot_text(inv.buyer_snapshot.as_deref(), "vat_number")?;

    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<CreditNote xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2\" xmlns:cac=\"urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2\" xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">");
    xml.push_str(&tag("cbc:CustomizationID", PEPPOL_CUSTOMIZATION, ""));
    xml.push_str(&tag("cbc:ProfileID", PEPPOL_PROFILE, ""));
    xml.push_str(&tag("cbc:ID", &note.credit_number, ""));
    let issue = match note.issue_date {
        Some(date) => date,
        None => r.today()?,
    };
    xml.push_str(&tag("cbc:IssueDate", &iso(issue), ""));
    xml.push_str(&tag("cbc:CreditNoteTypeCode", "381", ""));
    if let Some(remark) = note
        .reason
        .as_deref()
        .or(note.notes.as_deref())
        .filter(|t| !t.trim().is_empty())
    {
        xml.push_str(&tag("cbc:Note", remark, ""));
    }
    xml.push_str(&tag("cbc:DocumentCurrencyCode", &currency, ""));
    xml.push_str("<cac:BillingReference><cac:InvoiceDocumentReference>");
    xml.push_str(&tag("cbc:ID", &inv.invoice_number, ""));
    xml.push_str(&tag("cbc:IssueDate", &iso(inv.issue_date), ""));
    xml.push_str("</cac:InvoiceDocumentReference></cac:BillingReference>");
    xml.push_str(&ubl_party(
        "AccountingSupplierParty",
        "",
        "0088",
        &supplier_name,
        &supplier_address,
        &supplier_country,
        supplier_tax.as_deref(),
        supplier_reg.as_deref(),
    ));
    xml.push_str(&ubl_party(
        "AccountingCustomerParty",
        inv.buyer_reference.as_deref().unwrap_or(""),
        "0088",
        &customer_name,
        &customer_address,
        &customer_country,
        customer_tax.as_deref(),
        None,
    ));
    let tax_rate = note.tax_rate;
    xml.push_str("<cac:TaxTotal>");
    xml.push_str(&tag(
        "cbc:TaxAmount",
        &money(note.tax_amount, d),
        &format!("currencyID=\"{}\"", esc(&currency)),
    ));
    xml.push_str("<cac:TaxSubtotal>");
    xml.push_str(&tag(
        "cbc:TaxableAmount",
        &money(note.subtotal, d),
        &format!("currencyID=\"{}\"", esc(&currency)),
    ));
    xml.push_str(&tag(
        "cbc:TaxAmount",
        &money(note.tax_amount, d),
        &format!("currencyID=\"{}\"", esc(&currency)),
    ));
    xml.push_str("<cac:TaxCategory>");
    xml.push_str(&tag(
        "cbc:ID",
        if tax_rate > Dec4::ZERO { "S" } else { "Z" },
        "",
    ));
    xml.push_str(&tag("cbc:Percent", &rate_text(tax_rate), ""));
    xml.push_str("<cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>");
    xml.push_str("</cac:TaxCategory></cac:TaxSubtotal></cac:TaxTotal>");
    xml.push_str("<cac:LegalMonetaryTotal>");
    for (name, value) in [
        ("cbc:LineExtensionAmount", note.subtotal),
        ("cbc:TaxExclusiveAmount", note.subtotal),
        ("cbc:TaxInclusiveAmount", note.total_amount),
        ("cbc:PayableAmount", note.total_amount),
    ] {
        xml.push_str(&tag(
            name,
            &money(value, d),
            &format!("currencyID=\"{}\"", esc(&currency)),
        ));
    }
    xml.push_str("</cac:LegalMonetaryTotal>");
    if items.is_empty() {
        let amount = if note.subtotal.is_zero() {
            note.amount
        } else {
            note.subtotal
        };
        xml.push_str("<cac:CreditNoteLine>");
        xml.push_str(&tag("cbc:ID", "1", ""));
        xml.push_str(&tag("cbc:CreditedQuantity", "1.00", "unitCode=\"C62\""));
        xml.push_str(&tag(
            "cbc:LineExtensionAmount",
            &money(amount, d),
            &format!("currencyID=\"{}\"", esc(&currency)),
        ));
        xml.push_str("<cac:Item>");
        xml.push_str(&tag(
            "cbc:Name",
            note.reason.as_deref().unwrap_or("Credit"),
            "",
        ));
        xml.push_str("<cac:ClassifiedTaxCategory>");
        xml.push_str(&tag(
            "cbc:ID",
            if tax_rate > Dec4::ZERO { "S" } else { "Z" },
            "",
        ));
        xml.push_str(&tag("cbc:Percent", &rate_text(tax_rate), ""));
        xml.push_str("<cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>");
        xml.push_str("</cac:ClassifiedTaxCategory></cac:Item>");
        xml.push_str("<cac:Price>");
        xml.push_str(&tag(
            "cbc:PriceAmount",
            &money(amount, d),
            &format!("currencyID=\"{}\"", esc(&currency)),
        ));
        xml.push_str("</cac:Price></cac:CreditNoteLine>");
    }
    for (index, item) in items.iter().enumerate() {
        let item_rate = item.tax_rate.unwrap_or(tax_rate);
        xml.push_str("<cac:CreditNoteLine>");
        xml.push_str(&tag("cbc:ID", &(index + 1).to_string(), ""));
        xml.push_str(&tag(
            "cbc:CreditedQuantity",
            &number_text(item.quantity),
            "unitCode=\"C62\"",
        ));
        xml.push_str(&tag(
            "cbc:LineExtensionAmount",
            &money(item.total_amount, d),
            &format!("currencyID=\"{}\"", esc(&currency)),
        ));
        xml.push_str("<cac:Item>");
        let name = if item.description.trim().is_empty() {
            format!("Line {}", index + 1)
        } else {
            item.description.clone()
        };
        xml.push_str(&tag("cbc:Name", &name, ""));
        xml.push_str("<cac:ClassifiedTaxCategory>");
        xml.push_str(&tag(
            "cbc:ID",
            if item_rate > Dec4::ZERO { "S" } else { "Z" },
            "",
        ));
        xml.push_str(&tag("cbc:Percent", &rate_text(item_rate), ""));
        xml.push_str("<cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>");
        xml.push_str("</cac:ClassifiedTaxCategory></cac:Item>");
        xml.push_str("<cac:Price>");
        xml.push_str(&tag(
            "cbc:PriceAmount",
            &money(item.unit_price, d),
            &format!("currencyID=\"{}\"", esc(&currency)),
        ));
        xml.push_str("</cac:Price></cac:CreditNoteLine>");
    }
    xml.push_str("</CreditNote>");
    Ok(xml)
}

// ---------------------------------------------------------------------------------------------
// FatturaPA TD04
// ---------------------------------------------------------------------------------------------

const FATTURAPA_NS: &str = "http://ivaservizi.agenziaentrate.gov.it/docs/xsd/fatture/v1.2";

fn base36(mut n: i64) -> String {
    const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    if n < 1 {
        n = 1;
    }
    let mut chars = Vec::new();
    while n > 0 {
        chars.push(DIGITS[(n % 36) as usize] as char);
        n /= 36;
    }
    let text: String = chars.into_iter().rev().collect();
    format!("{text:0>5}")
}

/// The Natura code of an EN 16931 category for a line with no tax (`resolve_natura_for_category`).
fn category_natura(category: &str, rate: Dec4) -> Option<&'static str> {
    if rate > Dec4::ZERO {
        return None;
    }
    match category.trim().to_uppercase().as_str() {
        "Z" | "O" => Some("N2.2"),
        "E" => Some("N4"),
        "AE" => Some("N6.9"),
        "K" => Some("N3.2"),
        "G" => Some("N3.1"),
        _ => None,
    }
}

/// True for an exemption code such as `N2.2` (old `_NATURA_RE`: `^N\d(\.\d+)?$`).
fn is_natura_code(code: &str) -> bool {
    let mut chars = code.trim().chars();
    match (chars.next(), chars.next()) {
        (Some('N'), Some(digit)) if digit.is_ascii_digit() => match chars.next() {
            None => true,
            Some('.') => {
                let rest: Vec<char> = chars.collect();
                !rest.is_empty() && rest.iter().all(|c| c.is_ascii_digit())
            }
            Some(_) => false,
        },
        _ => false,
    }
}

/// The Natura code for a 0 % rate: the exemption code when it is a Natura code, else by category.
fn resolve_natura(category: &str, rate: Dec4, exemption_code: &str) -> Option<String> {
    if rate > Dec4::ZERO {
        return None;
    }
    let code = exemption_code.trim();
    if !code.is_empty() && is_natura_code(code) {
        return Some(code.to_owned());
    }
    let cat = category.trim().to_uppercase();
    if cat.is_empty() || cat == "S" {
        return Some("N2.2".to_owned());
    }
    Some(category_natura(&cat, rate).unwrap_or("N2.2").to_owned())
}

fn italian_id(tax_id: &str, cf: &str) -> (String, String, Option<String>) {
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '.')
            .collect::<String>()
    };
    let vat = clean(tax_id);
    let cf = clean(cf).to_uppercase();
    let mut country = "IT".to_owned();
    let mut digits = vat.clone();
    let first_two: Vec<char> = vat.chars().take(2).collect();
    if vat.chars().count() >= 3
        && first_two.len() == 2
        && first_two.iter().all(|c| c.is_ascii_alphabetic())
    {
        country = first_two.iter().collect::<String>().to_uppercase();
        digits = vat.chars().skip(2).collect();
    }
    let mut id = digits;
    let mut cf_out = (!cf.is_empty()).then_some(cf.clone());
    if id.is_empty() && !cf.is_empty() {
        if cf.chars().count() == 11 && cf.chars().all(|c| c.is_ascii_digit()) {
            id = cf;
            cf_out = None;
        } else {
            id = cf;
        }
    }
    (country, id, cf_out)
}

fn clean_id(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .collect()
}

/// A country prefix of a VAT number removed: `BE0123` -> `0123`.
fn strip_country_prefix(id: &str) -> String {
    let first_two: Vec<char> = id.chars().take(2).collect();
    if id.chars().count() > 2
        && first_two.len() == 2
        && first_two.iter().all(|c| c.is_ascii_alphabetic())
    {
        id.chars().skip(2).collect()
    } else {
        id.to_owned()
    }
}

struct ClientRow {
    name: String,
    street: Option<String>,
    address: Option<String>,
    postcode: Option<String>,
    city: Option<String>,
    provincia: Option<String>,
    country: Option<String>,
    vat_id: Option<String>,
    codice_fiscale: Option<String>,
    sdi: Option<String>,
    pec: Option<String>,
    custom_fields: Option<String>,
}

fn client_row(r: &Reader, id: i64) -> Result<Option<ClientRow>> {
    Ok(r.query_row(
        "SELECT name, street, address, postcode, city, provincia, country, vat_id, codice_fiscale,
                sdi_codice_destinatario, pec_email, custom_fields FROM clients WHERE id = ?1",
        [id],
        |x| {
            Ok(ClientRow {
                name: x.get(0)?,
                street: x.get(1)?,
                address: x.get(2)?,
                postcode: x.get(3)?,
                city: x.get(4)?,
                provincia: x.get(5)?,
                country: x.get(6)?,
                vat_id: x.get(7)?,
                codice_fiscale: x.get(8)?,
                sdi: x.get(9)?,
                pec: x.get(10)?,
                custom_fields: x.get(11)?,
            })
        },
    )
    .optional()?)
}

fn trim_opt(value: Option<&str>) -> String {
    value.unwrap_or("").trim().to_owned()
}

/// FatturaPA 1.2 credit note, TipoDocumento TD04, with DatiFattureCollegate.
/// Returns (xml bytes, file name).
pub fn fatturapa_credit_note(
    r: &Reader,
    note: &CreditNote,
    inv: &Invoice,
    items: &[CreditNoteItem],
    tax_rows: &[TaxLineView],
) -> Result<(Vec<u8>, String)> {
    refuse_second_tax(note, inv)?;
    let d = inv.decimals();
    let setting = |key: &str| -> Result<String> { r.setting::<String>(key) };
    let client = client_row(r, inv.client_id)?;
    let codice_dest = trim_opt(client.as_ref().and_then(|c| c.sdi.as_deref())).to_uppercase();
    let pec = trim_opt(client.as_ref().and_then(|c| c.pec.as_deref()));
    let client_country =
        trim_opt(client.as_ref().and_then(|c| c.country.as_deref())).to_uppercase();
    let (codice_dest, pec_dest) = if !codice_dest.is_empty() {
        (codice_dest, if pec.is_empty() { None } else { Some(pec) })
    } else if client_country != "IT" && !client_country.is_empty() {
        ("XXXXXXX".into(), None)
    } else if !pec.is_empty() {
        ("0000000".into(), Some(pec))
    } else {
        (String::new(), None)
    };
    let sender_cf = trim_opt(Some(&setting("company_codice_fiscale")?));
    let sender_tax = trim_opt(Some(&setting("company_tax_id")?));
    let transmitter = {
        let sdi = clean_id(&trim_opt(Some(&setting("sdi_transmitter_id")?)));
        if !sdi.is_empty() {
            strip_country_prefix(&sdi)
        } else if !sender_cf.is_empty() {
            clean_id(&sender_cf)
        } else if !sender_tax.is_empty() {
            strip_country_prefix(&clean_id(&sender_tax))
        } else {
            "00000000000".into()
        }
    };
    let progressivo = base36(note.id);
    let filename = format!(
        "IT{}_{}.xml",
        transmitter
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(16)
            .collect::<String>(),
        progressivo.chars().take(10).collect::<String>()
    );
    let (s_paese, s_codice, s_cf) = italian_id(&sender_tax, &sender_cf);
    let buyer_vat = match client.as_ref() {
        Some(c) => {
            let direct = c.vat_id.clone().unwrap_or_default();
            if !direct.trim().is_empty() {
                direct
            } else if let Some(fields) = c.custom_fields.as_deref() {
                let value: Value = serde_json::from_str(fields).map_err(Error::internal)?;
                value
                    .get("vat_id")
                    .or_else(|| value.get("tax_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            } else {
                String::new()
            }
        }
        None => String::new(),
    };
    let buyer_cf = trim_opt(client.as_ref().and_then(|c| c.codice_fiscale.as_deref()));
    let (b_paese, b_codice, b_cf) = italian_id(&buyer_vat, &buyer_cf);
    let buyer_country = if !client_country.is_empty() {
        client_country.clone()
    } else if !b_paese.is_empty() {
        b_paese.clone()
    } else {
        "IT".to_owned()
    };
    let buyer_name = {
        let name = client
            .as_ref()
            .map(|c| c.name.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| inv.client_name.trim().to_owned());
        if name.is_empty() {
            "Customer".to_owned()
        } else {
            name.chars().take(80).collect()
        }
    };
    let seller_street = {
        let street = setting("company_street")?;
        if street.trim().is_empty() {
            setting("company_address")?
        } else {
            street
        }
    };
    let seller_country = {
        let c = setting("company_country")?.to_uppercase();
        if c.is_empty() { "IT".into() } else { c }
    };
    let buyer_street = client
        .as_ref()
        .map(|c| {
            let s = trim_opt(c.street.as_deref());
            if s.is_empty() {
                trim_opt(c.address.as_deref())
            } else {
                s
            }
        })
        .unwrap_or_default();
    let cap = |postcode: &str, country: &str| -> String {
        let digits: String = postcode.chars().filter(|c| c.is_ascii_digit()).collect();
        if country != "IT" || digits.is_empty() {
            "00000".into()
        } else {
            format!("{digits:0>5}").chars().take(5).collect()
        }
    };
    let seller_cap = cap(&setting("company_postcode")?, &seller_country);
    let seller_city: String = {
        let c = setting("company_city")?;
        if c.trim().is_empty() {
            "N/A".to_owned()
        } else {
            c
        }
    };
    let seller_address: String = {
        let s = seller_street.trim();
        if s.is_empty() {
            "N/A".to_owned()
        } else {
            s.chars().take(60).collect()
        }
    };
    let seller_prov = trim_opt(Some(&setting("company_provincia")?)).to_uppercase();
    let buyer_cap = cap(
        &trim_opt(client.as_ref().and_then(|c| c.postcode.as_deref())),
        &buyer_country,
    );
    let buyer_city: String = {
        let c = trim_opt(client.as_ref().and_then(|c| c.city.as_deref()));
        if c.is_empty() {
            "N/A".to_owned()
        } else {
            c.chars().take(60).collect()
        }
    };
    let buyer_address: String = {
        let s = buyer_street.trim();
        if s.is_empty() {
            "N/A".to_owned()
        } else {
            s.chars().take(60).collect()
        }
    };
    let buyer_prov = trim_opt(client.as_ref().and_then(|c| c.provincia.as_deref())).to_uppercase();
    let tax_rate = note.tax_rate;
    let vat_category = {
        let raw = note
            .vat_category
            .clone()
            .or_else(|| inv.vat_category.clone())
            .map(|c| c.trim().to_uppercase())
            .filter(|c| !c.is_empty());
        match raw {
            Some(c) => c,
            None => {
                let default = setting("invoices_default_vat_category")?
                    .trim()
                    .to_uppercase();
                if default.is_empty() {
                    "S".to_owned()
                } else {
                    default
                }
            }
        }
    };
    let exemption_code = {
        let own = trim_opt(inv.vat_exemption_code.as_deref());
        if own.is_empty() {
            setting("invoices_default_vat_exemption_code")?
                .trim()
                .to_owned()
        } else {
            own
        }
    };
    let exemption = {
        let own = trim_opt(inv.vat_exemption_reason.as_deref());
        if own.is_empty() {
            setting("invoices_default_vat_exemption_reason")?
                .trim()
                .to_owned()
        } else {
            own
        }
    };
    let natura = resolve_natura(&vat_category, tax_rate, &exemption_code);
    let rif_norm = if natura.is_some() {
        exemption
    } else {
        String::new()
    };
    let formato = {
        let c = codice_dest.chars().collect::<Vec<_>>();
        if c.len() == 6 && codice_dest != "000000" && codice_dest != "XXXXXX" {
            "FPA12"
        } else {
            "FPR12"
        }
    };
    let issue_date = note.issue_date.unwrap_or(inv.issue_date);
    let currency = if note.currency_code.trim().is_empty() {
        inv.currency_code.clone()
    } else {
        note.currency_code.clone()
    };
    let currency = currency.to_uppercase().chars().take(3).collect::<String>();

    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<p:FatturaElettronica xmlns:p=\"{FATTURAPA_NS}\" versione=\"{formato}\">"
    ));
    xml.push_str("<FatturaElettronicaHeader>");
    xml.push_str("<DatiTrasmissione>");
    xml.push_str(&format!(
        "<IdTrasmittente><IdPaese>IT</IdPaese>{}</IdTrasmittente>",
        tag("IdCodice", &transmitter, "")
    ));
    xml.push_str(&tag("ProgressivoInvio", &progressivo, ""));
    xml.push_str(&tag("FormatoTrasmissione", formato, ""));
    xml.push_str(&tag(
        "CodiceDestinatario",
        if codice_dest.is_empty() {
            "0000000"
        } else {
            &codice_dest
        },
        "",
    ));
    if let Some(pec) = pec_dest.as_deref()
        && codice_dest == "0000000"
    {
        xml.push_str(&tag("PECDestinatario", pec, ""));
    }
    xml.push_str("</DatiTrasmissione>");
    xml.push_str("<CedentePrestatore><DatiAnagrafici>");
    if !s_codice.is_empty() {
        xml.push_str(&format!(
            "<IdFiscaleIVA>{}<IdCodice>{}</IdCodice></IdFiscaleIVA>",
            tag("IdPaese", &s_paese, ""),
            esc(&s_codice)
        ));
    }
    if let Some(cf) = s_cf.as_deref() {
        xml.push_str(&tag("CodiceFiscale", cf, ""));
    }
    xml.push_str(&format!(
        "<Anagrafica>{}</Anagrafica>",
        tag(
            "Denominazione",
            &{
                let name = setting("company_name")?.trim().to_owned();
                if name.is_empty() {
                    "Company".to_owned()
                } else {
                    name.chars().take(80).collect::<String>()
                }
            },
            ""
        )
    ));
    let regime = setting("company_regime_fiscale")?;
    xml.push_str(&tag(
        "RegimeFiscale",
        if regime.trim().is_empty() {
            "RF01"
        } else {
            &regime
        },
        "",
    ));
    xml.push_str("</DatiAnagrafici><Sede>");
    xml.push_str(&tag("Indirizzo", &seller_address, ""));
    xml.push_str(&tag("CAP", &seller_cap, ""));
    xml.push_str(&tag(
        "Comune",
        &seller_city.chars().take(60).collect::<String>(),
        "",
    ));
    if seller_country == "IT" && !seller_prov.is_empty() {
        xml.push_str(&tag(
            "Provincia",
            &seller_prov.chars().take(2).collect::<String>(),
            "",
        ));
    }
    xml.push_str(&tag(
        "Nazione",
        &seller_country.chars().take(2).collect::<String>(),
        "",
    ));
    xml.push_str("</Sede></CedentePrestatore>");
    xml.push_str("<CessionarioCommittente><DatiAnagrafici>");
    if !b_codice.is_empty() {
        xml.push_str(&format!(
            "<IdFiscaleIVA>{}<IdCodice>{}</IdCodice></IdFiscaleIVA>",
            tag(
                "IdPaese",
                if b_paese.is_empty() {
                    &buyer_country
                } else {
                    &b_paese
                },
                ""
            ),
            esc(&b_codice)
        ));
    }
    if let Some(cf) = b_cf.as_deref() {
        xml.push_str(&tag("CodiceFiscale", cf, ""));
    }
    xml.push_str(&format!(
        "<Anagrafica>{}</Anagrafica>",
        tag("Denominazione", &buyer_name, "")
    ));
    xml.push_str("</DatiAnagrafici><Sede>");
    xml.push_str(&tag("Indirizzo", &buyer_address, ""));
    xml.push_str(&tag("CAP", &buyer_cap, ""));
    xml.push_str(&tag("Comune", &buyer_city, ""));
    if buyer_country == "IT" && !buyer_prov.is_empty() {
        xml.push_str(&tag(
            "Provincia",
            &buyer_prov.chars().take(2).collect::<String>(),
            "",
        ));
    }
    xml.push_str(&tag(
        "Nazione",
        &buyer_country.chars().take(2).collect::<String>(),
        "",
    ));
    xml.push_str("</Sede></CessionarioCommittente>");
    xml.push_str("</FatturaElettronicaHeader>");
    xml.push_str("<FatturaElettronicaBody><DatiGenerali><DatiGeneraliDocumento>");
    xml.push_str(&tag("TipoDocumento", "TD04", ""));
    xml.push_str(&tag("Divisa", &currency, ""));
    xml.push_str(&tag("Data", &iso(issue_date), ""));
    xml.push_str(&tag(
        "Numero",
        &note.credit_number.chars().take(20).collect::<String>(),
        "",
    ));
    xml.push_str(&tag(
        "ImportoTotaleDocumento",
        &money(note.total_amount, d),
        "",
    ));
    xml.push_str("</DatiGeneraliDocumento>");
    xml.push_str("<DatiFattureCollegate>");
    xml.push_str(&tag(
        "IdDocumento",
        &inv.invoice_number.chars().take(20).collect::<String>(),
        "",
    ));
    xml.push_str(&tag("Data", &iso(inv.issue_date), ""));
    xml.push_str("</DatiFattureCollegate>");
    if let Some(cig) = inv.cig.as_deref().filter(|s| !s.trim().is_empty()) {
        xml.push_str("<DatiOrdineAcquisto>");
        xml.push_str(&tag(
            "IdDocumento",
            &inv.invoice_number.chars().take(20).collect::<String>(),
            "",
        ));
        xml.push_str(&tag(
            "CodiceCIG",
            &cig.chars().take(15).collect::<String>(),
            "",
        ));
        if let Some(cup) = inv.cup.as_deref().filter(|s| !s.trim().is_empty()) {
            xml.push_str(&tag(
                "CodiceCUP",
                &cup.chars().take(15).collect::<String>(),
                "",
            ));
        }
        xml.push_str("</DatiOrdineAcquisto>");
    }
    xml.push_str("</DatiGenerali><DatiBeniServizi>");
    let lines: Vec<(String, Dec4, Dec4, Dec4, Dec4, Dec4, Dec4)> = if items.is_empty() {
        let sub = if note.subtotal.is_zero() {
            note.amount
        } else {
            note.subtotal
        };
        vec![(
            note.reason.clone().unwrap_or_else(|| "Services".into()),
            Dec4::from_int(1).unwrap_or(Dec4::ZERO),
            sub,
            sub,
            tax_rate,
            Dec4::ZERO,
            Dec4::ZERO,
        )]
    } else {
        items
            .iter()
            .map(|i| {
                (
                    if i.description.trim().is_empty() {
                        "Item".into()
                    } else {
                        i.description.clone()
                    },
                    i.quantity,
                    i.unit_price,
                    i.total_amount,
                    i.tax_rate.unwrap_or(tax_rate),
                    i.discount_percent,
                    i.discount_amount,
                )
            })
            .collect()
    };
    for (
        index,
        (description, quantity, unit_price, total, line_rate, discount_percent, discount_amount),
    ) in lines.iter().enumerate()
    {
        xml.push_str("<DettaglioLinee>");
        xml.push_str(&tag("NumeroLinea", &(index + 1).to_string(), ""));
        xml.push_str(&tag(
            "Descrizione",
            &description.chars().take(1000).collect::<String>(),
            "",
        ));
        xml.push_str(&tag("Quantita", &number_text(*quantity), ""));
        xml.push_str(&tag("PrezzoUnitario", &number_text(*unit_price), ""));
        if !discount_percent.is_zero() || !discount_amount.is_zero() {
            xml.push_str("<ScontoMaggiorazione>");
            xml.push_str(&tag("Tipo", "SC", ""));
            if !discount_percent.is_zero() {
                xml.push_str(&tag("Percentuale", &money(*discount_percent, 2), ""));
            }
            if !discount_amount.is_zero() {
                xml.push_str(&tag("Importo", &money(*discount_amount, 2), ""));
            }
            xml.push_str("</ScontoMaggiorazione>");
        }
        xml.push_str(&tag("PrezzoTotale", &money(*total, 2), ""));
        xml.push_str(&tag("AliquotaIVA", &rate_text(*line_rate), ""));
        if let Some(n) = natura.as_deref() {
            xml.push_str(&tag("Natura", n, ""));
        }
        xml.push_str("</DettaglioLinee>");
    }
    let rows: Vec<(Dec4, Dec4, Dec4)> = if tax_rows.is_empty() {
        vec![(tax_rate, note.subtotal, note.tax_amount)]
    } else {
        tax_rows
            .iter()
            .filter(|row| row.kind == "first")
            .map(|row| (row.rate, row.taxable, row.amount))
            .collect()
    };
    for (row_rate, taxable, tax) in rows {
        let riep_natura = if vat_category == "S" {
            None
        } else {
            category_natura(&vat_category, row_rate)
        };
        xml.push_str("<DatiRiepilogo>");
        xml.push_str(&tag("AliquotaIVA", &rate_text(row_rate), ""));
        if let Some(n) = riep_natura {
            xml.push_str(&tag("Natura", n, ""));
        }
        xml.push_str(&tag("ImponibileImporto", &money(taxable, d), ""));
        xml.push_str(&tag("Imposta", &money(tax, d), ""));
        xml.push_str(&tag("EsigibilitaIVA", "I", ""));
        if !rif_norm.trim().is_empty() && riep_natura.is_some() {
            xml.push_str(&tag(
                "RiferimentoNormativo",
                &rif_norm.chars().take(100).collect::<String>(),
                "",
            ));
        }
        xml.push_str("</DatiRiepilogo>");
    }
    xml.push_str("</DatiBeniServizi>");
    let iban = setting("company_iban")?;
    if !iban.trim().is_empty() {
        xml.push_str("<DatiPagamento>");
        xml.push_str(&tag("CondizioniPagamento", "TP02", ""));
        xml.push_str("<DettaglioPagamento>");
        xml.push_str(&tag("ModalitaPagamento", "MP05", ""));
        xml.push_str(&tag("ImportoPagamento", &money(note.total_amount, d), ""));
        xml.push_str(&tag(
            "IBAN",
            &iban
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>(),
            "",
        ));
        xml.push_str("</DettaglioPagamento></DatiPagamento>");
    }
    xml.push_str("</FatturaElettronicaBody></FatturaElettronica>");
    Ok((xml.into_bytes(), filename))
}
