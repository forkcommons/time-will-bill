//! Payments through the real doors: creating, partial and over-paid bills, updates, refunds,
//! bulk actions, statistics, analytics, exports, the receipt mail and notice, gateway
//! transactions and the Stripe calls against a stand-in server. Clock: 2026-03-04 10:00 UTC.

use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Dec4, User};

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
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL),
                    (2, 'Bolt', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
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

fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or_else(|| panic!("no number: {v}"))
}

async fn bill(who: &Client, body: Value, status: &str) -> i64 {
    let reply = who.post(INVOICES, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let invoice = id(&reply.json["invoice"]);
    if status != "draft" {
        let sent = who
            .post(
                &format!("{INVOICES}/{invoice}/status"),
                json!({ "new_status": status }),
            )
            .await;
        assert_eq!(sent.status, 200, "{}", sent.json);
    }
    invoice
}

async fn payment(who: &Client, body: Value) -> (u16, Value) {
    let reply = who.post(BASE, body).await;
    (reply.status, reply.json)
}

async fn bill_json(who: &Client, invoice: i64) -> Value {
    who.get(&format!("{INVOICES}/{invoice}")).await.json["invoice"].clone()
}

#[tokio::test]
async fn partial_and_pending_payments_add_up_and_overpayment_is_named() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "21",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
        "sent",
    )
    .await;
    for (amount, method, status) in [
        ("50", "bank_transfer", "completed"),
        ("30", "cash", "pending"),
        ("40", "bank_transfer", "completed"),
    ] {
        let (code, reply) = payment(
            &admin,
            json!({
                "invoice_id": invoice,
                "amount": amount,
                "payment_date": "2026-03-04",
                "method": method,
                "status": status,
            }),
        )
        .await;
        assert_eq!(code, 201, "{reply}");
    }
    let after = bill_json(&admin, invoice).await;
    assert_eq!(num(&after["amount_paid"]), 90.0);
    assert_eq!(after["payment_status"], "partially_paid");
    assert_eq!(after["status"], "sent");
    assert_eq!(num(&after["outstanding"]), 31.0);
    // A payment over what is open warns and names it.
    let small = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Small", "quantity": "1", "unit_price": "50" }],
        }),
        "sent",
    )
    .await;
    let (code, reply) = payment(
        &admin,
        json!({ "invoice_id": small, "amount": "60", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 201, "{reply}");
    assert_eq!(reply["overpayment"], true);
    assert!(reply["warning"].as_str().unwrap_or("").contains("exceeds"));
    let after = bill_json(&admin, small).await;
    assert_eq!(after["status"], "paid");
    assert_eq!(after["payment_status"], "overpaid");
    assert_eq!(num(&after["amount_paid"]), 60.0);
    // A draft paid in full gets its number and becomes paid.
    let draft = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Draft", "quantity": "1", "unit_price": "100" }],
        }),
        "draft",
    )
    .await;
    let (code, reply) = payment(
        &admin,
        json!({ "invoice_id": draft, "amount": "100", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 201, "{reply}");
    let after = bill_json(&admin, draft).await;
    assert_eq!(after["status"], "paid");
    assert_eq!(after["payment_status"], "fully_paid");
    // Events: payment.created for each and invoice.paid when a bill is settled.
    let events = app.events().await;
    assert_eq!(
        events
            .iter()
            .filter(|(name, _)| name == "payment.created")
            .count(),
        5
    );
    assert!(events.iter().any(|(name, data)| {
        name == "invoice.paid" && data["invoice_id"] == small && data["payment_id"].is_i64()
    }));
    // The stats door sums every payment, as the old program.
    let stats = admin.get(&format!("{BASE}/stats")).await;
    assert_eq!(stats.status, 200, "{}", stats.json);
    assert_eq!(stats.json["total_payments"], 5);
    assert_eq!(stats.json["by_status"]["completed"]["count"], 4);
    assert_eq!(stats.json["by_status"]["completed"]["amount"], 250.0);
    assert_eq!(stats.json["by_status"]["pending"]["count"], 1);
}

#[tokio::test]
async fn wrong_input_and_a_cancelled_bill_are_refused() {
    let app = app().await;
    let admin = app.admin().await;
    let cancelled = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Gone", "quantity": "1", "unit_price": "10" }],
        }),
        "sent",
    )
    .await;
    assert_eq!(
        admin
            .delete(&format!("{INVOICES}/{cancelled}"))
            .await
            .status,
        200
    );
    let (code, reply) = payment(
        &admin,
        json!({ "invoice_id": cancelled, "amount": "5", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 409, "{reply}");
    assert_eq!(reply["code"], "invoice_cancelled");
    let open = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Open", "quantity": "1", "unit_price": "10" }],
        }),
        "sent",
    )
    .await;
    for (body, field) in [
        (json!({}), "invoice_id"),
        (json!({ "invoice_id": open }), "amount"),
        (json!({ "invoice_id": open, "amount": "0" }), "amount"),
        (json!({ "invoice_id": open, "amount": "-3" }), "amount"),
        (
            json!({ "invoice_id": open, "amount": "5", "status": "bogus" }),
            "status",
        ),
        (
            json!({ "invoice_id": open, "amount": "5", "gateway_fee": "-1" }),
            "gateway_fee",
        ),
    ] {
        let reply = admin.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert!(
            reply.json.to_string().contains(field),
            "{body}: {}",
            reply.json
        );
    }
    let missing = admin
        .post(BASE, json!({ "invoice_id": 999_999, "amount": "5" }))
        .await;
    assert_eq!(missing.status, 404, "{}", missing.json);
    // A pending payment may not be refunded.
    let (code, reply) = payment(
        &admin,
        json!({
            "invoice_id": open,
            "amount": "5",
            "payment_date": "2026-03-04",
            "status": "pending",
        }),
    )
    .await;
    assert_eq!(code, 201, "{reply}");
    let pending = id(&reply["payment"]);
    let refund = admin
        .post(&format!("{BASE}/{pending}/refund"), json!({}))
        .await;
    assert_eq!(refund.status, 409, "{}", refund.json);
}

