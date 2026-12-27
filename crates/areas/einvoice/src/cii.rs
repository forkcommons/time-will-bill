//! CII (Cross-Industry Invoice) generator for Factur-X / ZUGFeRD.

use twb_core::{Dec4, Result};
use twb_taxes::words::{VatChoice, VatFields, resolve_vat_category as tax_vat_choice};

use crate::model::{ECreditNote, EInvoice, EItem, Office, Party, date_102, money};
use crate::util::{rate_text, sha256_hex, take_chars};
use crate::xml::Xml;

pub const NS_RSM: &str = "urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100";
pub const NS_RAM: &str =
    "urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100";
pub const NS_UDT: &str = "urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100";
pub const NS_QDT: &str = "urn:un:unece:uncefact:data:standard:QualifiedDataType:100";
/// The guideline id (BT-24) of the Factur-X EN 16931 profile, as the Factur-X 1.0 specification
/// lists it. The official EN 16931 check (FX-SCH-A-000556) accepts this value only.
pub const FACTURX_GUIDELINE_EN16931: &str = "urn:cen.eu:en16931:2017";

/// The Factur-X profile name of a guideline id (BT-24), as the XMP `fx:ConformanceLevel` field
/// needs it (Factur-X 1.0 specification, "Factur-X profiles").
pub fn profile_name(guideline_id: &str) -> Option<&'static str> {
    match guideline_id.trim() {
        "urn:factur-x.eu:1p0:minimum" => Some("MINIMUM"),
        "urn:factur-x.eu:1p0:basicwl" => Some("BASIC WL"),
        "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic" => Some("BASIC"),
        "urn:cen.eu:en16931:2017" => Some("EN 16931"),
        // The old program wrote this EN 16931 id; still name the profile when reading one.
        "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:en16931" => Some("EN 16931"),
        "urn:cen.eu:en16931:2017#conformant#urn:factur-x.eu:1p0:extended" => Some("EXTENDED"),
        "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0" => {
            Some("XRECHNUNG")
        }
        _ => None,
    }
}

/// The Factur-X profile name decided from the CII document itself: its
/// `GuidelineSpecifiedDocumentContextParameter/ID` (BT-24).
pub fn profile_name_of_document(xml: &str) -> Option<&'static str> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let guideline = doc
        .descendants()
        .find(|n| {
            n.is_element() && n.tag_name().name() == "GuidelineSpecifiedDocumentContextParameter"
        })?
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "ID")?
        .text()
        .map(str::trim)?;
    profile_name(guideline)
}

fn is_exemption(category: &str) -> bool {
    matches!(category, "E" | "AE" | "K" | "G" | "O")
}

/// Resolve VAT category, rate, exemption reason and code.
pub fn resolve_vat_category(invoice: &EInvoice, office: Option<&Office>) -> VatChoice {
    let bill = VatFields {
        category: invoice.vat_category.clone(),
        reason: invoice.vat_exemption_reason.clone(),
        code: invoice.vat_exemption_code.clone(),
    };
    let office_fields = office
        .map(|o| VatFields {
            category: Some(o.invoices_default_vat_category.clone()),
            reason: Some(o.invoices_default_vat_exemption_reason.clone()),
            code: Some(o.invoices_default_vat_exemption_code.clone()),
        })
        .unwrap_or_default();
    tax_vat_choice(invoice.tax_rate, &bill, &office_fields)
}

fn money4(v: Dec4) -> String {
    let q = v.round_to(4).unwrap_or(v);
    let two = q.round_to(2).unwrap_or(q);
    if two == q {
        two.format(2).unwrap_or_else(|_| two.to_string())
    } else {
        let text = q.to_string();
        if text.contains('.') {
            let trimmed = text.trim_end_matches('0').trim_end_matches('.');
            if let Some((whole, frac)) = trimmed.split_once('.') {
                let frac = if frac.len() < 2 {
                    format!("{frac:0<2}")
                } else {
                    frac.to_owned()
                };
                format!("{whole}.{frac}")
            } else {
                trimmed.to_owned()
            }
        } else {
            text
        }
    }
}

fn qty(v: Dec4) -> String {
    v.format(2).unwrap_or_else(|_| v.to_string())
}

