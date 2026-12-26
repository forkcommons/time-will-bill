//! Validation gates for UBL and CII exports, and the optional veraPDF call.

use std::process::Command;

use roxmltree::{Document, Node};

use crate::cii::resolve_vat_category;
use crate::model::{ClientInfo, EInvoice, Office};
use crate::ubl::{CAC_NS, CBC_NS, PEPPOL_BIS3_CUSTOMIZATION_ID};

const CII_NS_RSM: &str = "urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100";
const CII_NS_RAM: &str =
    "urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100";

fn parse_error(e: roxmltree::Error) -> String {
    format!("Invalid XML: {e}")
}

fn child<'a, 'i>(node: Node<'a, 'i>, ns: &str, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| {
        c.is_element()
            && c.tag_name().name() == name
            && c.tag_name().namespace().unwrap_or("") == ns
    })
}

fn children<'a, 'i>(node: Node<'a, 'i>, ns: &str, name: &str) -> Vec<Node<'a, 'i>> {
    node.children()
        .filter(|c| {
            c.is_element()
                && c.tag_name().name() == name
                && c.tag_name().namespace().unwrap_or("") == ns
        })
        .collect()
}

fn text_of(node: Node<'_, '_>) -> String {
    node.text().unwrap_or("").trim().to_owned()
}

fn child_text(node: Node<'_, '_>, ns: &str, name: &str) -> Option<String> {
    child(node, ns, name).map(text_of).filter(|t| !t.is_empty())
}

/// Check UBL XML is well-formed and contains Invoice root.
pub fn validate_ubl_wellformed(ubl_xml: &str) -> (bool, Vec<String>) {
    let mut messages = Vec::new();
    match Document::parse(ubl_xml) {
        Ok(doc) => {
            let root = doc.root_element();
            let local_name = root.tag_name().name();
            if local_name != "Invoice" {
                messages.push("Root element is not an Invoice.".to_owned());
                return (false, messages);
            }
            (true, messages)
        }
        Err(e) => {
            messages.push(parse_error(e));
            (false, messages)
        }
    }
}

/// Validate UBL against Peppol BIS Billing 3.0 structural requirements.
pub fn validate_ubl_peppol_bis3(ubl_xml: &str) -> (bool, Vec<String>) {
    let mut issues = Vec::new();
    let ok = validate_ubl_wellformed(ubl_xml);
    if !ok.0 {
        return ok;
    }
    let doc = match Document::parse(ubl_xml) {
        Ok(d) => d,
        Err(e) => return (false, vec![parse_error(e)]),
    };
    let root = doc.root_element();
    let find_text = |name: &str| child_text(root, CBC_NS, name);

    match find_text("CustomizationID") {
        None => issues.push("Missing cbc:CustomizationID (BT-24)".to_owned()),
        Some(cust) if !cust.contains(PEPPOL_BIS3_CUSTOMIZATION_ID) => {
            issues.push(format!(
                "CustomizationID does not reference Peppol BIS 3.0: {cust}"
            ));
        }
        _ => {}
    }
    if find_text("ProfileID").is_none() {
        issues.push("Missing cbc:ProfileID (BT-23)".to_owned());
    }
    if find_text("ID").is_none() {
        issues.push("Missing cbc:ID (BT-1, Invoice number)".to_owned());
    }
    match find_text("InvoiceTypeCode") {
        None => issues.push("Missing cbc:InvoiceTypeCode (BT-3)".to_owned()),
        Some(code) if !matches!(code.as_str(), "380" | "381" | "384" | "389" | "751") => {
            issues.push(format!("Unusual InvoiceTypeCode: {code}"));
        }
        _ => {}
    }
    if find_text("IssueDate").is_none() {
        issues.push("Missing cbc:IssueDate (BT-2)".to_owned());
    }
    if find_text("DocumentCurrencyCode").is_none() {
        issues.push("Missing cbc:DocumentCurrencyCode (BT-5)".to_owned());
    }
    if find_text("BuyerReference").is_none() {
        issues.push("Missing cbc:BuyerReference (BT-10, required by Peppol)".to_owned());
    }
    match child(root, CAC_NS, "AccountingSupplierParty") {
        None => issues.push("Missing AccountingSupplierParty".to_owned()),
        Some(supplier) => {
            if let Some(party) = child(supplier, CAC_NS, "Party") {
                match child(party, CBC_NS, "EndpointID") {
                    None => issues.push("Supplier missing EndpointID".to_owned()),
                    Some(ep) if text_of(ep).is_empty() => {
                        issues.push("Supplier missing EndpointID".to_owned());
                    }
                    Some(ep) => {
                        if ep.attribute("schemeID").unwrap_or("").trim().is_empty() {
                            issues
                                .push("Supplier EndpointID missing schemeID attribute".to_owned());
                        }
                    }
                }
            }
        }
    }
    match child(root, CAC_NS, "AccountingCustomerParty") {
        None => issues.push("Missing AccountingCustomerParty".to_owned()),
        Some(customer) => {
            if let Some(party) = child(customer, CAC_NS, "Party") {
                let missing = match child(party, CBC_NS, "EndpointID") {
                    None => true,
                    Some(ep) => text_of(ep).is_empty(),
                };
                if missing {
                    issues.push("Customer missing EndpointID".to_owned());
                }
            }
        }
    }
    let lines = children(root, CAC_NS, "InvoiceLine");
    if lines.is_empty() {
        issues.push("No InvoiceLine elements found (at least one required)".to_owned());
    }
    for (i, line) in lines.iter().enumerate() {
        if let Some(qty) = child(*line, CBC_NS, "InvoicedQuantity")
            && qty.attribute("unitCode").unwrap_or("").is_empty()
        {
            issues.push(format!(
                "InvoiceLine {}: InvoicedQuantity missing unitCode attribute",
                i + 1
            ));
        }
    }
    if child(root, CAC_NS, "TaxTotal").is_none() {
        issues.push("Missing TaxTotal".to_owned());
    }
    match child(root, CAC_NS, "LegalMonetaryTotal") {
        None => issues.push("Missing LegalMonetaryTotal".to_owned()),
        Some(total) => {
            if child(total, CBC_NS, "PayableAmount").is_none() {
                issues.push("Missing PayableAmount in LegalMonetaryTotal".to_owned());
            }
        }
    }
    (issues.is_empty(), issues)
}