#[tokio::test]
async fn a_draft_asking_for_approval_cannot_be_paid() {
    let app = app().await;
    let admin = app.admin().await;
    let draft = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
        "draft",
    )
    .await;
    let asked = admin
        .post(
            &format!("{INVOICES}/{draft}/request-approval"),
            json!({ "approvers": [admin.user_id] }),
        )
        .await;
    assert_eq!(asked.status, 201, "{}", asked.json);
    let (code, reply) = payment(
        &admin,
        json!({ "invoice_id": draft, "amount": "100", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 409, "{reply}");
    assert_eq!(reply["reason"], "approval_required");
    // Nothing was written: the bill is still a draft with no payment.
    let bill = bill_json(&admin, draft).await;
    assert_eq!(bill["status"], "draft");
    assert_eq!(num(&bill["amount_paid"]), 0.0);
    let list = admin.get(BASE).await;
    assert_eq!(list.json["pagination"]["total"], 0);
    // Once approved, the payment goes through and settles the bill.
    let approval = id(&asked.json["approval"]);
    let approved = admin
        .post(
            &format!("/api/v1/invoice-approvals/{approval}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    let (code, reply) = payment(
        &admin,
        json!({ "invoice_id": draft, "amount": "100", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 201, "{reply}");
    assert_eq!(bill_json(&admin, draft).await["status"], "paid");
}

#[tokio::test]
async fn updating_refunding_and_deleting_a_payment_moves_the_bill_back_and_forth() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "21",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
        "sent",
    )
    .await;
    let (code, created) = payment(
        &admin,
        json!({ "invoice_id": invoice, "amount": "100", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 201, "{created}");
    let payment_id = id(&created["payment"]);
    assert_eq!(
        bill_json(&admin, invoice).await["payment_status"],
        "partially_paid"
    );
    // Raise it to the whole bill: paid.
    let updated = admin
        .put(
            &format!("{BASE}/{payment_id}"),
            json!({ "amount": "121", "method": "cash", "reference": "R-1", "gateway_fee": "1.50" }),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(num(&updated.json["payment"]["net_amount"]), 119.5);
    assert_eq!(updated.json["payment"]["method"], "cash");
    let bill_now = bill_json(&admin, invoice).await;
    assert_eq!(bill_now["status"], "paid");
    assert_eq!(bill_now["payment_status"], "fully_paid");
    // Change the status to refunded through the refund door: the bill is sent again.
    let refunded = admin
        .post(
            &format!("{BASE}/{payment_id}/refund"),
            json!({ "reason": "Returned" }),
        )
        .await;
    assert_eq!(refunded.status, 200, "{}", refunded.json);
    assert_eq!(refunded.json["payment"]["status"], "refunded");
    let bill_now = bill_json(&admin, invoice).await;
    assert_eq!(bill_now["status"], "sent");
    assert_eq!(num(&bill_now["amount_paid"]), 0.0);
    assert_eq!(bill_now["payment_status"], "unpaid");
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, data)| { name == "payment.refunded" && data["payment_id"] == payment_id })
    );
    // Refunding again is refused.
    let again = admin
        .post(&format!("{BASE}/{payment_id}/refund"), json!({}))
        .await;
    assert_eq!(again.status, 409, "{}", again.json);
    // Put a second completed payment in, then delete it.
    let (_, second) = payment(
        &admin,
        json!({ "invoice_id": invoice, "amount": "121", "payment_date": "2026-03-04" }),
    )
    .await;
    let second_id = id(&second["payment"]);
    assert_eq!(bill_json(&admin, invoice).await["status"], "paid");
    assert_eq!(
        admin.delete(&format!("{BASE}/{second_id}")).await.status,
        200
    );
    let bill_now = bill_json(&admin, invoice).await;
    assert_eq!(bill_now["status"], "sent");
    assert_eq!(num(&bill_now["amount_paid"]), 0.0);
    // Bulk actions change many at once.
    let third = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "One", "quantity": "1", "unit_price": "20" }],
        }),
        "sent",
    )
    .await;
    let (_, p3) = payment(
        &admin,
        json!({ "invoice_id": third, "amount": "20", "payment_date": "2026-03-04" }),
    )
    .await;
    let p3_id = id(&p3["payment"]);
    let bulk = admin
        .post(
            &format!("{BASE}/bulk-status"),
            json!({ "payment_ids": [p3_id, payment_id], "status": "pending" }),
        )
        .await;
    assert_eq!(bulk.status, 200, "{}", bulk.json);
    assert_eq!(bulk.json["updated_count"], 2);
    assert_eq!(bill_json(&admin, third).await["status"], "sent");
    let bulk = admin
        .post(
            &format!("{BASE}/bulk-status"),
            json!({ "payment_ids": [p3_id], "status": "weird" }),
        )
        .await;
    assert_eq!(bulk.status, 400, "{}", bulk.json);
    let bulk = admin
        .post(
            &format!("{BASE}/bulk-delete"),
            json!({ "payment_ids": [p3_id] }),
        )
        .await;
    assert_eq!(bulk.status, 200, "{}", bulk.json);
    assert_eq!(bulk.json["deleted_count"], 1);
    assert_eq!(admin.get(&format!("{BASE}/{p3_id}")).await.status, 404);
}

