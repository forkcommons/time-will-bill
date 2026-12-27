//! E-invoice rules through the builders and the real doors.

use std::collections::BTreeMap;

use twb_core::axum::routing::{get, post, put};
use twb_core::axum::{Json as AxumJson, Router};
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;
use twb_core::{Date, Dec4};
use twb_einvoice::bridge;
use twb_einvoice::cii;
use twb_einvoice::datev::{self, DatevInvoice};
use twb_einvoice::fatturapa;
use twb_einvoice::identifiers;
use twb_einvoice::model::{
    Attachment, ClientInfo, ECreditNote, EInvoice, EItem, Office, Party, TaxGroup,
};
use twb_einvoice::pdfa3;
use twb_einvoice::ubl::{self, UblOptions};
use twb_einvoice::util;
use twb_einvoice::validators;
use twb_einvoice::xrechnung;
use twb_einvoice::zugferd;

fn dec(text: &str) -> Dec4 {
    Dec4::parse(text).expect("decimal")
}

fn day(text: &str) -> Date {
    Date::parse(text).expect("date")
}

fn sample_invoice() -> EInvoice {
    EInvoice {
        id: 1,
        number: "INV-2026-0001".to_owned(),
        issue_date: Some(day("2026-01-31")),
        due_date: Some(day("2026-03-02")),
        currency_code: "EUR".to_owned(),
        subtotal: dec("200.00"),
        tax_rate: dec("21"),
        tax_amount: dec("42.00"),
        tax2_rate: None,
        tax2_amount: Dec4::ZERO,
        total_amount: dec("242.00"),
        amount_paid: Dec4::ZERO,
        notes: Some("Test invoice notes".to_owned()),
        terms: Some("Payment within 30 days".to_owned()),
        buyer_reference: Some("PO-42".to_owned()),
        payment_terms: Some("Payment within 30 days".to_owned()),
        vat_category: None,
        vat_exemption_reason: None,
        vat_exemption_code: None,
        cig: None,
        cup: None,
        project_name: None,
        client_id: Some(1),
        client_name: "Buyer BV".to_owned(),
        client_email: Some("buyer@example.test".to_owned()),
        client_address: Some("Buyer St 2".to_owned()),
        items: vec![EItem {
            description: "Consulting".to_owned(),
            quantity: dec("2"),
            unit_price: dec("100.00"),
            line_total: dec("200.00"),
            tax_rate: None,
            ..EItem::default()
        }],
        others: Vec::new(),
        tax_groups: vec![TaxGroup {
            category: "S".to_owned(),
            rate: dec("21"),
            taxable: dec("200.00"),
            tax: dec("42.00"),
        }],
    }
}

fn sample_supplier() -> Party {
    Party {
        endpoint_id: "0000000000".to_owned(),
        endpoint_scheme_id: "0208".to_owned(),
        name: "Seller BV".to_owned(),
        tax_id: Some("BE0000000000".to_owned()),
        address_line: Some("Street 1".to_owned()),
        street: Some("Street 1".to_owned()),
        city: Some("Gent".to_owned()),
        postcode: Some("9000".to_owned()),
        country_code: Some("BE".to_owned()),
        email: Some("seller@example.test".to_owned()),
        phone: Some("+32 9 000000".to_owned()),
        ..Party::default()
    }
}

fn sample_customer() -> Party {
    Party {
        endpoint_id: "1111111111".to_owned(),
        endpoint_scheme_id: "0208".to_owned(),
        name: "Buyer BV".to_owned(),
        tax_id: Some("BE1111111111".to_owned()),
        address_line: Some("Buyer St 2".to_owned()),
        street: Some("Buyer St 2".to_owned()),
        city: Some("Brussels".to_owned()),
        postcode: Some("1000".to_owned()),
        country_code: Some("BE".to_owned()),
        email: Some("buyer@example.test".to_owned()),
        ..Party::default()
    }
}

fn sample_office() -> Office {
    Office {
        company_name: "Acme Srl".to_owned(),
        company_street: "Via Roma 1".to_owned(),
        company_postcode: "20121".to_owned(),
        company_city: "Milano".to_owned(),
        company_country: "IT".to_owned(),
        company_provincia: "MI".to_owned(),
        company_tax_id: "IT01234567890".to_owned(),
        company_codice_fiscale: "01234567890".to_owned(),
        company_regime_fiscale: "RF01".to_owned(),
        company_iban: "IT60X0542811101000000123456".to_owned(),
        company_bic: "BPMOIT22XXX".to_owned(),
        company_email: "billing@example.test".to_owned(),
        company_phone: "+39 02 123456".to_owned(),
        company_address: "Via Roma 1, Milano".to_owned(),
        invoices_default_vat_category: "S".to_owned(),
        ..Office::default()
    }
}

fn sample_italian_client() -> ClientInfo {
    ClientInfo {
        id: 1,
        name: "Cliente Spa".to_owned(),
        email: Some("acquisti@example.test".to_owned()),
        street: Some("Corso Italia 10".to_owned()),
        postcode: Some("00187".to_owned()),
        city: Some("Roma".to_owned()),
        country: Some("IT".to_owned()),
        provincia: Some("RM".to_owned()),
        vat_id: Some("IT09876543210".to_owned()),
        codice_fiscale: Some("09876543210".to_owned()),
        sdi_codice_destinatario: Some("ABC1234".to_owned()),
        address: Some("Corso Italia 10".to_owned()),
        custom_fields: BTreeMap::new(),
        ..ClientInfo::default()
    }
}

fn sample_german_office() -> Office {
    Office {
        company_name: "Acme GmbH".to_owned(),
        company_street: "Musterstraße 1".to_owned(),
        company_postcode: "10115".to_owned(),
        company_city: "Berlin".to_owned(),
        company_country: "DE".to_owned(),
        company_tax_id: "DE123456789".to_owned(),
        company_phone: "+49 30 123456".to_owned(),
        company_email: "billing@example.test".to_owned(),
        company_iban: "DE89370400440532013000".to_owned(),
        company_bic: "COBADEFFXXX".to_owned(),
        company_address: "Musterstraße 1, Berlin".to_owned(),
        peppol_sender_country: "DE".to_owned(),
        invoice_terms: "Zahlbar innerhalb 30 Tagen.".to_owned(),
        invoices_default_vat_category: "S".to_owned(),
        ..Office::default()
    }
}

fn sample_german_client() -> ClientInfo {
    ClientInfo {
        id: 2,
        name: "Behörde".to_owned(),
        street: Some("Amtstraße 2".to_owned()),
        postcode: Some("80331".to_owned()),
        city: Some("München".to_owned()),
        country: Some("DE".to_owned()),
        vat_id: Some("DE987654321".to_owned()),
        address: Some("Amtstraße 2".to_owned()),
        email: Some("einkauf@example.test".to_owned()),
        phone: Some("+49 89 123456".to_owned()),
        leitweg_id: Some("993-470090002-90".to_owned()),
        ..ClientInfo::default()
    }
}

// ---------------------------------------------------------------------------
// Builders
// ---------------------------------------------------------------------------

#[test]
fn ubl_invoice_has_the_peppol_rules_and_attachments() {
    let mut invoice = sample_invoice();
    let fake_pdf = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();
    let attachment = Attachment {
        document_id: "INV-2026-0001".to_owned(),
        filename: "INV-2026-0001.pdf".to_owned(),
        mime_code: "application/pdf".to_owned(),
        content: fake_pdf.clone(),
        description: Some("Commercial invoice (PDF)".to_owned()),
    };
    let duplicate = Attachment {
        filename: "inv-2026-0001.PDF".to_owned(),
        ..attachment.clone()
    };
    let (xml, sha) = ubl::build_invoice(
        &invoice,
        &sample_supplier(),
        &sample_customer(),
        &[attachment.clone(), duplicate],
        &UblOptions::default(),
    )
    .expect("ubl");
    assert_eq!(sha.len(), 64);
    let (passed, issues) = validators::validate_ubl_peppol_bis3(&xml);
    assert!(passed, "{issues:?}");
    assert!(xml.contains("<cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode>"));
    assert!(xml.contains("unitCode=\"C62\""));
    assert!(xml.contains("<cbc:BuyerReference>PO-42</cbc:BuyerReference>"));
    assert_eq!(xml.matches("<cbc:EmbeddedDocumentBinaryObject").count(), 1);
    let adr = xml.find("AdditionalDocumentReference").unwrap();
    let supplier = xml.find("AccountingSupplierParty").unwrap();
    assert!(adr < supplier, "attachment must come before the parties");
    assert!(!xml.contains("DocumentTypeCode"));
    // Base64 payload round-trips.
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &fake_pdf);
    assert!(xml.contains(&encoded));

    // Prepaid amount is capped and payable is total minus prepaid.
    invoice.amount_paid = dec("300.00");
    let (xml, _) = ubl::build_invoice(
        &invoice,
        &sample_supplier(),
        &sample_customer(),
        &[],
        &UblOptions::default(),
    )
    .expect("ubl");
    assert!(xml.contains("<cbc:PrepaidAmount currencyID=\"EUR\">242.00</cbc:PrepaidAmount>"));
    assert!(xml.contains("<cbc:PayableAmount currencyID=\"EUR\">0.00</cbc:PayableAmount>"));
}

#[test]
fn ubl_refuses_a_second_tax() {
    let mut invoice = sample_invoice();
    invoice.tax2_rate = Some(dec("5"));
    let err = ubl::build_invoice(
        &invoice,
        &sample_supplier(),
        &sample_customer(),
        &[],
        &UblOptions::default(),
    )
    .unwrap_err();
    assert!(err.message.contains("second tax"));
}

