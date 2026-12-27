//! fix23: the FatturaPA discount percent of a credit note is a rate, not money (review 13
//! finding 4).

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/credit-notes";
const INVOICES: &str = "/api/v1/invoices";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_bills::area(),
        twb_stock::area(),
        twb_credits::area(),
        twb_payments::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at, custom_fields)
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

fn id(v: &Value) -> i64 {
    v["id"].as_i64().expect("id")
}

async fn sent_bill(who: &Client, body: Value) -> i64 {
    let reply = who.post(INVOICES, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let invoice = id(&reply.json["invoice"]);
    let sent = who
        .post(
            &format!("{INVOICES}/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    invoice
}

#[tokio::test]
async fn a_credit_note_discount_percent_keeps_its_percent_decimals_in_jpy() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(
        &admin,
        json!({
            "client_id": 1,
            "currency_code": "JPY",
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "1000" }]
        }),
    )
    .await;
    let created = admin
        .post(
            BASE,
            json!({ "invoice_id": invoice, "kind": "full", "reason": "Wrong", "auto_issue": true }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let cn_id = id(&created.json["credit_note"]);
    app.write(move |tx| {
        tx.execute(
            "UPDATE credit_note_items SET discount_percent = 125000, discount_amount = 100000
             WHERE credit_note_id = ?1",
            params![cn_id],
        )?;
        Ok(())
    })
    .await;
    let fatturapa = admin.get(&format!("{BASE}/{cn_id}/fatturapa")).await;
    assert_eq!(fatturapa.status, 200, "{}", fatturapa.text());
    let xml = fatturapa.text();
    assert!(
        xml.contains("<Percentuale>12.50</Percentuale>"),
        "the 12.5 percent discount was not printed as 12.50: {xml}"
    );
    assert!(
        !xml.contains("<Percentuale>13</Percentuale>"),
        "the discount percent was rounded to whole currency decimals: {xml}"
    );
    assert!(
        !xml.contains("<Percentuale>12.500</Percentuale>"),
        "the discount percent took currency decimals: {xml}"
    );
}