#[tokio::test]
async fn a_completed_payment_notices_the_client_and_sends_the_receipt() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
        "sent",
    )
    .await;
    let (code, reply) = payment(
        &admin,
        json!({
            "invoice_id": invoice,
            "amount": "100",
            "payment_date": "2026-03-04",
            "method": "bank_transfer",
            "reference": "TX-9",
        }),
    )
    .await;
    assert_eq!(code, 201, "{reply}");
    // The portal notification is made by the portal area from this event; payments writes no
    // row into the portal table.
    let events = app.events().await;
    assert!(events.iter().any(|(name, payload)| {
        name == "payment.created" && payload["invoice_id"] == json!(invoice)
    }));
    assert!(events.iter().any(|(name, payload)| {
        name == "invoice.paid" && payload["invoice_id"] == json!(invoice)
    }));
    let notices: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM client_notifications WHERE client_id = 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(notices, 0);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].to, vec!["pay@acme.test".to_owned()]);
    assert!(mails[0].subject.contains("Payment Receipt"));
    assert!(mails[0].html.as_deref().unwrap_or("").contains("100.00"));
    // A pending payment sends nothing.
    let second = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "10" }],
        }),
        "sent",
    )
    .await;
    let _ = payment(
        &admin,
        json!({
            "invoice_id": second,
            "amount": "10",
            "payment_date": "2026-03-04",
            "status": "pending",
        }),
    )
    .await;
    assert_eq!(app.mails().await.len(), 1);
}