#[test]
fn fatturapa_structure_codice_natura_and_filename() {
    assert!(fatturapa::fatturapa_export_available());
    assert_eq!(fatturapa::progressivo_from_id(1), "00001");
    assert_eq!(
        fatturapa::build_fatturapa_filename("01234567890", "00001"),
        "IT01234567890_00001.xml"
    );
    let client = sample_italian_client();
    assert_eq!(fatturapa::determine_formato(&client), "FPR12");
    let pa_client = ClientInfo {
        sdi_codice_destinatario: Some("UFABC1".to_owned()),
        ..sample_italian_client()
    };
    assert_eq!(fatturapa::determine_formato(&pa_client), "FPA12");
    assert_eq!(fatturapa::resolve_codice_destinatario(&client).0, "ABC1234");
    let pec_client = ClientInfo {
        sdi_codice_destinatario: None,
        pec_email: Some("pec@example.test".to_owned()),
        ..sample_italian_client()
    };
    assert_eq!(
        fatturapa::resolve_codice_destinatario(&pec_client),
        ("0000000".to_owned(), Some("pec@example.test".to_owned()))
    );
    let foreign = ClientInfo {
        sdi_codice_destinatario: None,
        pec_email: None,
        country: Some("DE".to_owned()),
        provincia: None,
        vat_id: Some("DE123456789".to_owned()),
        codice_fiscale: None,
        postcode: Some("10115".to_owned()),
        ..sample_italian_client()
    };
    assert_eq!(
        fatturapa::resolve_codice_destinatario(&foreign).0,
        "XXXXXXX"
    );

    let mut invoice = sample_invoice();
    invoice.items[0].description = "Consulenza".to_owned();
    invoice.number = "FT-2026-1".to_owned();
    invoice.tax_rate = dec("22");
    invoice.tax_amount = dec("44.00");
    invoice.total_amount = dec("244.00");
    invoice.tax_groups = vec![TaxGroup {
        category: "S".to_owned(),
        rate: dec("22"),
        taxable: dec("200.00"),
        tax: dec("44.00"),
    }];
    invoice.cig = Some("Z1234567890".to_owned());
    invoice.cup = Some("J12C3400010001".to_owned());
    let (xml, filename, sha) =
        fatturapa::build_fatturapa_xml(&invoice, &sample_office(), &client, "0002A")
            .expect("fattura");
    assert!(xml.contains("versione=\"FPR12\""));
    assert!(xml.contains("FatturaElettronicaHeader"));
    assert!(xml.contains("CedentePrestatore"));
    assert!(xml.contains("CessionarioCommittente"));
    assert!(xml.contains("DettaglioLinee"));
    assert!(xml.contains("DatiRiepilogo"));
    assert!(xml.contains("ABC1234"));
    assert!(xml.contains("Consulenza"));
    assert!(xml.contains("CodiceCIG"));
    assert!(xml.contains("CodiceCUP"));
    assert_eq!(filename, "IT01234567890_0002A.xml");
    assert_eq!(sha.len(), 64);

    let pa_xml = fatturapa::build_fatturapa_xml(&invoice, &sample_office(), &pa_client, "00001")
        .expect("pa")
        .0;
    assert!(pa_xml.contains("versione=\"FPA12\""));

    // Foreign buyer: XXXXXXX and 00000 CAP, no provincia complaint.
    let issues = fatturapa::validate_fatturapa_ready(&invoice, &sample_office(), Some(&foreign));
    assert!(
        !issues
            .iter()
            .any(|m| m.contains("provincia") && m.contains("Client"))
    );
    let foreign_xml = fatturapa::build_fatturapa_xml(&invoice, &sample_office(), &foreign, "00001")
        .expect("foreign")
        .0;
    assert!(foreign_xml.contains("XXXXXXX"));
    assert!(foreign_xml.contains(">00000<"));

    // PEC fallback.
    let pec_xml = fatturapa::build_fatturapa_xml(&invoice, &sample_office(), &pec_client, "00001")
        .expect("pec")
        .0;
    assert!(pec_xml.contains("PECDestinatario"));
    assert!(pec_xml.contains("pec@example.test"));

    // Natura for zero rate.
    let exempt = EInvoice {
        tax_rate: Dec4::ZERO,
        tax_amount: Dec4::ZERO,
        total_amount: dec("200.00"),
        vat_category: Some("E".to_owned()),
        ..sample_invoice()
    };
    assert_eq!(
        fatturapa::resolve_natura(&exempt, &sample_office(), Dec4::ZERO),
        Some("N4".to_owned())
    );
    let (natura_xml, _, _) =
        fatturapa::build_fatturapa_xml(&exempt, &sample_office(), &client, "00001")
            .expect("natura");
    assert!(natura_xml.contains("<Natura>N4</Natura>"));

    // Missing recipient fails validation.
    let bad_client = ClientInfo {
        sdi_codice_destinatario: None,
        pec_email: None,
        ..sample_italian_client()
    };
    let issues = fatturapa::validate_fatturapa_ready(&invoice, &sample_office(), Some(&bad_client));
    assert!(
        issues
            .iter()
            .any(|m| m.contains("Codice Destinatario") || m.contains("PEC"))
    );

    let (cn_bytes, cn_filename) = fatturapa::build_fatturapa_credit_note_xml(
        &sample_credit_note(),
        &sample_invoice(),
        &sample_office(),
        &client,
    )
    .expect("credit");
    let cn_xml = String::from_utf8(cn_bytes).expect("utf8");
    assert!(cn_xml.contains("<TipoDocumento>TD04</TipoDocumento>"));
    assert!(cn_xml.contains("<DatiFattureCollegate>"));
    assert!(cn_xml.contains("<IdDocumento>INV-2026-0001</IdDocumento>"));
    assert!(cn_filename.ends_with(".xml"));
}

fn sample_credit_note() -> ECreditNote {
    ECreditNote {
        id: 5,
        number: "CN-2026-1".to_owned(),
        issue_date: Some(day("2026-02-01")),
        currency_code: "EUR".to_owned(),
        subtotal: dec("100.00"),
        tax_rate: dec("21"),
        tax_amount: dec("21.00"),
        tax2_rate: None,
        tax2_amount: Dec4::ZERO,
        total_amount: dec("121.00"),
        vat_category: Some("S".to_owned()),
        reason: Some("Correction".to_owned()),
        notes: None,
        items: vec![EItem {
            description: "Consulting".to_owned(),
            quantity: dec("1"),
            unit_price: dec("100.00"),
            line_total: dec("100.00"),
            tax_rate: Some(dec("21")),
            ..EItem::default()
        }],
    }
}

#[test]
fn cii_invoice_has_the_facturx_rules() {
    let invoice = sample_invoice();
    let (xml, sha) = cii::build_invoice(
        &invoice,
        &sample_supplier(),
        &sample_customer(),
        Some(&sample_office()),
        "380",
    )
    .expect("cii");
    assert_eq!(sha.len(), 64);
    assert!(xml.contains(cii::FACTURX_GUIDELINE_EN16931));
    assert_eq!(cii::FACTURX_GUIDELINE_EN16931, "urn:cen.eu:en16931:2017");
    assert_eq!(
        cii::profile_name_of_document(&xml),
        Some("EN 16931"),
        "the profile name comes from the CII document itself"
    );
    assert_eq!(
        cii::profile_name("urn:factur-x.eu:1p0:minimum"),
        Some("MINIMUM")
    );
    assert_eq!(
        cii::profile_name("urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic"),
        Some("BASIC")
    );
    assert!(xml.contains(">380<"));
    assert!(xml.contains("20260131"));
    assert!(xml.contains("format=\"102\""));
    assert!(xml.contains("BuyerReference"));
    assert!(xml.contains("PO-42"));
    assert!(xml.contains("IncludedNote"));
    assert!(xml.contains("SpecifiedTaxRegistration"));
    assert!(xml.contains("schemeID=\"VA\""));
    assert!(xml.contains("URIUniversalCommunication"));
    assert!(!xml.contains("SpecifiedLegalOrganization"));
    assert!(xml.contains("PostcodeCode"));
    assert!(xml.find("PostcodeCode").unwrap() < xml.find("LineOne").unwrap());
    assert!(
        xml.find("IncludedSupplyChainTradeLineItem").unwrap()
            < xml.find("ApplicableHeaderTradeAgreement").unwrap()
    );
    assert_eq!(xml.matches("currencyID=\"EUR\"").count(), 1);
    let (passed, issues) = validators::validate_cii_en16931(&xml);
    assert!(passed, "{issues:?}");

    // ZUGFeRD zero-rated Z has no exemption reason.
    let z_invoice = EInvoice {
        tax_rate: Dec4::ZERO,
        tax_amount: Dec4::ZERO,
        total_amount: dec("200.00"),
        vat_category: Some("Z".to_owned()),
        tax_groups: vec![TaxGroup {
            category: "Z".to_owned(),
            rate: Dec4::ZERO,
            taxable: dec("200.00"),
            tax: Dec4::ZERO,
        }],
        ..sample_invoice()
    };
    let (z_xml, _) = cii::build_invoice(
        &z_invoice,
        &sample_supplier(),
        &sample_customer(),
        Some(&sample_office()),
        "380",
    )
    .expect("z");
    assert!(!z_xml.contains("ExemptionReason"));
    assert!(validators::validate_cii_en16931(&z_xml).0);

    // Reverse charge AE gets the reason and code.
    let ae_invoice = EInvoice {
        tax_rate: Dec4::ZERO,
        tax_amount: Dec4::ZERO,
        total_amount: dec("200.00"),
        vat_category: Some("AE".to_owned()),
        tax_groups: vec![TaxGroup {
            category: "AE".to_owned(),
            rate: Dec4::ZERO,
            taxable: dec("200.00"),
            tax: Dec4::ZERO,
        }],
        ..sample_invoice()
    };
    let (ae_xml, _) = cii::build_invoice(
        &ae_invoice,
        &sample_supplier(),
        &sample_customer(),
        Some(&sample_office()),
        "380",
    )
    .expect("ae");
    assert!(ae_xml.contains(">AE<"));
    assert!(ae_xml.contains("Reverse charge"));
    assert!(ae_xml.contains("VATEX-EU-AE"));
    assert!(validators::validate_cii_en16931(&ae_xml).0);

    // Prepaid amount and due payable.
    let paid = EInvoice {
        amount_paid: dec("50.00"),
        ..sample_invoice()
    };
    let (paid_xml, _) = cii::build_invoice(
        &paid,
        &sample_supplier(),
        &sample_customer(),
        Some(&sample_office()),
        "380",
    )
    .expect("paid");
    assert!(paid_xml.contains("TotalPrepaidAmount"));
    assert!(paid_xml.contains("192.00"));

    // Credit note type 381.
    let (cn_xml, _) = cii::build_credit_note(
        &sample_credit_note(),
        &sample_invoice(),
        &sample_supplier(),
        &sample_customer(),
        Some(&sample_office()),
    )
    .expect("cii cn");
    assert!(cn_xml.contains(">381<"));
    assert!(cn_xml.contains("Correction"));
}

