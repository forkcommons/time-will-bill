//! fix23: the FatturaPA discount percent is a rate, not money: it keeps percent decimals in every
//! currency (review 13 finding 4).

use twb_core::{Date, Dec4};
use twb_einvoice::fatturapa;
use twb_einvoice::model::{ClientInfo, EInvoice, EItem, Office, Party};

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

fn invoice(currency: &str) -> EInvoice {
    EInvoice {
        id: 1,
        number: "INV-2026-0001".to_owned(),
        issue_date: Some(Date::parse("2026-01-31").unwrap()),
        due_date: Some(Date::parse("2026-03-02").unwrap()),
        currency_code: currency.to_owned(),
        subtotal: dec("1000"),
        tax_rate: dec("0"),
        tax_amount: Dec4::ZERO,
        tax2_rate: None,
        tax2_amount: Dec4::ZERO,
        total_amount: dec("1000"),
        amount_paid: Dec4::ZERO,
        client_id: Some(1),
        client_name: "Buyer BV".to_owned(),
        items: vec![EItem {
            description: "Work".to_owned(),
            quantity: dec("1"),
            unit_price: dec("1000"),
            line_total: dec("1000"),
            discount_percent: dec("12.5"),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn a_fatturapa_discount_percent_keeps_its_percent_decimals_in_every_currency() {
    let seller = party("Seller BV", "0000000000");
    let buyer = party("Buyer BV", "1111111111");
    for currency in ["EUR", "JPY", "BHD"] {
        let inv = invoice(currency);
        let office = Office::default();
        let client = ClientInfo {
            name: "Buyer BV".to_owned(),
            ..Default::default()
        };
        let (xml, _, _) = fatturapa::build_fatturapa_xml(&inv, &office, &client, "1")
            .unwrap_or_else(|e| panic!("{currency}: {e}"));
        assert!(
            xml.contains("<Percentuale>12.50</Percentuale>"),
            "{currency}: the 12.5 percent discount was not printed as 12.50: {xml}"
        );
        assert!(
            !xml.contains("<Percentuale>13</Percentuale>"),
            "{currency}: the discount percent was rounded to whole currency decimals: {xml}"
        );
        assert!(
            !xml.contains("<Percentuale>12.500</Percentuale>"),
            "{currency}: the discount percent took currency decimals: {xml}"
        );
    }
    let _ = (seller, buyer);
}