fn unit_code_for_line(item: &EItem, description: &str) -> String {
    if let Some(explicit) = item.unit_code.as_deref() {
        let u = explicit.trim().to_uppercase();
        if matches!(u.as_str(), "HUR" | "H" | "HR" | "HOUR" | "HOURS") {
            return "HUR".to_owned();
        }
        if u.chars().count() == 3 {
            return u;
        }
    }
    let desc = description.to_lowercase();
    if ["hour", "stunden", "uur", "heure"]
        .iter()
        .any(|k| desc.contains(k))
    {
        return "HUR".to_owned();
    }
    if item.time_entry_id.is_some() {
        return "HUR".to_owned();
    }
    "C62".to_owned()
}

fn text_el(x: &mut Xml, tag: &str, text: Option<&str>) {
    if let Some(value) = text.map(str::trim).filter(|v| !v.is_empty()) {
        x.leaf(tag, value, &[]);
    }
}

fn money_el(x: &mut Xml, tag: &str, value: Dec4, currency: Option<&str>, decimals: u32) {
    let text = if decimals == 4 {
        money4(value)
    } else {
        money(value, 2)
    };
    match currency {
        Some(c) => x.leaf(tag, &text, &[("currencyID", c)]),
        None => x.leaf(tag, &text, &[]),
    };
}

fn date_el(x: &mut Xml, date: Option<twb_core::Date>) {
    let text = date
        .map(date_102)
        .unwrap_or_else(|| chrono::Utc::now().format("%Y%m%d").to_string());
    x.leaf("udt:DateTimeString", &text, &[("format", "102")]);
}

fn build_party(x: &mut Xml, tag: &str, party: &Party, is_seller: bool) {
    x.open(tag, &[]);
    text_el(x, "ram:Name", Some(&party.name));
    if is_seller
        && (party.email.as_deref().is_some_and(|v| !v.trim().is_empty())
            || party.phone.as_deref().is_some_and(|v| !v.trim().is_empty()))
    {
        x.open("ram:DefinedTradeContact", &[]);
        if let Some(phone) = party
            .phone
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.open("ram:TelephoneUniversalCommunication", &[]);
            text_el(x, "ram:CompleteNumber", Some(phone));
            x.close("ram:TelephoneUniversalCommunication");
        }
        if let Some(email) = party
            .email
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.open("ram:EmailURIUniversalCommunication", &[]);
            text_el(x, "ram:URIID", Some(email));
            x.close("ram:EmailURIUniversalCommunication");
        }
        x.close("ram:DefinedTradeContact");
    }
    let line_one = party
        .street
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| {
            party
                .address_line
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        });
    let has_address = line_one.is_some()
        || party.city.as_deref().is_some_and(|v| !v.trim().is_empty())
        || party
            .postcode
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty())
        || party
            .country_code
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty());
    if has_address {
        x.open("ram:PostalTradeAddress", &[]);
        text_el(x, "ram:PostcodeCode", party.postcode.as_deref());
        text_el(x, "ram:LineOne", line_one);
        text_el(x, "ram:CityName", party.city.as_deref());
        text_el(x, "ram:CountryID", party.country_code.as_deref());
        x.close("ram:PostalTradeAddress");
    }
    if !party.endpoint_id.trim().is_empty() && !party.endpoint_scheme_id.trim().is_empty() {
        x.open("ram:URIUniversalCommunication", &[]);
        x.leaf(
            "ram:URIID",
            party.endpoint_id.trim(),
            &[("schemeID", party.endpoint_scheme_id.trim())],
        );
        x.close("ram:URIUniversalCommunication");
    }
    if let Some(tax_id) = party
        .tax_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        x.open("ram:SpecifiedTaxRegistration", &[]);
        x.leaf("ram:ID", tax_id, &[("schemeID", "VA")]);
        x.close("ram:SpecifiedTaxRegistration");
    }
    x.close(tag);
}