#[test]
fn xrechnung_has_its_customization_leitweg_and_payment_means() {
    let mut invoice = sample_invoice();
    invoice.buyer_reference = None;
    invoice.number = "INV-2026-1".to_owned();
    invoice.tax_rate = dec("19");
    invoice.tax_amount = dec("38.00");
    invoice.total_amount = dec("238.00");
    invoice.items[0].unit_price = dec("100.00");
    invoice.items[0].line_total = dec("200.00");
    invoice.tax_groups = vec![TaxGroup {
        category: "S".to_owned(),
        rate: dec("19"),
        taxable: dec("200.00"),
        tax: dec("38.00"),
    }];
    assert!(xrechnung::xrechnung_export_available());
    let office = sample_german_office();
    let client = sample_german_client();
    assert_eq!(
        xrechnung::effective_buyer_reference(&invoice, &client),
        "993-470090002-90"
    );
    let (xml, sha) =
        xrechnung::build_xrechnung_ubl_invoice_xml(&invoice, &office, &client).expect("xrechnung");
    assert_eq!(sha.len(), 64);
    assert!(xml.contains(xrechnung::XRECHNUNG_30_CUSTOMIZATION_ID));
    assert!(xml.contains("<cbc:BuyerReference>993-470090002-90</cbc:BuyerReference>"));
    assert!(xml.contains("DE89370400440532013000"));
    assert!(xml.contains("PaymentMeans"));
    assert!(xml.contains("PaymentTerms"));
    assert!(xml.contains("StreetName"));
    assert!(xml.contains("CityName"));
    assert!(xml.contains("PostalZone"));

    let mut bad_client = sample_german_client();
    bad_client.leitweg_id = None;
    let issues = xrechnung::validate_xrechnung_ready(&invoice, &office, Some(&bad_client));
    assert!(
        issues
            .iter()
            .any(|m| m.contains("Leitweg") || m.contains("BT-10"))
    );

    let minimal =
        xrechnung::build_minimal_xrechnung_xml(&invoice, "Seller GmbH", "Buyer GmbH", "EUR")
            .expect("minimal");
    assert!(minimal.contains(xrechnung::XRECHNUNG_30_CUSTOMIZATION_ID));

    let (cn_xml, _) = xrechnung::build_xrechnung_ubl_credit_note_xml(
        &sample_credit_note(),
        &invoice,
        &office,
        &client,
    )
    .expect("xrechnung cn");
    assert!(cn_xml.contains(xrechnung::XRECHNUNG_30_CUSTOMIZATION_ID));
    assert!(cn_xml.contains("CreditNoteTypeCode"));
}

#[test]
fn validators_report_missing_parts() {
    let ubl = r#"<?xml version="1.0"?><Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"><ID>INV-001</ID></Invoice>"#;
    assert!(validators::validate_ubl_wellformed(ubl).0);
    assert!(!validators::validate_ubl_wellformed("<bad>").0);
    assert!(!validators::validate_ubl_wellformed("<NotInvoice/>").0);
    let (_, issues) = validators::validate_ubl_peppol_bis3(ubl);
    assert!(issues.iter().any(|i| i.contains("BuyerReference")));
    assert!(issues.iter().any(|i| i.contains("InvoiceLine")));

    let cii = r#"<?xml version="1.0"?><rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100"><x/></rsm:CrossIndustryInvoice>"#;
    assert!(validators::validate_cii_wellformed(cii).0);
    assert!(!validators::validate_cii_wellformed("<bad").0);
    let (_, issues) = validators::validate_cii_en16931(cii);
    assert!(issues.iter().any(|i| i.contains("ExchangedDocument")));

    // Factur-X prerequisites.
    let mut office = sample_office();
    office.invoices_zugferd_pdf = true;
    office.company_country = String::new();
    office.peppol_sender_country = String::new();
    let invoice = sample_invoice();
    let (ok, issues) = validators::validate_facturx_prerequisites(&invoice, &office, None);
    assert!(!ok);
    assert!(issues.iter().any(|i| i.contains("Seller country")));
    assert!(issues.iter().any(|i| i.contains("Buyer country")));
}

#[test]
fn datev_csv_has_the_header_and_a_booking_line() {
    let invoices = vec![DatevInvoice {
        total_amount: dec("121.50"),
        issue_date: Some(day("2026-02-03")),
        invoice_number: "INV-2026-0001".to_owned(),
        id: 1,
        client_name: Some("Client; Name".to_owned()),
    }];
    let csv = datev::build_datev_buchungsstapel(&invoices, "12345", "678", "8400", "10000", None);
    assert!(csv.contains("\"EXTF\";700;21;\"Buchungsstapel\""));
    assert!(csv.contains("\"12345\";\"678\""));
    assert!(csv.contains("121,50;H;EUR"));
    assert!(csv.contains("0302"));
    assert!(csv.contains("INV-2026-0001"));
    assert!(csv.contains("Client, Name"));
}

#[test]
fn identifiers_are_checked() {
    assert_eq!(
        identifiers::validate_scheme_id(Some("0088"), "scheme").unwrap(),
        "0088"
    );
    assert!(identifiers::validate_scheme_id(Some(""), "scheme").is_err());
    assert_eq!(
        identifiers::validate_endpoint_id(Some(" 9915:BE0123456789 "), "endpoint").unwrap(),
        "9915:BE0123456789"
    );
    assert!(identifiers::validate_endpoint_id(Some(""), "endpoint").is_err());
    assert!(identifiers::validate_endpoint_id(Some("bad id!"), "endpoint").is_err());
    let ((s_ep, s_sch), (r_ep, r_sch)) = identifiers::validate_participant_identifiers(
        "9915:BE111",
        "9915",
        "0088:1234567890123",
        "0088",
    )
    .unwrap();
    assert_eq!((s_ep.as_str(), s_sch.as_str()), ("9915:BE111", "9915"));
    assert_eq!(
        (r_ep.as_str(), r_sch.as_str()),
        ("0088:1234567890123", "0088")
    );
    assert!(identifiers::validate_participant_identifiers("", "9915", "0088:123", "0088").is_err());
    assert_eq!(
        twb_einvoice::transport::participant_identifier_to_hostname("0123456789", "0208"),
        "0123456789.0208.iso6523-actorid-up.iso6523.org"
    );
    assert_eq!(
        twb_einvoice::transport::get_sml_base_url(None),
        "https://edelivery.tech.ec.europa.eu/edelivery-sml"
    );
    assert!(util::bool_env("yes", false));
    assert!(!util::bool_env("no", true));
    assert!(util::bool_env("", true));
    let as4 = twb_einvoice::transport::build_as4_message(
        "<Invoice><ID>1</ID></Invoice>",
        "9915:BE111",
        "9915",
        "0088:123",
        "0088",
        "INV-1",
    );
    let as4_text = String::from_utf8_lossy(&as4);
    assert!(as4_text.contains("application/gzip"));
    assert!(as4_text.contains("MessageId"));
    let summary = twb_einvoice::inbound::parse_ubl_summary(SAMPLE_UBL);
    assert_eq!(summary.document_number.as_deref(), Some("SUP-42"));
    assert_eq!(summary.total_amount.as_deref(), Some("121"));
    assert_eq!(
        summary.supplier_peppol_id.as_deref(),
        Some("0208:0999999999")
    );
    assert_eq!(
        twb_einvoice::inbound::bridge_base_url_from_access_point("http://peppol-bridge:8088/send/"),
        Some("http://peppol-bridge:8088".to_owned())
    );
    assert_eq!(
        twb_einvoice::inbound::bridge_base_url_from_access_point(""),
        None
    );
}

#[test]
fn getpeppr_fingerprint_ignores_the_embedded_pdf_only() {
    let att = "<cac:AdditionalDocumentReference><cbc:ID>A</cbc:ID><cac:Attachment>\
               <cbc:EmbeddedDocumentBinaryObject mimeCode=\"application/pdf\" filename=\"a.pdf\">QUJD\
               </cbc:EmbeddedDocumentBinaryObject></cac:Attachment></cac:AdditionalDocumentReference>";
    let ref_po =
        "<cac:AdditionalDocumentReference><cbc:ID>PO-1</cbc:ID></cac:AdditionalDocumentReference>";
    let base = format!(
        "<Invoice><cbc:ID>INV-1</cbc:ID>{ref_po}{att}<cac:AccountingSupplierParty/></Invoice>"
    );
    let without =
        format!("<Invoice><cbc:ID>INV-1</cbc:ID>{ref_po}<cac:AccountingSupplierParty/></Invoice>");
    assert_eq!(
        bridge::invoice_fingerprint(&base),
        bridge::invoice_fingerprint(&without)
    );
    let other_ref =
        "<cac:AdditionalDocumentReference><cbc:ID>PO-2</cbc:ID></cac:AdditionalDocumentReference>";
    let other = format!(
        "<Invoice><cbc:ID>INV-1</cbc:ID>{other_ref}<cac:AdditionalDocumentReference><cbc:ID>A</cbc:ID><cac:Attachment><cbc:EmbeddedDocumentBinaryObject mimeCode=\"application/pdf\" filename=\"a.pdf\">QUJD</cbc:EmbeddedDocumentBinaryObject></cac:Attachment></cac:AdditionalDocumentReference><cac:AccountingSupplierParty/></Invoice>"
    );
    assert_ne!(
        bridge::invoice_fingerprint(&base),
        bridge::invoice_fingerprint(&other)
    );
    let key1 = bridge::idempotency_key(&base, "INV-1.xml", "0208:1", "20261106");
    let key2 = bridge::idempotency_key(&without, "INV-1.xml", "0208:1", "20261106");
    assert_eq!(key1, key2);
    assert!(key1.starts_with("timetracker-peppol-bridge-20261106-"));
    let key_other = bridge::idempotency_key(&base, "INV-1.xml", "0208:2", "20261106");
    assert_ne!(key1, key_other);
}

