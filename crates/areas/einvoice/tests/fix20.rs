//! fix20: e-invoices print a rate with its decimals, amounts in the currency's decimals and
//! quantities with up to four decimals.

use twb_core::{Date, Dec4};
use twb_einvoice::cii;
use twb_einvoice::fatturapa;
use twb_einvoice::model::{ClientInfo, EInvoice, EItem, Office, Party};
use twb_einvoice::ubl::{self, UblOptions};

fn dec(text: &str) -> Dec4 {
    Dec4::parse(text).expect("decimal")
}

fn party(name: &str, endpoint: &str) -> Party {
    Party {
        endpoint_id: endpoint.to_owned(),
        endpoint_scheme_id: "0208".to_owned(),
        name: name.to_owned(),
        tax_id: Some("BE0000000000".to_owned()),
        address_line: Some("Street 1".to_owned()),
        street: Some("Street 1".to_owned()),
        city: Some("Gent".to_owned()),
        postcode: Some("9000".to_owned()),
        country_code: Some("BE".to_owned()),
        email: Some("seller@example.test".to_owned()),
        ..Default::default()
    }
}

fn invoice_of(
    currency: &str,
    qty: &str,
    rate: &str,
    line: &str,
    subtotal: &str,
    total: &str,
) -> EInvoice {
    EInvoice {
        id: 1,
        number: "INV-2026-0001".to_owned(),
        issue_date: Some(Date::parse("2026-01-31").unwrap()),
        due_date: Some(Date::parse("2026-03-02").unwrap()),
        currency_code: currency.to_owned(),
        subtotal: dec(subtotal),
        tax_rate: dec("0"),
        tax_amount: Dec4::ZERO,
        tax2_rate: None,
        tax2_amount: Dec4::ZERO,
        total_amount: dec(total),
        amount_paid: Dec4::ZERO,
        buyer_reference: Some("PO-42".to_owned()),
        client_id: Some(1),
        client_name: "Buyer BV".to_owned(),
        items: vec![EItem {
            description: "Work".to_owned(),
            quantity: dec(qty),
            unit_price: dec(rate),
            line_total: dec(line),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn tag_text<'a>(xml: &'a str, open: &str) -> &'a str {
    xml.split(open)
        .nth(1)
        .and_then(|s| s.split('>').nth(1))
        .and_then(|s| s.split('<').next())
        .unwrap_or("")
}

#[test]
fn a_rate_keeps_its_decimals_in_the_e_invoice_line() {
    let inv = invoice_of("EUR", "3", "33.3333", "100.00", "100.00", "100.00");
    let seller = party("Seller BV", "0000000000");
    let buyer = party("Buyer BV", "1111111111");
    let (ubl_xml, _) =
        ubl::build_invoice(&inv, &seller, &buyer, &[], &UblOptions::default()).expect("ubl");
    assert_eq!(tag_text(&ubl_xml, "<cbc:PriceAmount"), "33.3333");
    assert_eq!(tag_text(&ubl_xml, "<cbc:LineExtensionAmount"), "100.00");
    assert_eq!(tag_text(&ubl_xml, "<cbc:InvoicedQuantity"), "3.00");
    let (cii_xml, _) = cii::build_invoice(&inv, &seller, &buyer, None, "380").expect("cii");
    assert_eq!(tag_text(&cii_xml, "<ram:ChargeAmount"), "33.3333");
    assert_eq!(tag_text(&cii_xml, "<ram:LineTotalAmount"), "100.00");
}

#[test]
fn an_e_invoice_amount_uses_the_decimals_of_its_currency() {
    let seller = party("Seller BV", "0000000000");
    let buyer = party("Buyer BV", "1111111111");
    let bhd = invoice_of("BHD", "1", "10.555", "10.555", "10.555", "10.555");
    let (ubl_xml, _) =
        ubl::build_invoice(&bhd, &seller, &buyer, &[], &UblOptions::default()).expect("ubl");
    let (cii_xml, _) = cii::build_invoice(&bhd, &seller, &buyer, None, "380").expect("cii");
    assert!(
        ubl_xml.contains("<cbc:PayableAmount currencyID=\"BHD\">10.555</cbc:PayableAmount>"),
        "{ubl_xml}"
    );
    assert!(
        cii_xml.contains("<ram:DuePayableAmount>10.555</ram:DuePayableAmount>"),
        "{cii_xml}"
    );
    assert!(!ubl_xml.contains(">10.56<"), "{ubl_xml}");
    assert!(!cii_xml.contains(">10.56<"), "{cii_xml}");

    let jpy = invoice_of("JPY", "1", "1101", "1101", "1101", "1101");
    let (ubl_jpy, _) =
        ubl::build_invoice(&jpy, &seller, &buyer, &[], &UblOptions::default()).expect("ubl jpy");
    let (cii_jpy, _) = cii::build_invoice(&jpy, &seller, &buyer, None, "380").expect("cii jpy");
    assert!(
        ubl_jpy.contains("<cbc:PayableAmount currencyID=\"JPY\">1101</cbc:PayableAmount>"),
        "{ubl_jpy}"
    );
    assert!(
        cii_jpy.contains("<ram:DuePayableAmount>1101</ram:DuePayableAmount>"),
        "{cii_jpy}"
    );
    assert!(!ubl_jpy.contains(">1101.00<"), "{ubl_jpy}");
    assert!(!cii_jpy.contains(">1101.00<"), "{cii_jpy}");
    assert!(
        ubl_jpy.contains("<cbc:PriceAmount currencyID=\"JPY\">1101</cbc:PriceAmount>"),
        "{ubl_jpy}"
    );
    assert!(
        cii_jpy.contains("<ram:ChargeAmount>1101</ram:ChargeAmount>"),
        "{cii_jpy}"
    );
}

#[test]
fn an_e_invoice_quantity_keeps_up_to_four_decimals() {
    let seller = party("Seller BV", "0000000000");
    let buyer = party("Buyer BV", "1111111111");
    let inv = invoice_of("EUR", "1.005", "100", "100.50", "100.50", "100.50");
    let (ubl_xml, _) =
        ubl::build_invoice(&inv, &seller, &buyer, &[], &UblOptions::default()).expect("ubl");
    let (cii_xml, _) = cii::build_invoice(&inv, &seller, &buyer, None, "380").expect("cii");
    assert_eq!(tag_text(&ubl_xml, "<cbc:InvoicedQuantity"), "1.005");
    assert_eq!(tag_text(&cii_xml, "<ram:BilledQuantity"), "1.005");
    assert!(ubl_xml.contains(">100.50<"), "{ubl_xml}");
    assert!(cii_xml.contains(">100.50<"), "{cii_xml}");
}

#[test]
fn fatturapa_amounts_and_rates_use_their_currency_and_the_rate_decimals() {
    let inv = invoice_of("BHD", "1", "10.55", "10.555", "10.555", "10.555");
    let office = Office::default();
    let client = ClientInfo::default();
    let (xml, _, _) =
        fatturapa::build_fatturapa_xml(&inv, &office, &client, "1").expect("fatturapa");
    assert!(xml.contains("<Divisa>BHD</Divisa>"), "{xml}");
    assert!(
        xml.contains("<ImportoTotaleDocumento>10.555</ImportoTotaleDocumento>"),
        "{xml}"
    );
    assert!(
        xml.contains("<PrezzoUnitario>10.550</PrezzoUnitario>"),
        "{xml}"
    );
}