#[allow(clippy::too_many_arguments)]
fn add_line(
    x: &mut Xml,
    line_id: &mut usize,
    description: &str,
    quantity: Dec4,
    unit_price: Dec4,
    line_total: Dec4,
    item: Option<&EItem>,
    line_tax_rate: Option<Dec4>,
    line_vat_category: Option<&str>,
    tax_category: &str,
    tax_rate: Dec4,
) {
    let id = *line_id;
    *line_id += 1;
    x.open("ram:IncludedSupplyChainTradeLineItem", &[]);
    x.open("ram:AssociatedDocumentLineDocument", &[]);
    x.text_lit("ram:LineID", &id.to_string());
    x.close("ram:AssociatedDocumentLineDocument");
    x.open("ram:SpecifiedTradeProduct", &[]);
    text_el(x, "ram:Name", Some(&take_chars(description, 200)));
    x.close("ram:SpecifiedTradeProduct");
    x.open("ram:SpecifiedLineTradeAgreement", &[]);
    x.open("ram:NetPriceProductTradePrice", &[]);
    money_el(x, "ram:ChargeAmount", unit_price, None, 4);
    x.close("ram:NetPriceProductTradePrice");
    x.close("ram:SpecifiedLineTradeAgreement");
    x.open("ram:SpecifiedLineTradeDelivery", &[]);
    let code = match item {
        Some(it) => unit_code_for_line(it, description),
        None => "C62".to_owned(),
    };
    x.leaf("ram:BilledQuantity", &qty(quantity), &[("unitCode", &code)]);
    x.close("ram:SpecifiedLineTradeDelivery");
    x.open("ram:SpecifiedLineTradeSettlement", &[]);
    x.open("ram:ApplicableTradeTax", &[]);
    x.text_lit("ram:TypeCode", "VAT");
    let eff_rate = line_tax_rate.unwrap_or(tax_rate);
    let eff_cat = line_vat_category
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(tax_category);
    x.text_lit("ram:CategoryCode", eff_cat);
    x.text_lit("ram:RateApplicablePercent", &rate_text(eff_rate));
    x.close("ram:ApplicableTradeTax");
    x.open("ram:SpecifiedTradeSettlementLineMonetarySummation", &[]);
    money_el(x, "ram:LineTotalAmount", line_total, None, 2);
    x.close("ram:SpecifiedTradeSettlementLineMonetarySummation");
    x.close("ram:SpecifiedLineTradeSettlement");
    x.close("ram:IncludedSupplyChainTradeLineItem");
}

impl Xml {
    fn text_lit(&mut self, tag: &str, text: &str) -> &mut Self {
        self.leaf(tag, text, &[])
    }
}