#[test]
fn facturx_embedding_and_pdfa3_add_the_markers() {
    let pdf = twb_pdf::render_bill(&twb_pdf::BillDoc::default(), &twb_pdf::Look::default())
        .expect("blank bill pdf");
    let invoice = sample_invoice();
    let office = sample_office();
    let client = sample_italian_client();
    let (out, err) =
        zugferd::embed_zugferd_xml_in_pdf(&pdf, &invoice, &office, Some(&client), true);
    assert!(err.is_none(), "{err:?}");
    assert!(out.len() > pdf.len());
    let doc = lopdf::Document::load_mem(&out).expect("pdf loads");
    let catalog = doc.catalog().expect("catalog");
    assert!(catalog.get(b"AF").is_ok());
    assert!(catalog.get(b"OutputIntents").is_ok());
    let metadata_id = catalog
        .get(b"Metadata")
        .and_then(lopdf::Object::as_reference)
        .expect("metadata ref");
    let stream = doc.get_object(metadata_id).unwrap().as_stream().unwrap();
    let bytes = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    let xmp = String::from_utf8_lossy(&bytes).to_string();
    assert!(xmp.contains("fx:DocumentType") || xmp.to_lowercase().contains("factur-x"));
    assert!(xmp.contains("<fx:ConformanceLevel>EN 16931</fx:ConformanceLevel>"));
    assert!(xmp.contains("pdfaid:part"));
    assert!(xmp.contains("pdfaExtension"));
    assert!(
        out.windows(b"factur-x.xml".len())
            .any(|w| w == b"factur-x.xml")
    );

    // convert_to_pdfa3 on a plain PDF adds identification and an output intent.
    let (converted, err) = pdfa3::convert_to_pdfa3(&pdf);
    assert!(err.is_none(), "{err:?}");
    let doc = lopdf::Document::load_mem(&converted).expect("pdfa loads");
    let catalog = doc.catalog().expect("catalog");
    assert!(catalog.get(b"OutputIntents").is_ok());
    assert!(catalog.get(b"Metadata").is_ok());

    let (same, err) = pdfa3::convert_to_pdfa3(b"not a pdf");
    assert!(err.is_some());
    assert_eq!(same, b"not a pdf");

    let icc = pdfa3::minimal_srgb_icc_profile();
    assert!(icc.len() >= 128);
    assert_eq!(&icc[36..40], b"acsp");
    assert_eq!(&icc[16..20], b"RGB ");
    assert!(pdfa3::facturx_pdfa_extension_schema_xml().contains("pdfaExtension"));
    assert!(pdfa3::facturx_rdf_description().contains("fx:DocumentType"));
    assert!(pdfa3::pdfaid_rdf_description().contains("pdfaid:part"));
    let merged =
        pdfa3::inject_rdf_descriptions("<rdf:RDF></rdf:RDF>", &[pdfa3::pdfaid_rdf_description()]);
    assert!(merged.contains("pdfaid:part"));
    let mut doc = lopdf::Document::load_mem(&pdf).expect("pdf");
    pdfa3::apply_pdfa3_metadata(&mut doc, true, true).expect("meta");
    pdfa3::apply_output_intent(&mut doc).expect("intent");
    assert!(
        doc.catalog()
            .expect("catalog")
            .get(b"OutputIntents")
            .is_ok()
    );
}

// ---------------------------------------------------------------------------
// The program through its doors
// ---------------------------------------------------------------------------

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_stock::area(),
        twb_bills::area(),
        twb_einvoice::area(),
    ])
    .await
}

async fn make_client(app: &TestApp, id: i64, name: &str, custom: Value) {
    let name = name.to_owned();
    let custom = if custom.is_null() {
        None
    } else {
        Some(custom.to_string())
    };
    app.write(move |tx| {
        tx.execute(
            "INSERT OR REPLACE INTO clients
               (id, name, email, address, street, postcode, city, country, vat_id, leitweg_id,
                sdi_codice_destinatario, pec_email, codice_fiscale, provincia, custom_fields,
                created_at, updated_at)
             VALUES (?1, ?2, 'buyer@example.test', 'Street 1', 'Street 1', '1000', 'Brussels', 'BE',
                'BE0123456789', NULL, NULL, NULL, NULL, NULL, ?3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![id, name, custom],
        )?;
        Ok(())
    })
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn make_invoice(
    app: &TestApp,
    owner: i64,
    client_id: i64,
    number: &str,
    status: &str,
    subtotal: &str,
    tax_rate: &str,
    tax: &str,
    total: &str,
) -> i64 {
    let number = number.to_owned();
    let status = status.to_owned();
    let (subtotal, tax_rate, tax, total) = (
        dec(subtotal).raw(),
        dec(tax_rate).raw(),
        dec(tax).raw(),
        dec(total).raw(),
    );
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO invoices
               (invoice_number, client_id, client_name, client_email, client_address, issue_date, due_date,
                status, subtotal, tax_rate, tax_amount, total_amount, amount_paid, currency_code,
                created_by, created_at, updated_at)
             VALUES (?1, ?2, 'Buyer BV', 'buyer@example.test', 'Street 1', '2026-11-07', '2026-12-07',
                ?3, ?4, ?5, ?6, ?7, 0, 'EUR', ?8, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![number, client_id, status, subtotal, tax_rate, tax, total, owner],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items
               (invoice_id, description, quantity, unit_price, total_amount, tax_rate, created_at)
             VALUES (?1, 'Consulting', 10000, 1000000, ?2, NULL, '2026-01-01T00:00:00Z')",
            params![id, subtotal],
        )?;
        Ok(id)
    })
    .await
}

async fn set_settings(app: &TestApp, values: &[(&str, &str)]) {
    let values: Vec<(String, String)> = values
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    app.write(move |tx| {
        for (k, v) in values {
            tx.set_setting(&k, &v)?;
        }
        Ok(())
    })
    .await;
}

fn peppol_client_custom() -> Value {
    json!({"peppol_endpoint_id": "0088:1234567890123", "peppol_scheme_id": "0088"})
}

#[tokio::test]
async fn send_peppol_records_a_transmission_and_marks_the_bill_sent() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(&app, 1, "Peppol Buyer", peppol_client_custom()).await;
    let invoice_id = make_invoice(
        &app,
        admin.user_id,
        1,
        "INV-PEPPOL-1",
        "draft",
        "100.00",
        "21",
        "21.00",
        "121.00",
    )
    .await;
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("peppol_sender_endpoint_id", "9915:987654321"),
            ("peppol_sender_scheme_id", "9915"),
            (
                "peppol_access_point_url",
                "https://access-point.example.test/send",
            ),
            ("peppol_embed_invoice_pdf", "false"),
            ("peppol_verify_after_send", "false"),
        ],
    )
    .await;
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = requests.clone();
    let router = Router::new().route(
        "/send",
        post(move |AxumJson(body): AxumJson<Value>| {
            let seen = seen.clone();
            async move {
                seen.lock()
                    .unwrap()
                    .push(body["payload"]["ubl_xml"].as_str().unwrap_or("").to_owned());
                AxumJson(json!({"message_id": "MSG-123"}))
            }
        }),
    );
    app.stand_in(router).await;

    let reply = admin
        .post(
            &format!("/api/v1/invoices/{invoice_id}/send-peppol"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["pdf_status"], "disabled");
    let tx_id = reply.json["peppol_tx_id"].as_i64().expect("tx id");
    let (status, message_id, xml, invoice_status): (String, Option<String>, String, String) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT status FROM invoice_peppol_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT message_id FROM invoice_peppol_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT ubl_xml FROM invoice_peppol_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT status FROM invoices WHERE id = ?1",
                    [invoice_id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(status, "sent");
    assert_eq!(message_id.as_deref(), Some("MSG-123"));
    assert!(xml.contains("<Invoice"));
    assert_eq!(invoice_status, "sent");
    let sent = requests.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("InvoiceTypeCode"));
}