#[tokio::test]
async fn another_persons_payment_is_not_found_and_prices_are_hidden() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let invoice = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
        "sent",
    )
    .await;
    let (code, created) = payment(
        &admin,
        json!({ "invoice_id": invoice, "amount": "10", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 201, "{created}");
    let payment_id = id(&created["payment"]);
    for path in [format!("{BASE}/{payment_id}")] {
        assert_eq!(member.get(&path).await.status, 404);
    }
    assert_eq!(
        member
            .put(&format!("{BASE}/{payment_id}"), json!({ "amount": "5" }))
            .await
            .status,
        404
    );
    assert_eq!(
        member.delete(&format!("{BASE}/{payment_id}")).await.status,
        404
    );
    assert_eq!(
        member
            .post(&format!("{BASE}/{payment_id}/refund"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        member
            .post(
                BASE,
                json!({ "invoice_id": invoice, "amount": "5", "payment_date": "2026-03-04" }),
            )
            .await
            .status,
        404
    );
    assert_eq!(member.get(BASE).await.json["pagination"]["total"], 0);
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    let read_only = app.api_key(&admin, &["read:payments"]).await;
    assert_eq!(read_only.get(BASE).await.status, 200);
    assert_eq!(
        read_only
            .post(
                BASE,
                json!({ "invoice_id": invoice, "amount": "5", "payment_date": "2026-03-04" }),
            )
            .await
            .status,
        403
    );
    // The member's own bill and payment: the money is hidden without prices.
    let own = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Own", "quantity": "1", "unit_price": "100" }],
        }),
        "sent",
    )
    .await;
    let owner = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            twb_core::rusqlite::params![owner, own],
        )?;
        Ok(())
    })
    .await;
    let (code, reply) = payment(
        &member,
        json!({ "invoice_id": own, "amount": "10", "payment_date": "2026-03-04" }),
    )
    .await;
    assert_eq!(code, 201, "{reply}");
    let mine = member
        .get(&format!("{BASE}/{}", id(&reply["payment"])))
        .await;
    assert!(mine.json["payment"]["amount"].is_null(), "{}", mine.json);
    assert_eq!(member.get(BASE).await.json["pagination"]["total"], 1);
}

#[tokio::test]
async fn stats_analytics_and_exports_work() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
        "sent",
    )
    .await;
    let _ = payment(
        &admin,
        json!({
            "invoice_id": invoice,
            "amount": "100",
            "payment_date": "2026-03-04",
            "method": "bank_transfer",
        }),
    )
    .await;
    let stats = admin
        .get(&format!(
            "{BASE}/stats?date_from=2026-03-01&date_to=2026-03-31"
        ))
        .await;
    assert_eq!(stats.status, 200, "{}", stats.json);
    assert_eq!(stats.json["total_amount"], 100.0);
    assert_eq!(stats.json["by_method"]["bank_transfer"]["count"], 1);
    assert_eq!(stats.json["by_month"]["2026-03"]["amount"], 100.0);
    for (path, key) in [
        ("/api/v1/analytics/payments-over-time?days=30", "labels"),
        (
            "/api/v1/analytics/payments-by-status?days=30",
            "count_dataset",
        ),
        ("/api/v1/analytics/payments-by-method?days=30", "datasets"),
        ("/api/v1/analytics/payment-summary?days=30", "total_amount"),
        (
            "/api/v1/analytics/revenue-vs-payments?days=30",
            "collection_rate",
        ),
    ] {
        let reply = admin.get(path).await;
        assert_eq!(reply.status, 200, "{path}: {}", reply.json);
        assert!(reply.json.get(key).is_some(), "{path}: {}", reply.json);
    }
    let summary = admin.get("/api/v1/analytics/payment-summary?days=30").await;
    assert_eq!(summary.json["total_amount"], 100.0);
    assert_eq!(summary.json["payment_count"], 1);
    let csv = admin.get(&format!("{BASE}/export?format=csv")).await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    assert!(csv.text().contains("Invoice Number"), "{}", csv.text());
    assert!(csv.text().contains("bank_transfer"), "{}", csv.text());
    let xlsx = admin.get(&format!("{BASE}/export?format=xlsx")).await;
    assert_eq!(xlsx.status, 200, "{}", xlsx.text());
    assert_eq!(&xlsx.body[..2], b"PK");
}

