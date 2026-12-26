//! Writes sample XML files for the schema checks.
//! `cargo run -p twb-einvoice --example samples -- <directory>`

use std::collections::BTreeMap;
use std::path::PathBuf;

use twb_core::{Date, Dec4};
use twb_einvoice::model::{ClientInfo, EInvoice, EItem, Office, Party, TaxGroup};
use twb_einvoice::{cii, fatturapa, parties, ubl, xrechnung};

fn dec(text: &str) -> Dec4 {
    Dec4::parse(text).expect("decimal")
}

fn day(text: &str) -> Date {
    Date::parse(text).expect("date")
}

fn invoice() -> EInvoice {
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(std::env::args().nth(1).ok_or("directory")?);
    std::fs::create_dir_all(&dir)?;
    let inv = invoice();

    let office = Office {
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
    };
    let client = ClientInfo {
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
        custom_fields: BTreeMap::from([
            (
                "peppol_endpoint_id".to_owned(),
                "0088:1234567890123".to_owned(),
            ),
            ("peppol_scheme_id".to_owned(), "0088".to_owned()),
        ]),
        ..ClientInfo::default()
    };

    let supplier = Party {
        endpoint_id: "DE123456789".to_owned(),
        endpoint_scheme_id: "9930".to_owned(),
        name: "Acme GmbH".to_owned(),
        tax_id: Some("DE123456789".to_owned()),
        address_line: Some("Musterstraße 1".to_owned()),
        street: Some("Musterstraße 1".to_owned()),
        city: Some("Berlin".to_owned()),
        postcode: Some("10115".to_owned()),
        country_code: Some("DE".to_owned()),
        email: Some("billing@example.test".to_owned()),
        phone: Some("+49 30 123456".to_owned()),
        ..Party::default()
    };
    let recipient = Party {
        endpoint_id: "993-470090002-90".to_owned(),
        endpoint_scheme_id: "0204".to_owned(),
        name: "Behörde".to_owned(),
        tax_id: Some("DE987654321".to_owned()),
        address_line: Some("Amtstraße 2".to_owned()),
        street: Some("Amtstraße 2".to_owned()),
        city: Some("München".to_owned()),
        postcode: Some("80331".to_owned()),
        country_code: Some("DE".to_owned()),
        email: Some("einkauf@example.test".to_owned()),
        ..Party::default()
    };
    let _ = parties::peppol_recipient(&inv, &client);

    let office_de = Office {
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
        invoice_terms: "Payable within 30 days.".to_owned(),
        ..Office::default()
    };
    let ubl_options = parties::peppol_invoice_options(&office_de, &inv.number);
    let (ubl_xml, _) = ubl::build_invoice(&inv, &supplier, &recipient, &[], &ubl_options)?;
    std::fs::write(dir.join("peppol_ubl.xml"), ubl_xml)?;

    let client_de = ClientInfo {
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
    };
    let (xr_xml, _) = xrechnung::build_xrechnung_ubl_invoice_xml(&inv, &office_de, &client_de)?;
    std::fs::write(dir.join("xrechnung.xml"), xr_xml)?;

    let (fp_xml, _, _) = fatturapa::build_fatturapa_xml(&inv, &office, &client, "00001")?;
    std::fs::write(dir.join("fatturapa.xml"), fp_xml)?;

    let (cii_xml, _) = cii::build_invoice(
        &inv,
        &parties::cii_seller(&office_de),
        &parties::cii_buyer(&inv, Some(&client_de)),
        Some(&office_de),
        "380",
    )?;
    std::fs::write(dir.join("cii.xml"), cii_xml)?;
    println!("written to {}", dir.display());
    Ok(())
}
