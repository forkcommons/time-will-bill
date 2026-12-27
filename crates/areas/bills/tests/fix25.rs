//! fix25: an overpaid bill never shows a negative amount to pay (rule C, review rev15 finding 7).

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/invoices";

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
        twb_stock::area(),
        twb_bills::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at, custom_fields)
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        tx.set_setting("app_base_url", "https://office.example.test")?;
        Ok(())
    })
    .await;
    app
}

async fn sent_bill(admin: &Client, total: &str) -> i64 {
    let reply = admin
        .post(
            BASE,
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": total}]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().expect("id");
    let sent = admin
        .post(
            &format!("{BASE}/{id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

fn money(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or_else(|| panic!("no number: {v}"))
}

#[tokio::test]
async fn an_overpaid_bill_shows_zero_to_pay_and_the_amount_paid_more() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(&admin, "100").await;
    let paid = invoice;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET amount_paid = 1200000, payment_status = 'overpaid', status = 'paid'
             WHERE id = ?1",
            params![paid],
        )?;
        Ok(())
    })
    .await;

    let detail = admin.get(&format!("{BASE}/{invoice}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(
        money(&detail.json["invoice"]["outstanding"]),
        0.0,
        "{}",
        detail.json
    );
    assert_eq!(
        detail.json["invoice"]["overpaid_amount"], 20,
        "{}",
        detail.json
    );

    let list = admin.get(BASE).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(
        money(&list.json["items"][0]["outstanding"]),
        0.0,
        "{}",
        list.json
    );
    assert_eq!(
        list.json["items"][0]["overpaid_amount"], 20,
        "{}",
        list.json
    );
    let sum = &list.json["summary"][0];
    assert_eq!(money(&sum["outstanding_amount"]), 0.0, "{}", sum);
    assert_eq!(sum["overpaid_amount"], 20, "{}", sum);

    let link = admin
        .post(&format!("{BASE}/{invoice}/link"), json!({}))
        .await;
    assert_eq!(link.status, 200, "{}", link.json);
    let token = link.json["link"]["token"].as_str().unwrap().to_owned();
    let public = app
        .anonymous()
        .get(&format!("/api/v1/public/bills/{token}"))
        .await;
    assert_eq!(public.status, 200, "{}", public.json);
    assert_eq!(money(&public.json["invoice"]["outstanding"]), 0.0);
    assert_eq!(public.json["invoice"]["overpaid_amount"], 20);
    let page = app.anonymous().get(&format!("/public/bills/{token}")).await;
    let html = page.text();
    assert!(html.contains("To pay: 0.00 EUR"), "{html}");
    assert!(!html.contains("To pay: -"), "{html}");
    assert!(
        html.contains("Paid more than the bill: 20.00 EUR"),
        "{html}"
    );

    // The built-in PDF: balance due is zero and the excess is named.
    let (outstanding, balance_due, payments) = app
        .read(move |r| {
            let collected = twb_bills::pdf::collect(r, invoice, false)?;
            let doc = collected.doc;
            let balance_due = doc
                .balance_due
                .as_ref()
                .map(|line| line.amount.clone())
                .unwrap_or_default();
            let payments: Vec<(Option<String>, String)> = doc
                .payments
                .iter()
                .map(|line| (line.label.clone(), line.amount.clone()))
                .collect();
            Ok((
                doc.outstanding.clone().unwrap_or_default(),
                balance_due,
                payments,
            ))
        })
        .await;
    assert_eq!(outstanding, "0.00");
    assert_eq!(balance_due, "0.00");
    assert!(
        payments.iter().any(|(label, amount)| {
            label
                .as_deref()
                .is_some_and(|text| text.contains("Paid more than the bill"))
                && amount == "20.00"
        }),
        "{payments:?}"
    );
}