#[tokio::test]
async fn gateway_transactions_and_the_provider_registry_work() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "0",
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
        "sent",
    )
    .await;
    let (gateway_id, transaction_ref) = app
        .write({
            let user_id = admin.user_id;
            move |tx| {
                let user =
                    User::load(tx, user_id)?.ok_or_else(|| twb_core::Error::internal("user"))?;
                let gateway = twb_payments::gateway::create_gateway(
                    tx,
                    &user,
                    "Stripe test",
                    "stripe",
                    &json!({"api_key": "sk_test_123", "webhook_secret": "whsec_x"}),
                    true,
                )?;
                // The sealed configuration is not stored in the clear.
                let stored: String = tx.query_row(
                    "SELECT config FROM payment_gateways WHERE id = ?1",
                    [gateway.id],
                    |x| x.get(0),
                )?;
                assert!(!stored.contains("sk_test_123"));
                let opened = twb_payments::gateway::gateway_config(tx, gateway.id)?;
                assert_eq!(opened["api_key"], "sk_test_123");
                let transaction = twb_payments::gateway::process_payment(
                    tx,
                    &user,
                    invoice,
                    gateway.id,
                    Dec4::parse("100")?,
                    "card",
                    None,
                )?;
                let updated = twb_payments::gateway::update_transaction_status(
                    tx,
                    &transaction.transaction_id,
                    "completed",
                    Some(&json!({"fee": "2.50", "net_amount": "97.50"})),
                    None,
                    None,
                )?;
                assert_eq!(updated.status, "completed");
                assert_eq!(updated.gateway_fee.unwrap().to_string(), "2.5");
                let payments = twb_payments::gateway::get_invoice_transactions(tx, invoice)?;
                assert_eq!(payments.len(), 1);
                // The ledger row is made once for a webhook transaction.
                let first = twb_payments::gateway::ensure_payment_ledger(
                    tx,
                    &user,
                    &transaction.transaction_id,
                    invoice,
                    Dec4::parse("100")?,
                    "EUR",
                    "stripe",
                )?;
                let second = twb_payments::gateway::ensure_payment_ledger(
                    tx,
                    &user,
                    &transaction.transaction_id,
                    invoice,
                    Dec4::parse("100")?,
                    "EUR",
                    "stripe",
                )?;
                assert_eq!(first.map(|p| p.id), second.map(|p| p.id));
                Ok((gateway.id, transaction.transaction_id))
            }
        })
        .await;
    assert!(gateway_id > 0 && !transaction_ref.is_empty());
    let events = app.events().await;
    assert!(events.iter().any(|(name, _)| name == "payment.processed"));
    let gateway = app
        .read(move |r| twb_payments::gateway::get_active_gateway(r, Some("stripe")))
        .await
        .expect("gateway");
    assert_eq!(gateway.id, gateway_id);
    let found = app
        .read(move |r| twb_payments::gateway::get_gateway(r, gateway_id))
        .await
        .expect("found");
    assert_eq!(found.id, gateway_id);
}

#[tokio::test]
async fn stripe_calls_follow_the_documented_shape_through_a_stand_in() {
    let app = app().await;
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let state = seen.clone();
    let router = Router::new()
        .route(
            "/v1/payment_intents",
            post({
                let state = state.clone();
                move |headers: HeaderMap, body: String| {
                    let state = state.clone();
                    async move {
                        assert!(
                            headers
                                .get("authorization")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .starts_with("Basic "),
                            "basic auth"
                        );
                        assert!(headers.get("stripe-version").is_some(), "api version header");
                        state.lock().unwrap().push(json!({
                            "path": "/v1/payment_intents",
                            "body": body,
                        }));
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": "pi_test_1",
                                "object": "payment_intent",
                                "amount": 1999,
                                "currency": "eur",
                                "client_secret": "pi_test_1_secret_x",
                                "status": "requires_payment_method"
                            })),
                        )
                    }
                }
            }),
        )
        .route(
            "/v1/payment_intents/{id}",
            get({
                let seen = seen.clone();
                move |twb_core::axum::extract::Path(id): twb_core::axum::extract::Path<String>| {
                    let seen = seen.clone();
                    async move {
                        seen.lock().unwrap().push(json!({"path": "get", "id": id}));
                        Json(json!({"id": "pi_test_1", "object": "payment_intent", "status": "succeeded"}))
                    }
                }
            }),
        )
        .route(
            "/v1/refunds",
            post({
                let seen = seen.clone();
                move |body: String| {
                    let seen = seen.clone();
                    async move {
                        seen.lock().unwrap().push(json!({"path": "/v1/refunds", "body": body}));
                        Json(json!({"id": "re_test_1", "object": "refund", "amount": 1999, "status": "succeeded"}))
                    }
                }
            }),
        );
    app.stand_in(router).await;
    let intent = twb_payments::gateway::create_payment_intent(
        &app.app,
        "sk_test_key",
        Dec4::parse("19.99").unwrap(),
        "EUR",
        7,
        Some("Invoice 7"),
        Some(&json!({"order": "A"})),
    )
    .await
    .expect("payment intent");
    assert_eq!(intent["client_secret"], "pi_test_1_secret_x");
    let got = twb_payments::gateway::get_payment_intent(&app.app, "sk_test_key", "pi_test_1")
        .await
        .expect("get intent");
    assert_eq!(got["status"], "succeeded");
    let refund = twb_payments::gateway::stripe_refund(
        &app.app,
        "sk_test_key",
        "pi_test_1",
        Dec4::parse("19.99").unwrap(),
        "EUR",
        Some("Returned"),
    )
    .await
    .expect("refund");
    assert_eq!(refund["object"], "refund");
    let recorded = seen.lock().unwrap().clone();
    let create = recorded
        .iter()
        .find(|v| v["path"] == "/v1/payment_intents")
        .expect("create seen");
    let body = create["body"].as_str().unwrap_or("");
    assert!(body.contains("amount=1999"), "{body}");
    assert!(body.contains("currency=eur"), "{body}");
    assert!(body.contains("metadata%5Binvoice_id%5D=7"), "{body}");
    assert!(body.contains("metadata%5Border%5D=A"), "{body}");
    let refund = recorded
        .iter()
        .find(|v| v["path"] == "/v1/refunds")
        .expect("refund seen");
    let body = refund["body"].as_str().unwrap_or("");
    assert!(body.contains("payment_intent=pi_test_1"), "{body}");
    assert!(body.contains("reason=requested_by_customer"), "{body}");
}

