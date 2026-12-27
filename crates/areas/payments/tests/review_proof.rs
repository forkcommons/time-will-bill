//! Tests from review 7 that stay: the faults they once showed must not come back.
use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

const BASE: &str = "/api/v1/payments";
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

async fn sent_bill(who: &twb_core::testing::Client, amount: &str) -> i64 {
    let reply = who
        .post(
            INVOICES,
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": amount }]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().unwrap();
    let sent = who
        .post(
            &format!("{INVOICES}/{id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

#[tokio::test]
async fn a_payment_with_more_decimals_is_rounded_to_the_currency() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(&admin, "10.56").await;
    let paid = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "amount": "10.555", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);
    assert_eq!(paid.json["payment"]["amount"], 10.56);
    let after = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(after["payment_status"], "fully_paid");
    assert_eq!(after["amount_paid"], 10.56);
    let stored: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT amount FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored, 105_600);
}

#[test]
fn xpf_has_no_decimals_in_the_card_amounts() {
    assert_eq!(twb_payments::rules::minor_unit_factor("XPF"), 1);
    assert_eq!(
        twb_payments::rules::to_stripe_amount(twb_core::Dec4::parse("12.4").unwrap(), "XPF")
            .unwrap(),
        12
    );
}

#[tokio::test]
async fn the_invoice_owner_without_see_prices_can_record_a_payment_but_sees_no_money() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(&admin, "100").await;
    let member = app.member().await;
    let member_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            params![member_id, invoice],
        )?;
        Ok(())
    })
    .await;

    let created = member
        .post(
            BASE,
            json!({"invoice_id": invoice, "amount": 30, "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert!(created.json["payment"]["amount"].is_null());
    let made = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "amount": 30, "payment_date": "2026-03-04", "gateway_fee": 5}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let payment_id = made.json["payment"]["id"].as_i64().unwrap();

    // The owner sees no gateway fee, net amount or total fees.
    let seen = member.get(&format!("{BASE}/{payment_id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert!(seen.json["payment"]["amount"].is_null());
    assert!(seen.json["payment"]["gateway_fee"].is_null());
    assert!(seen.json["payment"]["net_amount"].is_null());
    let stats = member.get("/api/v1/payments/stats").await;
    assert!(stats.json["total_amount"].is_null());
    assert!(stats.json["total_fees"].is_null());
    assert!(stats.json["total_net"].is_null());
    let csv = member.get(&format!("{BASE}/export?format=csv")).await;
    assert_eq!(csv.status, 200);
    assert!(!csv.text().contains("30.00"), "{}", csv.text());
    assert!(!csv.text().contains("Gateway Fee"), "{}", csv.text());

    // Changing the amount keeps the new amount.
    let patched = member
        .patch(&format!("{BASE}/{payment_id}"), json!({"amount": 25}))
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    let stored: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT amount FROM payments WHERE id = ?1",
                [payment_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored, 250_000);
}

#[tokio::test]
async fn stats_show_a_member_only_the_payments_of_bills_they_made() {
    let app = app().await;
    let admin = app.admin().await;
    // A member who may read payments and see prices, with no invoice rights.
    let member = app.with_permissions(&["see_prices"]).await;
    let admin_id = admin.user_id;
    let member_id = member.user_id;
    let (_, project_id) = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO projects (name, client_id, created_by, created_at, updated_at)
                 VALUES ('P', 1, ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [admin_id],
            )?;
            Ok((0i64, tx.last_insert_rowid()))
        })
        .await;
    let invoice_reply = admin
        .post(
            INVOICES,
            json!({
                "client_id": 1,
                "project_id": project_id,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "500"}]
            }),
        )
        .await;
    assert_eq!(invoice_reply.status, 201, "{}", invoice_reply.json);
    let invoice_id = invoice_reply.json["invoice"]["id"].as_i64().unwrap();
    let sent = admin
        .post(
            &format!("{INVOICES}/{invoice_id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, duration_seconds, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04', '2026-03-04T09:00:00Z', 3600, '2026-03-04T09:00:00Z', '2026-03-04T09:00:00Z')",
            params![member_id, project_id],
        )?;
        Ok(())
    })
    .await;
    let paid = admin
        .post(
            BASE,
            json!({"invoice_id": invoice_id, "amount": 500, "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);
    let list = member.get(BASE).await;
    let stats = member.get("/api/v1/payments/stats").await;
    assert_eq!(list.json["total"], 0);
    assert_eq!(stats.json["total_payments"], 0, "{}", stats.json);
    assert_eq!(stats.json["total_amount"], 0.0);
}

#[tokio::test]
async fn stats_follow_the_list_filters() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(&admin, "100").await;
    assert_eq!(
        admin
            .post(
                BASE,
                json!({"invoice_id": invoice, "amount": 40, "payment_date": "2026-03-04", "method": "cash"})
            )
            .await
            .status,
        201
    );
    assert_eq!(
        admin
            .post(
                BASE,
                json!({"invoice_id": invoice, "amount": 60, "payment_date": "2026-03-05", "method": "bank_transfer", "status": "pending"})
            )
            .await
            .status,
        201
    );
    let pending = admin.get("/api/v1/payments/stats?status=pending").await;
    assert_eq!(pending.status, 200, "{}", pending.json);
    assert_eq!(pending.json["total_payments"], 1);
    assert_eq!(pending.json["total_amount"], 60.0);
    let cash = admin.get("/api/v1/payments/stats?method=cash").await;
    assert_eq!(cash.json["total_amount"], 40.0);
}

#[tokio::test]
async fn the_receipt_mail_escapes_the_client_name() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute(
            "UPDATE clients SET name = '<img src=x onerror=alert(1)>' WHERE id = 1",
            [],
        )?;
        Ok(())
    })
    .await;
    let invoice = sent_bill(&admin, "10").await;
    let paid = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "amount": 10, "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);
    let mails = app.mails().await;
    let html = mails
        .iter()
        .filter_map(|m| m.html.clone())
        .find(|h| h.contains("Payment Received"))
        .unwrap_or_default();
    assert!(!html.is_empty());
    assert!(
        !html.contains("<img src=x onerror=alert(1)>"),
        "raw html in {html}"
    );
    assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"));
}

#[tokio::test]
async fn a_written_off_bill_refuses_payments() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = sent_bill(&admin, "100").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'written_off' WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .post(
            BASE,
            json!({"invoice_id": invoice, "amount": 10, "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert_eq!(reply.json["code"], "invoice_written_off");
}