#[tokio::test]
async fn send_peppol_needs_the_right_person_and_refuses_a_second_tax() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let other = app.member().await;
    make_client(&app, 1, "Peppol Buyer", peppol_client_custom()).await;
    let invoice_id = make_invoice(
        &app,
        member.user_id,
        1,
        "INV-PEPPOL-2",
        "draft",
        "100.00",
        "21",
        "21.00",
        "121.00",
    )
    .await;
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("peppol_sender_endpoint_id", "9915:987654321"),
            ("peppol_sender_scheme_id", "9915"),
            (
                "peppol_access_point_url",
                "https://access-point.example.test/send",
            ),
        ],
    )
    .await;
    // Nobody signed in: 401.
    let anon = app.anonymous();
    assert_eq!(
        anon.post(
            &format!("/api/v1/invoices/{invoice_id}/send-peppol"),
            json!({})
        )
        .await
        .status,
        401
    );
    // Another person's bill: 404.
    assert_eq!(
        other
            .post(
                &format!("/api/v1/invoices/{invoice_id}/send-peppol"),
                json!({})
            )
            .await
            .status,
        404
    );
    // A second tax refuses every e-invoice export.
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET tax2_rate = 500 WHERE id = ?1",
            [invoice_id],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .post(
            &format!("/api/v1/invoices/{invoice_id}/send-peppol"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert!(
        reply.json["error"]
            .as_str()
            .unwrap_or("")
            .contains("second tax")
    );
    let reply = admin
        .get(&format!("/api/v1/invoices/{invoice_id}/ubl"))
        .await;
    assert_eq!(reply.status, 400);
}

#[tokio::test]
async fn export_ubl_xrechnung_and_fatturapa_through_the_doors() {
    let app = app().await;
    let admin = app.admin().await;
    // German client and office for XRechnung.
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, address, street, postcode, city, country, vat_id,
                leitweg_id, custom_fields, created_at, updated_at)
             VALUES (2, 'Behörde', 'einkauf@example.test', 'Amtstraße 2', 'Amtstraße 2', '80331',
                'München', 'DE', 'DE987654321', '993-470090002-90',
                '{\"peppol_endpoint_id\":\"0088:1234567890123\",\"peppol_scheme_id\":\"0088\"}',
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    let invoice_id = make_invoice(
        &app,
        admin.user_id,
        2,
        "INV-2026-1",
        "issued",
        "100.00",
        "19",
        "19.00",
        "119.00",
    )
    .await;
    set_settings(
        &app,
        &[
            ("company_name", "Acme GmbH"),
            ("company_street", "Musterstraße 1"),
            ("company_postcode", "10115"),
            ("company_city", "Berlin"),
            ("company_country", "DE"),
            ("company_tax_id", "DE123456789"),
            ("company_phone", "+49 30 123456"),
            ("company_email", "billing@example.test"),
            ("company_iban", "DE89370400440532013000"),
            ("company_bic", "COBADEFFXXX"),
            ("peppol_sender_endpoint_id", "9915:987654321"),
            ("peppol_sender_scheme_id", "9915"),
        ],
    )
    .await;
    let ubl_reply = admin
        .get(&format!("/api/v1/invoices/{invoice_id}/ubl"))
        .await;
    assert_eq!(ubl_reply.status, 200, "{}", ubl_reply.text());
    assert!(ubl_reply.text().contains("<Invoice"));
    let xr = admin
        .get(&format!("/api/v1/invoices/{invoice_id}/xrechnung"))
        .await;
    assert_eq!(xr.status, 200, "{}", xr.text());
    assert!(xr.text().contains(xrechnung::XRECHNUNG_30_CUSTOMIZATION_ID));
    assert!(xr.text().contains("993-470090002-90"));
    let xr_name = xr
        .headers
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(xr_name.contains("INV-2026-1-xrechnung.xml"));

    // An Italian invoice with an incomplete client is not ready for FatturaPA.
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, street, postcode, city, country, provincia, vat_id,
                created_at, updated_at)
             VALUES (3, 'Incomplete', 'Via 1', '20100', 'Milano', 'IT', 'MI', 'IT01111111111',
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    let italian = make_invoice(
        &app,
        admin.user_id,
        3,
        "FP-BAD-1",
        "issued",
        "100.00",
        "22",
        "22.00",
        "122.00",
    )
    .await;
    let bad = admin
        .get(&format!("/api/v1/invoices/{italian}/fatturapa"))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert_eq!(bad.json["error"], "fatturapa_not_ready");
    assert!(
        bad.json["messages"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );

    // A complete Italian invoice exports.
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, address, street, postcode, city, country, vat_id,
                sdi_codice_destinatario, codice_fiscale, provincia, created_at, updated_at)
             VALUES (4, 'Cliente Spa', 'acquisti@example.test', 'Corso Italia 10', 'Corso Italia 10',
                '00187', 'Roma', 'IT', 'IT09876543210', 'ABC1234', '09876543210', 'RM',
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    let italian_ok = make_invoice(
        &app,
        admin.user_id,
        4,
        "FP-OK-1",
        "issued",
        "100.00",
        "22",
        "22.00",
        "122.00",
    )
    .await;
    set_settings(
        &app,
        &[
            ("company_name", "Acme Srl"),
            ("company_street", "Via Roma 1"),
            ("company_postcode", "20121"),
            ("company_city", "Milano"),
            ("company_country", "IT"),
            ("company_provincia", "MI"),
            ("company_tax_id", "IT01234567890"),
            ("company_codice_fiscale", "01234567890"),
            ("company_regime_fiscale", "RF01"),
            ("company_iban", "IT60X0542811101000000123456"),
        ],
    )
    .await;
    let fp = admin
        .get(&format!("/api/v1/invoices/{italian_ok}/fatturapa"))
        .await;
    assert_eq!(fp.status, 200, "{}", fp.text());
    assert!(fp.text().contains("FatturaElettronica"));
    assert!(fp.text().contains("FPR12"));
    let name = fp
        .headers
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(name.contains("IT01234567890_"));

    // API key scope: read:invoices works, a key without it is refused.
    let key = app.api_key(&admin, &["read:invoices"]).await;
    assert_eq!(
        key.get(&format!("/api/v1/invoices/{italian_ok}/fatturapa"))
            .await
            .status,
        200
    );
    let bad_key = app.api_key(&admin, &["read:clients"]).await;
    assert_eq!(
        bad_key
            .get(&format!("/api/v1/invoices/{italian_ok}/fatturapa"))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn send_sdi_and_refresh_status_through_the_doors() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, street, postcode, city, country, provincia, vat_id,
                codice_fiscale, sdi_codice_destinatario, created_at, updated_at)
             VALUES (1, 'SDI Cliente Spa', 'acquisti@example.test', 'Corso Italia 10', '00187', 'Roma',
                'IT', 'RM', 'IT09876543210', '09876543210', 'ABC1234', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    let invoice_id = make_invoice(
        &app,
        admin.user_id,
        1,
        "SDI-TEST-1",
        "issued",
        "100.00",
        "22",
        "22.00",
        "122.00",
    )
    .await;
    set_settings(
        &app,
        &[
            ("company_name", "Acme Srl"),
            ("company_street", "Via Roma 1"),
            ("company_postcode", "20121"),
            ("company_city", "Milano"),
            ("company_country", "IT"),
            ("company_provincia", "MI"),
            ("company_tax_id", "IT01234567890"),
            ("company_codice_fiscale", "01234567890"),
            ("company_regime_fiscale", "RF01"),
            ("company_iban", "IT60X0542811101000000123456"),
            ("sdi_enabled", "true"),
            ("sdi_transport_url", "https://adapter.example.test/send"),
            ("sdi_transport_token", "tok-secret"),
            ("sdi_timeout", "15"),
        ],
    )
    .await;
    let router = Router::new()
        .route(
            "/send",
            post(|| async { AxumJson(json!({"message_id": "m-99", "sdi_identifier": "SDI99"})) }),
        )
        .route(
            "/message/m-99/status",
            get(|| async {
                AxumJson(json!({
                    "status": "delivered",
                    "sdi_identifier": "SDI1",
                    "notifications": [{"type": "RC", "date": "2026-03-05", "detail": "ok"}]
                }))
            }),
        );
    app.stand_in(router).await;
    let reply = admin
        .post(
            &format!("/api/v1/invoices/{invoice_id}/send-sdi"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let tx_id = reply.json["sdi_tx_id"].as_i64().expect("tx id");
    let (status, message_id, xml): (String, Option<String>, String) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT status FROM invoice_sdi_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT message_id FROM invoice_sdi_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT xml FROM invoice_sdi_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(status, "sent");
    assert_eq!(message_id.as_deref(), Some("m-99"));
    assert!(xml.contains("FatturaElettronica"));
    let invoice_status: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status FROM invoices WHERE id = ?1",
                [invoice_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(invoice_status, "sent");

    let refreshed = admin
        .post(&format!("/api/v1/invoices/sdi/{tx_id}/refresh"), json!({}))
        .await;
    assert_eq!(refreshed.status, 200, "{}", refreshed.json);
    assert_eq!(refreshed.json["status"], "delivered");
    let (status, sdi_id, notifications): (String, Option<String>, String) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT status FROM invoice_sdi_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT sdi_identifier FROM invoice_sdi_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT notifications FROM invoice_sdi_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(status, "delivered");
    assert_eq!(sdi_id.as_deref(), Some("SDI1"));
    assert!(notifications.contains("\"RC\""));

    // The job refreshes pending transmissions and is safe to run twice.
    let refreshed_again = admin
        .post(&format!("/api/v1/invoices/sdi/{tx_id}/refresh"), json!({}))
        .await;
    assert_eq!(refreshed_again.status, 200);
    assert_eq!(refreshed_again.json["status"], "delivered");
    app.run_job("poll_sdi_status").await;
}

const SAMPLE_UBL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"
         xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2"
         xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
  <cbc:ID>SUP-42</cbc:ID>
  <cbc:IssueDate>2026-03-01</cbc:IssueDate>
  <cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>
  <cac:AccountingSupplierParty>
    <cac:Party>
      <cbc:EndpointID schemeID="0208">0999999999</cbc:EndpointID>
      <cac:PartyLegalEntity>
        <cbc:RegistrationName>Supplier BV</cbc:RegistrationName>
      </cac:PartyLegalEntity>
    </cac:Party>
  </cac:AccountingSupplierParty>
  <cac:LegalMonetaryTotal>
    <cbc:PayableAmount currencyID="EUR">121.00</cbc:PayableAmount>
  </cac:LegalMonetaryTotal>
</Invoice>
"#;

#[tokio::test]
async fn inbound_poll_stores_matches_and_hides_the_amount_without_see_prices() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    make_client(
        &app,
        1,
        "Inbox Supplier",
        json!({"peppol_endpoint_id": "0999999999", "peppol_scheme_id": "0208"}),
    )
    .await;
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("peppol_inbox_enabled", "true"),
            (
                "peppol_access_point_url",
                "https://bridge.example.test/send",
            ),
            ("peppol_provider", "letspeppol"),
        ],
    )
    .await;
    let router = Router::new()
        .route(
            "/inbox",
            get(|| async {
                AxumJson(json!({
                    "ok": true,
                    "provider": "letspeppol",
                    "documents": [{
                        "id": "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
                        "direction": "INCOMING",
                        "type": "INVOICE",
                        "ownerPeppolId": "0208:0123456789",
                        "partnerPeppolId": "0208:0999999999",
                        "ubl": SAMPLE_UBL,
                        "processedStatus": "delivered"
                    }]
                }))
            }),
        )
        .route(
            "/inbox/ack",
            post(|AxumJson(body): AxumJson<Value>| async move {
                let count = body["ids"].as_array().map(|a| a.len()).unwrap_or(0);
                AxumJson(json!({"ok": true, "acked": count}))
            }),
        );
    app.stand_in(router).await;
    let polled = admin.post("/api/v1/peppol-inbox/poll", json!({})).await;
    assert_eq!(polled.status, 200, "{}", polled.json);
    assert_eq!(polled.json["ok"], true);
    assert_eq!(polled.json["created"], 1);
    assert_eq!(polled.json["acked"], 1);
    let (status, number, matched, total, doc_id): (
        String,
        Option<String>,
        Option<i64>,
        Option<Dec4>,
        i64,
    ) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT status, document_number, matched_client_id, total_amount, id
                 FROM peppol_inbound_documents",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
            )?)
        })
        .await;
    assert_eq!(status, "acknowledged");
    assert_eq!(number.as_deref(), Some("SUP-42"));
    assert_eq!(matched, Some(1));
    assert_eq!(total, Some(dec("121.00")));

    // A member without see_prices does not see the amount.
    let list = member.get("/api/v1/peppol-inbox").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["items"][0]["document_number"], "SUP-42");
    assert!(list.json["items"][0]["total_amount"].is_null());
    let detail = member.get(&format!("/api/v1/peppol-inbox/{doc_id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert!(detail.json["document"]["total_amount"].is_null());
    assert!(
        detail.json["document"]["ubl_xml"].is_null(),
        "{}",
        detail.json
    );
    // The XML file with amounts is refused without see_prices.
    let denied = member
        .get(&format!("/api/v1/peppol-inbox/{doc_id}/ubl"))
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    // Admin sees the amount.
    let admin_list = admin.get("/api/v1/peppol-inbox?status=acknowledged").await;
    assert_eq!(admin_list.json["items"][0]["total_amount"], 121);
    // The UBL download.
    let ubl = admin
        .get(&format!("/api/v1/peppol-inbox/{doc_id}/ubl"))
        .await;
    assert_eq!(ubl.status, 200, "{}", ubl.text());
    assert!(ubl.text().contains("SUP-42"));

    // A second poll updates and re-acks without a second row.
    let router = Router::new()
        .route(
            "/inbox",
            get(|| async {
                AxumJson(json!({
                    "ok": true,
                    "documents": [{
                        "id": "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
                        "type": "INVOICE",
                        "partnerPeppolId": "0208:0999999999",
                        "ubl": SAMPLE_UBL
                    }]
                }))
            }),
        )
        .route(
            "/inbox/ack",
            post(|| async { AxumJson(json!({"ok": true})) }),
        );
    app.stand_in(router).await;
    let second = admin.post("/api/v1/peppol-inbox/poll", json!({})).await;
    assert_eq!(second.json["created"], 0);
    assert_eq!(second.json["updated"], 1);
    app.run_job("poll_peppol_inbox").await;
    let count: i64 = app
        .read(|r| {
            Ok(
                r.query_row("SELECT count(*) FROM peppol_inbound_documents", [], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(count, 1);
}

#[tokio::test]
async fn bridge_requires_its_token_and_forwards_the_contract() {
    let app = app().await;
    let admin = app.admin().await;
    set_settings(
        &app,
        &[
            ("peppol_provider", "generic_custom"),
            (
                "generic_forward_url",
                "https://forward.example.test/forward",
            ),
            ("peppol_access_point_token", "bridge-secret"),
        ],
    )
    .await;
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let captured = seen.clone();
    let router = Router::new().route(
        "/forward",
        post(move |AxumJson(body): AxumJson<Value>| {
            let captured = captured.clone();
            async move {
                captured.lock().unwrap().push(body);
                AxumJson(json!({"message_id": "msg_123"}))
            }
        }),
    );
    app.stand_in(router).await;
    let payload = json!({
        "recipient": {"endpoint_id": "0123456789", "scheme_id": "0208"},
        "sender": {"endpoint_id": "BE0123456789", "scheme_id": "0208"},
        "document": {
            "id": "INV-1",
            "type_id": "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2::Invoice##x::2.1",
            "process_id": "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0"
        },
        "payload": {"ubl_xml": "<?xml version=\"1.0\"?><Invoice></Invoice>"}
    });
    let anon = app.anonymous();
    assert_eq!(
        anon.post("/api/v1/peppol-bridge/send", payload.clone())
            .await
            .status,
        401
    );
    let ok = anon
        .clone()
        .with_header("authorization", "Bearer bridge-secret")
        .post("/api/v1/peppol-bridge/send", payload.clone())
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    assert_eq!(ok.json["ok"], true);
    assert_eq!(ok.json["message_id"], "msg_123");
    assert_eq!(ok.json["provider"], "generic_custom");
    let bodies = seen.lock().unwrap().clone();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["recipient"]["endpoint_id"], "0123456789");
    assert!(
        bodies[0]["payload"]["ubl_xml"]
            .as_str()
            .unwrap()
            .contains("<Invoice")
    );

    // Invalid contract.
    let bad = anon
        .clone()
        .with_header("authorization", "Bearer bridge-secret")
        .post("/api/v1/peppol-bridge/send", json!({"foo": "bar"}))
        .await;
    assert_eq!(bad.status, 400);
    assert_eq!(bad.json["ok"], false);

    // Health.
    let health = admin.get("/api/v1/peppol-bridge/health").await;
    assert_eq!(health.status, 200, "{}", health.json);
    assert_eq!(health.json["service"], "peppol-bridge");
    assert_eq!(health.json["provider"], "generic_custom");
}

#[tokio::test]
async fn getpeppr_and_peppyrus_bridge_providers_use_their_own_contract() {
    let app = app().await;
    let admin = app.admin().await;
    set_settings(
        &app,
        &[
            ("peppol_provider", "getpeppr"),
            ("getpeppr_base_url", "https://getpeppr.example.test/v1"),
            ("getpeppr_api_key", "sk_sandbox_test"),
            ("peppol_access_point_token", ""),
        ],
    )
    .await;
    let keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let stored = keys.clone();
    let router = Router::new()
        .route(
            "/v1/identity",
            get(|| async {
                AxumJson(json!({
                    "environment": "sandbox",
                    "legalEntity": {"companyName": "Acme BV", "country": "BE", "address": {"line1": "Street 1"}},
                    "identifiers": [{"scheme": "0208", "value": "0123456789", "status": "verified"}],
                    "sandboxFirstSend": {"status": "ready"}
                }))
            }),
        )
        .route(
            "/v1/invoices/import",
            post(move |headers: twb_core::axum::http::HeaderMap, AxumJson(body): AxumJson<Value>| {
                let stored = stored.clone();
                async move {
                    let key = headers
                        .get("idempotency-key")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_owned();
                    stored.lock().unwrap().push(key);
                    let _ = body;
                    AxumJson(json!({"id": "doc-guid-1", "providerDocumentId": "doc-guid-1", "status": "submitted"}))
                }
            }),
        )
        .route(
            "/v1/invoices/doc-guid-1",
            get(|| async {
                AxumJson(json!({
                    "id": "doc-guid-1", "providerDocumentId": "doc-guid-1", "submissionId": "sub-1",
                    "number": "INV-1", "environment": "sandbox", "status": "no_action",
                    "recipientName": "Buyer BV", "totalAmount": 121, "accountId": "acc-1",
                    "updatedAt": "2026-11-06T09:49:49.133Z"
                }))
            }),
        );
    app.stand_in(router).await;
    let tested = admin.post("/api/v1/peppol-bridge/test", json!({})).await;
    assert_eq!(tested.status, 200, "{}", tested.json);
    assert_eq!(tested.json["provider"], "getpeppr");
    assert_eq!(tested.json["data"]["environment"], "sandbox");
    assert_eq!(tested.json["data"]["identifiers"][0]["scheme"], "0208");
    assert_eq!(
        tested.json["data"]["legal_entity"]["company_name"],
        "Acme BV"
    );

    let payload = json!({
        "recipient": {"endpoint_id": "0987654321", "scheme_id": "0208"},
        "sender": {"endpoint_id": "0123456789", "scheme_id": "0208"},
        "document": {"id": "INV-1", "type_id": "doc", "process_id": "proc"},
        "payload": {"ubl_xml": "<Invoice><cbc:ID>INV-1</cbc:ID></Invoice>"}
    });
    let sent = admin.post("/api/v1/peppol-bridge/send", payload).await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(sent.json["message_id"], "doc-guid-1");
    let status = admin
        .get("/api/v1/peppol-bridge/message/doc-guid-1/status")
        .await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["folder"], "failed");
    assert_eq!(status.json["fatal_rules"][0]["id"], "getpeppr:no_recipient");
    let k = keys.lock().unwrap().clone();
    assert_eq!(k.len(), 1);
    assert!(k[0].starts_with("timetracker-peppol-bridge-"));

    // Peppyrus uses X-Api-Key and prefixes the type and process.
    set_settings(
        &app,
        &[
            ("peppol_provider", "peppyrus"),
            ("peppyrus_base_url", "https://peppyrus.example.test/v1"),
            ("peppyrus_api_key", "k_test"),
        ],
    )
    .await;
    let headers_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let captured = headers_seen.clone();
    let router = Router::new()
        .route(
            "/v1/organization/info",
            get(|| async { AxumJson(json!({"org": "x"})) }),
        )
        .route(
            "/v1/message",
            post(
                move |headers: twb_core::axum::http::HeaderMap, AxumJson(body): AxumJson<Value>| {
                    let captured = captured.clone();
                    async move {
                        let key = headers
                            .get("x-api-key")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_owned();
                        captured.lock().unwrap().push(key);
                        let _ = body;
                        AxumJson(json!({"id": "msg_123"}))
                    }
                },
            ),
        );
    app.stand_in(router).await;
    let tested = admin.post("/api/v1/peppol-bridge/test", json!({})).await;
    assert_eq!(tested.status, 200, "{}", tested.json);
    assert_eq!(tested.json["provider"], "peppyrus");
    let payload = json!({
        "recipient": {"endpoint_id": "0123456789", "scheme_id": "0208"},
        "sender": {"endpoint_id": "BE0123456789", "scheme_id": "0208"},
        "document": {"id": "INV-1", "type_id": "doc", "process_id": "proc"},
        "payload": {"ubl_xml": "<Invoice/>"}
    });
    let sent = admin.post("/api/v1/peppol-bridge/send", payload).await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(sent.json["message_id"], "msg_123");
    assert_eq!(
        headers_seen.lock().unwrap().as_slice(),
        &["k_test".to_owned()]
    );
}

#[tokio::test]
async fn wizard_checks_bridge_applies_settings_and_sends_a_test() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(&app, 1, "Peppol Buyer", peppol_client_custom()).await;
    let invoice_id = make_invoice(
        &app,
        admin.user_id,
        1,
        "INV-WIZ-1",
        "issued",
        "100.00",
        "21",
        "21.00",
        "121.00",
    )
    .await;
    let sent = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let count = sent.clone();
    let router = Router::new()
        .route(
            "/health",
            get(|| async { AxumJson(json!({"ok": true, "provider": "generic_custom"})) }),
        )
        .route(
            "/test",
            post(|| async {
                AxumJson(json!({"ok": true, "provider": "generic_custom", "data": {"ok": true}}))
            }),
        )
        .route(
            "/send",
            post(move || {
                let count = count.clone();
                async move {
                    *count.lock().unwrap() += 1;
                    AxumJson(json!({"ok": true, "message_id": "WIZ-1"}))
                }
            }),
        );
    app.stand_in(router).await;
    let view = admin.get("/api/v1/peppol/setup-wizard").await;
    assert_eq!(view.status, 200, "{}", view.json);
    assert!(
        view.json["invoices"]
            .as_array()
            .is_some_and(|a| a.len() == 1)
    );
    let check = admin
        .post(
            "/api/v1/peppol/setup-wizard/check-bridge",
            json!({"bridge_base_url": "https://bridge.example.test", "bridge_token": "bridge-secret"}),
        )
        .await;
    assert_eq!(check.status, 200, "{}", check.json);
    assert_eq!(check.json["ok"], true);
    assert_eq!(check.json["health"]["provider"], "generic_custom");

    let applied = admin
        .post(
            "/api/v1/peppol/setup-wizard/apply",
            json!({
                "bridge_base_url": "https://bridge.example.test/",
                "bridge_token": "bridge-secret",
                "provider_label": "generic",
                "sender_endpoint_id": "0208:BE0123456789",
                "sender_scheme_id": "0208",
                "sender_country": "BE"
            }),
        )
        .await;
    assert_eq!(applied.status, 200, "{}", applied.json);
    assert_eq!(
        applied.json["peppol_access_point_url"],
        "https://bridge.example.test/send"
    );
    let (url, token, enabled, mode): (String, String, bool, String) = app
        .read(|r| {
            Ok((
                r.setting("peppol_access_point_url")?,
                r.secret_setting("peppol_access_point_token")?,
                r.setting("peppol_enabled")?,
                r.setting("peppol_transport_mode")?,
            ))
        })
        .await;
    assert_eq!(url, "https://bridge.example.test/send");
    assert_eq!(token, "bridge-secret");
    assert!(enabled);
    assert_eq!(mode, "generic");
    set_settings(
        &app,
        &[
            ("peppol_embed_invoice_pdf", "false"),
            ("peppol_verify_after_send", "false"),
        ],
    )
    .await;
    let test_send = admin
        .post(
            "/api/v1/peppol/setup-wizard/send-test",
            json!({"invoice_id": invoice_id}),
        )
        .await;
    assert_eq!(test_send.status, 200, "{}", test_send.json);
    assert_eq!(test_send.json["ok"], true);
    assert_eq!(*sent.lock().unwrap(), 1);
    let bad = admin
        .post(
            "/api/v1/peppol/setup-wizard/send-test",
            json!({"invoice_id": "nope"}),
        )
        .await;
    assert_eq!(bad.status, 400);
}

#[tokio::test]
async fn datev_export_downloads_a_csv_of_sent_and_paid_bills() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(&app, 1, "Buyer BV", Value::Null).await;
    let sent = make_invoice(
        &app,
        admin.user_id,
        1,
        "INV-2026-0001",
        "sent",
        "100.00",
        "21",
        "21.00",
        "121.00",
    )
    .await;
    let _draft = make_invoice(
        &app,
        admin.user_id,
        1,
        "INV-2026-0002",
        "draft",
        "50.00",
        "21",
        "10.50",
        "60.50",
    )
    .await;
    let _ = sent;
    set_settings(
        &app,
        &[
            ("datev_consultant_number", "11111"),
            ("datev_client_number", "222"),
            ("datev_account_revenue", "8400"),
            ("datev_account_receivable", "10000"),
        ],
    )
    .await;
    let member = app.member().await;
    assert_eq!(member.get("/api/v1/datev/export.csv").await.status, 403);
    let csv = admin.get("/api/v1/datev/export.csv").await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    let text = csv.text();
    assert!(text.contains("\"EXTF\";700;21;\"Buchungsstapel\""));
    assert!(text.contains("\"11111\";\"222\""));
    assert!(text.contains("121,00;H;EUR"));
    assert!(text.contains("INV-2026-0001"));
    assert!(!text.contains("INV-2026-0002"));
    assert!(
        csv.headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("csv")
    );
}

#[tokio::test]
async fn invoice_einvoice_status_shows_history_and_readiness() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(&app, 1, "Peppol Buyer", peppol_client_custom()).await;
    let invoice_id = make_invoice(
        &app,
        admin.user_id,
        1,
        "INV-STAT-1",
        "issued",
        "100.00",
        "21",
        "21.00",
        "121.00",
    )
    .await;
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("sdi_enabled", "true"),
            ("invoices_peppol_compliant", "true"),
            ("peppol_sender_endpoint_id", "9915:987654321"),
            ("peppol_sender_scheme_id", "9915"),
        ],
    )
    .await;
    let status = admin
        .get(&format!("/api/v1/invoices/{invoice_id}/einvoice"))
        .await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["peppol_enabled"], true);
    assert_eq!(status.json["peppol_recipient_ready"], true);
    assert_eq!(status.json["sdi_enabled"], true);
    // A foreign buyer without an SDI code is ready (XXXXXXX).
    assert_eq!(status.json["sdi_recipient_ready"], true);
    assert_eq!(status.json["peppol_history"].as_array().unwrap().len(), 0);
    let warnings = status.json["peppol_compliance_warnings"]
        .as_array()
        .unwrap();
    assert!(warnings.iter().all(|w| w.is_string()));
}