/// Build a CII CrossIndustryInvoice XML for Factur-X / ZUGFeRD.
/// `type_code` is EN 16931 BT-3 (380 = invoice, 381 = credit note).
/// Returns `(xml_string_utf8, sha256_hex)`.
pub fn build_invoice(
    invoice: &EInvoice,
    seller: &Party,
    buyer: &Party,
    office: Option<&Office>,
    type_code: &str,
) -> Result<(String, String)> {
    twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount)?;
    let currency = if invoice.currency_code.trim().is_empty() {
        "EUR"
    } else {
        invoice.currency_code.trim()
    };
    let choice = resolve_vat_category(invoice, office);
    let tax_category = choice.category;
    let tax_rate = choice.rate;
    let exemption_reason = choice.reason;
    let exemption_code = choice.code;

    let mut x = Xml::new();
    x.open(
        "rsm:CrossIndustryInvoice",
        &[
            ("xmlns:rsm", NS_RSM),
            ("xmlns:ram", NS_RAM),
            ("xmlns:udt", NS_UDT),
            ("xmlns:qdt", NS_QDT),
        ],
    );
    x.open("rsm:ExchangedDocumentContext", &[]);
    x.open("ram:GuidelineSpecifiedDocumentContextParameter", &[]);
    text_el(&mut x, "ram:ID", Some(FACTURX_GUIDELINE_EN16931));
    x.close("ram:GuidelineSpecifiedDocumentContextParameter");
    x.close("rsm:ExchangedDocumentContext");

    x.open("rsm:ExchangedDocument", &[]);
    let number = if invoice.number.trim().is_empty() {
        invoice.id.to_string()
    } else {
        invoice.number.trim().to_owned()
    };
    text_el(&mut x, "ram:ID", Some(&number));
    text_el(
        &mut x,
        "ram:TypeCode",
        Some(if type_code.trim().is_empty() {
            "380"
        } else {
            type_code
        }),
    );
    x.open("ram:IssueDateTime", &[]);
    date_el(&mut x, invoice.issue_date);
    x.close("ram:IssueDateTime");
    if let Some(notes) = invoice
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        x.open("ram:IncludedNote", &[]);
        text_el(&mut x, "ram:Content", Some(notes));
        x.close("ram:IncludedNote");
    }
    x.close("rsm:ExchangedDocument");

    x.open("rsm:SupplyChainTradeTransaction", &[]);
    let mut line_id = 1usize;
    for item in &invoice.items {
        add_line(
            &mut x,
            &mut line_id,
            &item.description,
            item.quantity,
            item.unit_price,
            item.line_total,
            Some(item),
            item.tax_rate,
            item.vat_category.as_deref(),
            &tax_category,
            tax_rate,
        );
    }
    for item in &invoice.others {
        add_line(
            &mut x,
            &mut line_id,
            &item.description,
            item.quantity,
            item.unit_price,
            item.line_total,
            Some(item),
            None,
            None,
            &tax_category,
            tax_rate,
        );
    }
    if line_id == 1 {
        add_line(
            &mut x,
            &mut line_id,
            "Invoice",
            Dec4::from_int(1)?,
            invoice.total_amount,
            invoice.total_amount,
            None,
            None,
            None,
            &tax_category,
            tax_rate,
        );
    }

    x.open("ram:ApplicableHeaderTradeAgreement", &[]);
    let buyer_ref = {
        let pick = |v: Option<&str>| {
            v.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        pick(invoice.buyer_reference.as_deref())
            .or_else(|| pick(invoice.project_name.as_deref()))
            .or_else(|| pick(Some(invoice.number.as_str())))
            .unwrap_or_else(|| invoice.id.to_string())
    };
    text_el(&mut x, "ram:BuyerReference", Some(&buyer_ref));
    build_party(&mut x, "ram:SellerTradeParty", seller, true);
    build_party(&mut x, "ram:BuyerTradeParty", buyer, false);
    x.close("ram:ApplicableHeaderTradeAgreement");
    x.close_self("ram:ApplicableHeaderTradeDelivery");

    x.open("ram:ApplicableHeaderTradeSettlement", &[]);
    text_el(&mut x, "ram:InvoiceCurrencyCode", Some(currency));
    if let Some(iban) = seller
        .iban
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        x.open("ram:SpecifiedTradeSettlementPaymentMeans", &[]);
        text_el(&mut x, "ram:TypeCode", Some("58"));
        text_el(&mut x, "ram:Information", Some(invoice.number.trim()));
        x.open("ram:PayeePartyCreditorFinancialAccount", &[]);
        text_el(&mut x, "ram:IBANID", Some(&iban.replace(' ', "")));
        x.close("ram:PayeePartyCreditorFinancialAccount");
        if let Some(bic) = seller
            .bic
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            x.open("ram:PayeeSpecifiedCreditorFinancialInstitution", &[]);
            text_el(&mut x, "ram:BICID", Some(&bic.replace(' ', "")));
            x.close("ram:PayeeSpecifiedCreditorFinancialInstitution");
        }
        x.close("ram:SpecifiedTradeSettlementPaymentMeans");
    }
    if !invoice.tax_groups.is_empty() {
        for grp in &invoice.tax_groups {
            x.open("ram:ApplicableTradeTax", &[]);
            money_el(&mut x, "ram:CalculatedAmount", grp.tax, None, 2);
            text_el(&mut x, "ram:TypeCode", Some("VAT"));
            let grp_cat = if grp.category.trim().is_empty() {
                tax_category.as_str()
            } else {
                grp.category.trim()
            };
            if is_exemption(grp_cat)
                && let Some(reason) = exemption_reason.as_deref()
            {
                text_el(&mut x, "ram:ExemptionReason", Some(reason));
            }
            money_el(&mut x, "ram:BasisAmount", grp.taxable, None, 2);
            text_el(&mut x, "ram:CategoryCode", Some(grp_cat));
            if is_exemption(grp_cat)
                && let Some(code) = exemption_code.as_deref()
            {
                text_el(&mut x, "ram:ExemptionReasonCode", Some(code));
            }
            text_el(
                &mut x,
                "ram:RateApplicablePercent",
                Some(&rate_text(grp.rate)),
            );
            x.close("ram:ApplicableTradeTax");
        }
    } else {
        x.open("ram:ApplicableTradeTax", &[]);
        money_el(&mut x, "ram:CalculatedAmount", invoice.tax_amount, None, 2);
        text_el(&mut x, "ram:TypeCode", Some("VAT"));
        if let Some(reason) = exemption_reason.as_deref() {
            text_el(&mut x, "ram:ExemptionReason", Some(reason));
        }
        money_el(&mut x, "ram:BasisAmount", invoice.subtotal, None, 2);
        text_el(&mut x, "ram:CategoryCode", Some(&tax_category));
        if let Some(code) = exemption_code.as_deref() {
            text_el(&mut x, "ram:ExemptionReasonCode", Some(code));
        }
        text_el(
            &mut x,
            "ram:RateApplicablePercent",
            Some(&rate_text(tax_rate)),
        );
        x.close("ram:ApplicableTradeTax");
    }
    if let Some(due) = invoice.due_date {
        x.open("ram:SpecifiedTradePaymentTerms", &[]);
        x.open("ram:DueDateDateTime", &[]);
        date_el(&mut x, Some(due));
        x.close("ram:DueDateDateTime");
        x.close("ram:SpecifiedTradePaymentTerms");
    }
    let prepaid = invoice.amount_paid;
    let total = invoice.total_amount;
    let mut due_payable = total.sub(prepaid)?;
    if due_payable < Dec4::ZERO {
        due_payable = Dec4::ZERO;
    }
    x.open("ram:SpecifiedTradeSettlementHeaderMonetarySummation", &[]);
    money_el(&mut x, "ram:LineTotalAmount", invoice.subtotal, None, 2);
    money_el(&mut x, "ram:TaxBasisTotalAmount", invoice.subtotal, None, 2);
    money_el(
        &mut x,
        "ram:TaxTotalAmount",
        invoice.tax_amount,
        Some(currency),
        2,
    );
    money_el(
        &mut x,
        "ram:GrandTotalAmount",
        invoice.total_amount,
        None,
        2,
    );
    if prepaid > Dec4::ZERO {
        money_el(&mut x, "ram:TotalPrepaidAmount", prepaid, None, 2);
    }
    money_el(&mut x, "ram:DuePayableAmount", due_payable, None, 2);
    x.close("ram:SpecifiedTradeSettlementHeaderMonetarySummation");
    x.close("ram:ApplicableHeaderTradeSettlement");
    x.close("rsm:SupplyChainTradeTransaction");
    x.close("rsm:CrossIndustryInvoice");
    let xml = x.finish();
    let sha = sha256_hex(&xml);
    Ok((xml, sha))
}