/// Check CII XML is well-formed and contains CrossIndustryInvoice root.
pub fn validate_cii_wellformed(cii_xml: &str) -> (bool, Vec<String>) {
    let mut messages = Vec::new();
    match Document::parse(cii_xml) {
        Ok(doc) => {
            let root = doc.root_element();
            let local_name = root.tag_name().name();
            if local_name != "CrossIndustryInvoice" {
                messages.push(format!(
                    "Root element is '{local_name}', expected 'CrossIndustryInvoice'."
                ));
                return (false, messages);
            }
            (true, messages)
        }
        Err(e) => {
            messages.push(parse_error(e));
            (false, messages)
        }
    }
}

/// Validate CII XML against EN 16931 / Factur-X structural requirements.
pub fn validate_cii_en16931(cii_xml: &str) -> (bool, Vec<String>) {
    let mut issues = Vec::new();
    let ok = validate_cii_wellformed(cii_xml);
    if !ok.0 {
        return ok;
    }
    let doc = match Document::parse(cii_xml) {
        Ok(d) => d,
        Err(e) => return (false, vec![parse_error(e)]),
    };
    let root = doc.root_element();

    match child(root, CII_NS_RSM, "ExchangedDocumentContext") {
        None => issues.push("Missing ExchangedDocumentContext".to_owned()),
        Some(ctx) => {
            let guideline = child(
                ctx,
                CII_NS_RAM,
                "GuidelineSpecifiedDocumentContextParameter",
            )
            .and_then(|p| child(p, CII_NS_RAM, "ID"))
            .map(text_of)
            .filter(|t| !t.is_empty());
            if guideline.is_none() {
                issues.push("Missing GuidelineSpecifiedDocumentContextParameter/ID".to_owned());
            }
        }
    }
    match child(root, CII_NS_RSM, "ExchangedDocument") {
        None => issues.push("Missing ExchangedDocument".to_owned()),
        Some(doc_node) => {
            if child_text(doc_node, CII_NS_RAM, "ID").is_none() {
                issues.push("Missing ExchangedDocument/ID (BT-1, Invoice number)".to_owned());
            }
            if child_text(doc_node, CII_NS_RAM, "TypeCode").is_none() {
                issues.push("Missing ExchangedDocument/TypeCode (BT-3)".to_owned());
            }
            if child(doc_node, CII_NS_RAM, "IssueDateTime").is_none() {
                issues.push("Missing ExchangedDocument/IssueDateTime (BT-2)".to_owned());
            }
        }
    }
    let txn = match child(root, CII_NS_RSM, "SupplyChainTradeTransaction") {
        Some(t) => t,
        None => {
            issues.push("Missing SupplyChainTradeTransaction".to_owned());
            return (false, issues);
        }
    };
    let agreement = child(txn, CII_NS_RAM, "ApplicableHeaderTradeAgreement");
    match agreement {
        None => issues.push("Missing ApplicableHeaderTradeAgreement".to_owned()),
        Some(agreement) => {
            match child(agreement, CII_NS_RAM, "SellerTradeParty") {
                None => issues.push("Missing SellerTradeParty".to_owned()),
                Some(seller) => {
                    if child_text(seller, CII_NS_RAM, "Name").is_none() {
                        issues.push("SellerTradeParty missing Name".to_owned());
                    }
                    if let Some(addr) = child(seller, CII_NS_RAM, "PostalTradeAddress")
                        && child_text(addr, CII_NS_RAM, "CountryID").is_none()
                    {
                        issues.push(
                            "Seller postal address present but CountryID (BT-55) is missing"
                                .to_owned(),
                        );
                    }
                }
            }
            match child(agreement, CII_NS_RAM, "BuyerTradeParty") {
                None => issues.push("Missing BuyerTradeParty".to_owned()),
                Some(buyer) => {
                    if child_text(buyer, CII_NS_RAM, "Name").is_none() {
                        issues.push("BuyerTradeParty missing Name".to_owned());
                    }
                    if let Some(addr) = child(buyer, CII_NS_RAM, "PostalTradeAddress")
                        && child_text(addr, CII_NS_RAM, "CountryID").is_none()
                    {
                        issues.push(
                            "Buyer postal address present but CountryID is missing".to_owned(),
                        );
                    }
                }
            }
        }
    }
    match child(txn, CII_NS_RAM, "ApplicableHeaderTradeSettlement") {
        None => issues.push("Missing ApplicableHeaderTradeSettlement".to_owned()),
        Some(settlement) => {
            if child(settlement, CII_NS_RAM, "InvoiceCurrencyCode").is_none() {
                issues.push("Missing InvoiceCurrencyCode (BT-5)".to_owned());
            }
            match child(
                settlement,
                CII_NS_RAM,
                "SpecifiedTradeSettlementHeaderMonetarySummation",
            ) {
                None => issues
                    .push("Missing SpecifiedTradeSettlementHeaderMonetarySummation".to_owned()),
                Some(summation) => {
                    if child(summation, CII_NS_RAM, "GrandTotalAmount").is_none() {
                        issues.push("Missing GrandTotalAmount".to_owned());
                    }
                    if let Some(tta) = child(summation, CII_NS_RAM, "TaxTotalAmount")
                        && tta.attribute("currencyID").unwrap_or("").trim().is_empty()
                    {
                        issues.push("TaxTotalAmount missing currencyID attribute".to_owned());
                    }
                    if child(summation, CII_NS_RAM, "DuePayableAmount").is_none() {
                        issues.push("Missing DuePayableAmount".to_owned());
                    }
                }
            }
            if let Some(header_tax) = child(settlement, CII_NS_RAM, "ApplicableTradeTax") {
                let cat_txt =
                    child_text(header_tax, CII_NS_RAM, "CategoryCode").unwrap_or_default();
                if matches!(cat_txt.as_str(), "E" | "AE" | "K" | "G" | "O")
                    && child(header_tax, CII_NS_RAM, "ExemptionReason").is_none()
                {
                    issues.push(format!(
                        "CategoryCode {cat_txt} requires ExemptionReason (BT-120)"
                    ));
                }
                if cat_txt == "Z" && child(header_tax, CII_NS_RAM, "ExemptionReason").is_some() {
                    issues
                        .push("CategoryCode Z must not have ExemptionReason (BR-Z-10)".to_owned());
                }
                for (label, bt) in [("Seller", "BT-40"), ("Buyer", "BT-55")] {
                    let Some(agreement) = agreement else { continue };
                    let party_name = if label == "Seller" {
                        "SellerTradeParty"
                    } else {
                        "BuyerTradeParty"
                    };
                    let Some(party) = child(agreement, CII_NS_RAM, party_name) else {
                        continue;
                    };
                    match child(party, CII_NS_RAM, "PostalTradeAddress") {
                        None => issues.push(format!("{label} missing PostalTradeAddress ({bt})")),
                        Some(addr) => {
                            if child_text(addr, CII_NS_RAM, "CountryID").is_none() {
                                issues.push(format!("{label} missing CountryID ({bt})"));
                            }
                        }
                    }
                }
            }
        }
    }
    let lines = children(txn, CII_NS_RAM, "IncludedSupplyChainTradeLineItem");
    if lines.is_empty() {
        issues.push("No IncludedSupplyChainTradeLineItem (at least one required)".to_owned());
    }
    for (i, line) in lines.iter().enumerate() {
        let has_name = child(*line, CII_NS_RAM, "SpecifiedTradeProduct")
            .map(|p| child(p, CII_NS_RAM, "Name").is_some())
            .unwrap_or(false);
        if !has_name {
            issues.push(format!(
                "Line {}: missing SpecifiedTradeProduct/Name",
                i + 1
            ));
        }
        if let Some(delivery) = child(*line, CII_NS_RAM, "SpecifiedLineTradeDelivery")
            && let Some(qty) = child(delivery, CII_NS_RAM, "BilledQuantity")
            && qty.attribute("unitCode").unwrap_or("").is_empty()
        {
            issues.push(format!(
                "Line {}: BilledQuantity missing unitCode attribute",
                i + 1
            ));
        }
    }
    (issues.is_empty(), issues)
}