#[test]
fn the_checked_xml_fixtures_pass_the_structural_rules() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/validation");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("fixture");
    let peppol = read("peppol_ubl.xml");
    assert!(validators::validate_ubl_peppol_bis3(&peppol).0);
    assert!(peppol.contains("<cbc:PaymentMeansCode>30</cbc:PaymentMeansCode>"));
    assert!(peppol.contains("<cac:FinancialInstitutionBranch><cbc:ID>COBADEFFXXX</cbc:ID></cac:FinancialInstitutionBranch>"));
    assert!(peppol.contains("<cbc:CityName>Berlin</cbc:CityName>"));
    let xr = read("xrechnung.xml");
    assert!(xr.contains(xrechnung::XRECHNUNG_30_CUSTOMIZATION_ID));
    assert!(validators::validate_ubl_wellformed(&xr).0);
    let cii_xml = read("cii.xml");
    assert!(validators::validate_cii_en16931(&cii_xml).0);
    let fp = read("fatturapa.xml");
    assert!(fp.contains("FatturaElettronica"));
    assert!(fp.contains("TD01"));
    let report = read("report.txt");
    assert!(report.contains("fatturapa.xml against FatturaPA 1.2.1 XSD: PASS"));
    assert!(report.contains("peppol_ubl.xml against PEPPOL-EN16931-UBL.sch: 0 failed asserts"));
    assert!(
        report.contains("xrechnung.xml against XRechnung-UBL-validation.xsl: 0 failed asserts")
    );
    assert!(report.contains("cii.xml against CEN-EN16931-CII.sch: 0 failed asserts"));
}