impl Xml {
    fn close_self(&mut self, tag: &str) -> &mut Self {
        self.leaf(tag, "", &[])
    }
}

/// Build CII XML for a credit note (TypeCode 381) referencing the original invoice.
pub fn build_credit_note(
    credit: &ECreditNote,
    invoice: &EInvoice,
    seller: &Party,
    buyer: &Party,
    office: Option<&Office>,
) -> Result<(String, String)> {
    twb_taxes::words::refuse_second_tax(credit.tax2_rate, credit.tax2_amount)?;
    twb_taxes::words::refuse_second_tax(invoice.tax2_rate, invoice.tax2_amount)?;
    let rate = credit.tax_rate;
    let subtotal = credit.subtotal;
    let tax_amount = credit.tax_amount;
    let category = credit
        .vat_category
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if rate > Dec4::ZERO {
                "S".to_owned()
            } else {
                "Z".to_owned()
            }
        });
    let shim = EInvoice {
        id: credit.id,
        number: credit.number.clone(),
        issue_date: credit.issue_date.or(invoice.issue_date),
        due_date: None,
        currency_code: if credit.currency_code.trim().is_empty() {
            if invoice.currency_code.trim().is_empty() {
                "EUR".to_owned()
            } else {
                invoice.currency_code.clone()
            }
        } else {
            credit.currency_code.clone()
        },
        subtotal,
        tax_rate: rate,
        tax_amount,
        tax2_rate: credit.tax2_rate,
        tax2_amount: credit.tax2_amount,
        total_amount: credit.total_amount,
        amount_paid: Dec4::ZERO,
        notes: credit.reason.clone().or_else(|| credit.notes.clone()),
        terms: None,
        buyer_reference: invoice.buyer_reference.clone(),
        payment_terms: None,
        vat_category: credit
            .vat_category
            .clone()
            .or_else(|| invoice.vat_category.clone()),
        vat_exemption_reason: None,
        vat_exemption_code: None,
        cig: None,
        cup: None,
        project_name: None,
        client_id: invoice.client_id,
        client_name: invoice.client_name.clone(),
        client_email: None,
        client_address: None,
        items: credit.items.clone(),
        others: Vec::new(),
        tax_groups: vec![crate::model::TaxGroup {
            category,
            rate,
            taxable: subtotal,
            tax: tax_amount,
        }],
    };
    build_invoice(&shim, seller, buyer, office, "381")
}