#[tokio::test]
async fn stripe_amounts_use_the_currency_smallest_unit() {
    assert_eq!(
        twb_payments::rules::to_stripe_amount(Dec4::parse("19.99").unwrap(), "EUR").unwrap(),
        1999
    );
    assert_eq!(
        twb_payments::rules::to_stripe_amount(Dec4::parse("500").unwrap(), "JPY").unwrap(),
        500
    );
    assert_eq!(
        twb_payments::rules::to_stripe_amount(Dec4::parse("10.555").unwrap(), "BHD").unwrap(),
        10555
    );
    assert_eq!(
        twb_payments::rules::from_stripe_amount(1999, "EUR")
            .unwrap()
            .to_string(),
        "19.99"
    );
    assert_eq!(
        twb_payments::rules::from_stripe_amount(10555, "BHD")
            .unwrap()
            .to_string(),
        "10.555"
    );
    assert_eq!(
        twb_payments::rules::method_display("bank_transfer"),
        "Bank Transfer"
    );
    assert_eq!(
        twb_payments::rules::status_display("fully_paid"),
        "Fully Paid"
    );
    assert_eq!(twb_payments::rules::methods().len(), 9);
    assert_eq!(twb_payments::rules::statuses().len(), 4);
    assert_eq!(
        twb_payments::rules::payment_percentage(
            Dec4::parse("50").unwrap(),
            Dec4::parse("100").unwrap()
        )
        .unwrap()
        .to_string(),
        "50"
    );
    assert_eq!(
        twb_payments::rules::net_amount(
            Dec4::parse("100").unwrap(),
            Some(Dec4::parse("2.50").unwrap())
        )
        .unwrap()
        .to_string(),
        "97.5"
    );
}

#[tokio::test]
async fn the_stripe_stand_in_reports_a_rate_limit_and_a_refusal() {
    let app = app().await;
    let router = Router::new()
        .route(
            "/v1/payment_intents",
            post(|| async {
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", "7")],
                    Json(json!({"error": {"type": "rate_limit_error", "message": "Too many requests"}})),
                )
            }),
        )
        .route(
            "/v1/payment_intents/{id}",
            get(|| async {
                (
                    StatusCode::PAYMENT_REQUIRED,
                    Json(json!({"error": {"type": "card_error", "code": "card_declined", "message": "Declined"}})),
                )
            }),
        );
    app.stand_in(router).await;
    let limited = twb_payments::gateway::create_payment_intent(
        &app.app,
        "sk_test_key",
        Dec4::parse("5").unwrap(),
        "EUR",
        1,
        None,
        None,
    )
    .await;
    let error = limited.expect_err("429");
    assert_eq!(error.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(error.retry_after, Some(7));
    let declined = twb_payments::gateway::get_payment_intent(&app.app, "sk_test_key", "pi_1").await;
    let error = declined.expect_err("402");
    assert_eq!(error.status, StatusCode::BAD_GATEWAY);
    assert_eq!(error.message, "Declined");
    assert_eq!(
        error.extra.get("error_code").and_then(Value::as_str),
        Some("card_declined")
    );
}