#[tokio::test]
async fn bridge_einvoice_and_letspeppol_providers_do_their_work() {
    let app = app().await;
    let admin = app.admin().await;
    set_settings(
        &app,
        &[
            ("peppol_provider", "einvoice"),
            ("einvoice_base_url", "https://einvoice.example.test"),
            ("einvoice_api_key", "k_test"),
            ("peppol_access_point_token", ""),
        ],
    )
    .await;
    let multipart_seen = std::sync::Arc::new(std::sync::Mutex::new(false));
    let seen = multipart_seen.clone();
    let router = Router::new()
        .route("/api/me/", get(|| async { AxumJson(json!({"id": "me"})) }))
        .route(
            "/api/documents/ubl",
            post(move |headers: twb_core::axum::http::HeaderMap| {
                let seen = seen.clone();
                async move {
                    let ok = headers
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .starts_with("multipart/form-data");
                    *seen.lock().unwrap() = ok;
                    AxumJson(json!({"id": "doc-1"}))
                }
            }),
        )
        .route(
            "/api/documents/doc-1/send",
            post(|| async { AxumJson(json!({"message_id": "msg-1"})) }),
        );
    app.stand_in(router).await;
    let tested = admin.post("/api/v1/peppol-bridge/test", json!({})).await;
    assert_eq!(tested.status, 200, "{}", tested.json);
    assert_eq!(tested.json["provider"], "e-invoice.be");
    let payload = json!({
        "recipient": {"endpoint_id": "0987654321", "scheme_id": "0208"},
        "sender": {"endpoint_id": "0123456789", "scheme_id": "0208"},
        "document": {"id": "INV-1", "type_id": "doc", "process_id": "proc"},
        "payload": {"ubl_xml": "<Invoice/>"}
    });
    let sent = admin.post("/api/v1/peppol-bridge/send", payload).await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(sent.json["message_id"], "msg-1");
    assert!(*multipart_seen.lock().unwrap());

    // Let's Peppol: token, create + reschedule, status, inbox, ack.
    set_settings(
        &app,
        &[
            ("peppol_provider", "letspeppol"),
            ("letspeppol_base_url", "https://lets.example.test"),
            ("letspeppol_client_id", "client-id"),
            ("letspeppol_client_secret", "client-secret"),
            ("letspeppol_peppol_id", "0208:0123456789"),
            ("letspeppol_token_url", ""),
        ],
    )
    .await;
    let created = json!({
        "id": "11111111-1111-1111-1111-111111111111",
        "direction": "OUTGOING",
        "type": "INVOICE",
        "ownerPeppolId": "0208:0123456789",
        "partnerPeppolId": "0208:0123456789",
        "ubl": "<Invoice/>"
    });
    let created_for_reschedule = created.clone();
    let router = Router::new()
        .route(
            "/kyc/auth/oauth2/token",
            post(|| async { AxumJson(json!({"access_token": "tok_test", "expires_in": 3600})) }),
        )
        .route(
            "/proxy/sapi/registry",
            get(|| async { AxumJson(json!({"peppolId": "0208:0123456789", "peppolActive": true, "accessPoint": "scrada"})) }),
        )
        .route(
            "/proxy/sapi/document",
            post(move || {
                let created = created.clone();
                async move { AxumJson(created) }
            })
            .get(|| async {
                AxumJson(json!([{
                    "id": "22222222-2222-2222-2222-222222222222",
                    "direction": "INCOMING",
                    "type": "INVOICE",
                    "partnerPeppolId": "0208:0999999999",
                    "ubl": SAMPLE_UBL
                }]))
            }),
        )
        .route(
            "/proxy/sapi/document/11111111-1111-1111-1111-111111111111/reschedule",
            put(move || {
                let mut scheduled = created_for_reschedule.clone();
                scheduled["processedStatus"] = json!("scheduled");
                async move { AxumJson(scheduled) }
            }),
        )
        .route(
            "/proxy/sapi/document/status",
            post(|| async {
                AxumJson(json!([{
                    "id": "11111111-1111-1111-1111-111111111111",
                    "processedStatus": "failed",
                    "partnerPeppolId": "0208:0999999999"
                }]))
            }),
        )
        .route(
            "/proxy/sapi/document/downloaded",
            put(|| async { "" }),
        );
    app.stand_in(router).await;
    let tested = admin.post("/api/v1/peppol-bridge/test", json!({})).await;
    assert_eq!(tested.status, 200, "{}", tested.json);
    assert_eq!(tested.json["provider"], "letspeppol");
    assert_eq!(tested.json["data"]["peppol_active"], true);
    let payload = json!({
        "recipient": {"endpoint_id": "0987654321", "scheme_id": "0208"},
        "sender": {"endpoint_id": "0123456789", "scheme_id": "0208"},
        "document": {"id": "INV-1", "type_id": "doc", "process_id": "proc"},
        "payload": {"ubl_xml": "<Invoice/>"}
    });
    let sent = admin.post("/api/v1/peppol-bridge/send", payload).await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(
        sent.json["message_id"],
        "11111111-1111-1111-1111-111111111111"
    );
    let status = admin
        .get("/api/v1/peppol-bridge/message/11111111-1111-1111-1111-111111111111/status")
        .await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["folder"], "failed");
    assert_eq!(status.json["fatal_rules"][0]["id"], "letspeppol:failed");
    let inbox = admin.get("/api/v1/peppol-bridge/inbox?size=100").await;
    assert_eq!(inbox.status, 200, "{}", inbox.json);
    assert_eq!(inbox.json["documents"].as_array().unwrap().len(), 1);
    let ack = admin
        .post(
            "/api/v1/peppol-bridge/inbox/ack",
            json!({"ids": ["22222222-2222-2222-2222-222222222222"]}),
        )
        .await;
    assert_eq!(ack.status, 200, "{}", ack.json);
    assert_eq!(ack.json["acked"], 1);
}

