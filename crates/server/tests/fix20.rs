//! fix20: a rate prints with its decimals on a bill PDF, the design PDF and the private page.

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(twb_server::areas()).await
}

async fn make_client(app: &TestApp) -> i64 {
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (name, email, status, created_at, updated_at)
             VALUES ('Acme', 'client@example.test', 'active', ?1, ?1)",
            params![tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

#[tokio::test]
async fn a_bill_prints_and_shows_the_rate_with_its_decimals() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app).await;
    let created = admin
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": client,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "3", "unit_price": "33.3333"}]
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let bill = created.json["invoice"]["id"].as_i64().unwrap();
    let (unit_price, amount, subtotal) = app
        .read(move |r| {
            let c = twb_bills::pdf::collect(r, bill, false)?;
            Ok((
                c.doc.lines[0].unit_price.clone().unwrap_or_default(),
                c.doc.lines[0].amount.clone(),
                c.doc.subtotal.clone().unwrap_or_default(),
            ))
        })
        .await;
    assert_eq!(
        (unit_price.as_str(), amount.as_str(), subtotal.as_str()),
        ("33.3333", "100.00", "100.00")
    );
    let design_rate = app
        .read(move |r| {
            let c = twb_design::doc::collect(r, bill, "YYYY-MM-DD", false)?;
            Ok(c.doc.lines[0].unit_price.clone().unwrap_or_default())
        })
        .await;
    assert_eq!(design_rate, "33.3333");

    let sent = admin
        .post(
            &format!("/api/v1/invoices/{bill}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let made = admin
        .post(&format!("/api/v1/invoices/{bill}/link"), json!({}))
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    let token = made.json["link"]["token"].as_str().unwrap().to_owned();
    let page = app.anonymous().get(&format!("/public/bills/{token}")).await;
    assert_eq!(page.status, 200);
    assert!(page.text().contains("33.3333"), "{}", page.text());
    assert!(page.text().contains("100.00"), "{}", page.text());
}