/// Pre-export checks for Factur-X / ZUGFeRD when embedding is enabled.
pub fn validate_facturx_prerequisites(
    invoice: &EInvoice,
    office: &Office,
    client: Option<&ClientInfo>,
) -> (bool, Vec<String>) {
    if !office.invoices_zugferd_pdf {
        return (true, Vec::new());
    }
    let mut issues = Vec::new();
    let seller_country = {
        let c = office.company_country.trim();
        if c.is_empty() {
            office.peppol_sender_country.trim()
        } else {
            c
        }
    };
    if seller_country.is_empty() {
        issues.push(
            "Seller country is missing. Set Company Country in Admin → Settings → Company Branding (or Peppol Sender Country)."
                .to_owned(),
        );
    }
    let mut buyer_country: Option<String> = None;
    let mut buyer_vat: Option<String> = None;
    if let Some(client) = client {
        let pick = |s: &str| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_owned())
            }
        };
        buyer_country = pick(client.country.as_deref().unwrap_or(""))
            .or_else(|| pick(&client.custom("peppol_country")))
            .or_else(|| pick(&client.custom("country")))
            .or_else(|| pick(&client.custom("country_code")));
        buyer_vat = pick(client.vat_id.as_deref().unwrap_or(""))
            .or_else(|| pick(&client.custom("vat_id")))
            .or_else(|| pick(&client.custom("tax_id")));
    }
    if buyer_country.is_none() {
        issues.push(
            "Buyer country is missing. Set the client's Country (ISO alpha-2) for Factur-X compliance."
                .to_owned(),
        );
    }
    let choice = resolve_vat_category(invoice, Some(office));
    if choice.category == "AE" && buyer_vat.is_none() {
        issues.push(
            "VAT category AE (reverse charge) requires the buyer's VAT ID on the client."
                .to_owned(),
        );
    }
    if office.company_name.trim().is_empty() {
        issues.push("Company name is missing in Admin → Settings.".to_owned());
    }
    (issues.is_empty(), issues)
}