#[tokio::test]
async fn a_failed_access_point_status_marks_the_transmission_failed() {
    let app = app().await;
    let admin = app.admin().await;
    make_client(&app, 1, "Peppol Buyer", peppol_client_custom()).await;
    let invoice_id = make_invoice(
        &app,
        admin.user_id,
        1,
        "INV-PEPPOL-FAIL",
        "issued",
        "100.00",
        "21",
        "21.00",
        "121.00",
    )
    .await;
    set_settings(
        &app,
        &[
            ("peppol_enabled", "true"),
            ("peppol_sender_endpoint_id", "9915:987654321"),
            ("peppol_sender_scheme_id", "9915"),
            (
                "peppol_access_point_url",
                "https://access-point.example.test/send",
            ),
            ("peppol_embed_invoice_pdf", "false"),
            ("peppol_verify_after_send", "false"),
        ],
    )
    .await;
    let router = Router::new().route(
        "/send",
        post(|| async { AxumJson(json!({"message_id": "MSG-BAD"})) }),
    );
    app.stand_in(router).await;
    let reply = admin
        .post(
            &format!("/api/v1/invoices/{invoice_id}/send-peppol"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let tx_id = reply.json["peppol_tx_id"].as_i64().expect("tx id");
    let router = Router::new().route(
        "/message/MSG-BAD/status",
        get(|| async {
            AxumJson(json!({
                "folder": "failed",
                "fatal_rules": [{"id": "BR-01", "message": "Invoice number missing"}]
            }))
        }),
    );
    app.stand_in(router).await;
    let outcome = twb_einvoice::service::refresh_transmission_status(&app.app, tx_id)
        .await
        .expect("refresh");
    assert_eq!(outcome["folder"], "failed");
    assert_eq!(outcome["fatal_rules"][0]["id"], "BR-01");
    let (status, error, notes): (String, Option<String>, Option<String>) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT status FROM invoice_peppol_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT error_message FROM invoice_peppol_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT response_payload FROM invoice_peppol_transmissions WHERE id = ?1",
                    [tx_id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(status, "failed");
    assert!(
        error
            .unwrap_or_default()
            .contains("[BR-01] Invoice number missing")
    );
    assert!(notes.is_some());
}

#[test]
fn data_rules_mark_inbound_documents() {
    use twb_einvoice::records;
    // The rules only need a transaction; use a tiny database through TestApp.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async {
        let app = app().await;
        let id = app
            .write(|tx| {
                tx.execute(
                    "INSERT INTO peppol_inbound_documents (external_id, provider, direction, status, created_at, updated_at)
                     VALUES ('ext-1', 'letspeppol', 'inbound', 'new', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    [],
                )?;
                let id = tx.last_insert_rowid();
                records::inbound_mark_error(tx, id, "broken document")?;
                Ok(id)
            })
            .await;
        let error: (String, Option<String>) = app
            .read(move |r| Ok(r.query_row("SELECT status, error_message FROM peppol_inbound_documents WHERE id = ?1", [id], |x| Ok((x.get(0)?, x.get(1)?)))?))
            .await;
        assert_eq!(error.0, "error");
        assert_eq!(error.1.as_deref(), Some("broken document"));
        app.write(move |tx| records::inbound_mark_acknowledged(tx, id)).await;
        let status: String = app
            .read(move |r| Ok(r.query_row("SELECT status FROM peppol_inbound_documents WHERE id = ?1", [id], |x| x.get(0))?))
            .await;
        assert_eq!(status, "acknowledged");
    });
}

#[tokio::test]
async fn native_transport_finds_the_recipient_and_sends_as4() {
    let app = app().await;
    let body_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let content_type = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let captured = body_seen.clone();
    let ctype = content_type.clone();
    let router = Router::new()
        .route(
            "/sml/{*rest}",
            get(|| async {
                (
                    [("content-type", "application/xml")],
                    r#"<ServiceGroup xmlns="http://docs.oasis-open.org/bdxr/ns/SMP/2.0"><ServiceMetadataReferenceCollection><ServiceMetadataReference href="https://smp.example.test/smp"/></ServiceMetadataReferenceCollection></ServiceGroup>"#,
                )
            }),
        )
        .route(
            "/smp/{*rest}",
            get(|| async {
                (
                    [("content-type", "application/xml")],
                    r#"<ServiceMetadata xmlns="http://docs.oasis-open.org/bdxr/ns/SMP/2.0"><EndpointURI>https://receiving.example.test/as4</EndpointURI></ServiceMetadata>"#,
                )
            }),
        )
        .route(
            "/as4",
            post(move |headers: twb_core::axum::http::HeaderMap, body: twb_core::axum::body::Bytes| {
                let captured = captured.clone();
                let ctype = ctype.clone();
                async move {
                    *captured.lock().unwrap() = body.to_vec();
                    *ctype.lock().unwrap() = headers
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_owned();
                    "MessageId: receipt-1"
                }
            }),
        );
    app.stand_in(router).await;
    let transport = twb_einvoice::transport::NativePeppolTransport {
        sml_url: Some("https://sml.example.test/sml".to_owned()),
        timeout_s: 5.0,
        cert_path: None,
        key_path: None,
    };
    let result = transport
        .send(
            &app.app,
            "<Invoice/>",
            "9915:BE111",
            "9915",
            "0088:123",
            "0088",
            "INV-1",
        )
        .await
        .expect("native send");
    assert_eq!(result["status_code"], 200);
    assert!(
        content_type
            .lock()
            .unwrap()
            .starts_with("multipart/related")
    );
    let body = body_seen.lock().unwrap().clone();
    assert!(String::from_utf8_lossy(&body).contains("application/gzip"));
    assert!(String::from_utf8_lossy(&body).contains("application/soap+xml"));
}