/// Run the veraPDF program on PDF bytes, when a path is set.
pub fn validate_pdfa_verapdf(
    pdf_bytes: &[u8],
    verapdf_path: &str,
    timeout_s: u64,
) -> (bool, Vec<String>) {
    let path = verapdf_path.trim();
    if path.is_empty() || !std::path::Path::new(path).is_file() {
        return (true, Vec::new());
    }
    let names: Vec<String> = pdf_bytes
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect();
    let tmp = std::env::temp_dir().join(format!(
        "twb-verapdf-{}-{}.pdf",
        std::process::id(),
        names.join("")
    ));
    if std::fs::write(&tmp, pdf_bytes).is_err() {
        return (
            false,
            vec!["Could not write temp PDF for veraPDF validation".to_owned()],
        );
    }
    let mut child = match Command::new(path)
        .arg(&tmp)
        .args(["--format", "text"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            if e.kind() == std::io::ErrorKind::NotFound {
                return (false, vec![format!("veraPDF not found at {path}")]);
            }
            return (false, vec![e.to_string()]);
        }
    };
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if start.elapsed().as_secs() >= timeout_s {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(_) => break None,
        }
    };
    let output = child.wait_with_output().ok();
    let _ = std::fs::remove_file(&tmp);
    let Some(status) = status else {
        return (false, vec!["veraPDF validation timed out.".to_owned()]);
    };
    let mut messages = Vec::new();
    if !status.success() {
        messages.push(format!(
            "veraPDF exited with code {}",
            status.code().unwrap_or(-1)
        ));
    }
    if let Some(output) = output {
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        for line in format!("{out}\n{err}").lines() {
            let line = line.trim();
            let lower = line.to_lowercase();
            if !line.is_empty()
                && (lower.contains("failed")
                    || lower.contains("error")
                    || lower.contains("invalid"))
            {
                messages.push(line.chars().take(500).collect());
            }
        }
        if messages.is_empty() && !out.trim().is_empty() {
            messages.push("veraPDF reported issues (see full output).".to_owned());
            for line in out.lines().take(10) {
                if !line.trim().is_empty() {
                    messages.push(line.trim().chars().take(300).collect());
                }
            }
        }
    }
    messages.truncate(20);
    (
        status.success() && messages.iter().all(|m| !m.contains("exited")),
        messages,
    )
}
