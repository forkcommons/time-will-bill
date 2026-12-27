//! Tests from review 7 that stay: the faults they once showed must not come back.
use twb_core::axum::http::StatusCode;
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
use twb_core::serde_json::json;
use twb_core::testing::{Client, TestApp};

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
        twb_onlinepay::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at, custom_fields)
             VALUES (1, 'Example Client', 'billing@example.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

async fn bill(who: &Client, total: &str) -> i64 {
    let reply = who
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": total }]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().unwrap();
    let sent = who
        .post(
            &format!("/api/v1/invoices/{id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

async fn paypal_gateway(app: &TestApp, admin: &Client) {
    let gateway = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "PayPal",
                "provider": "paypal",
                "client_id": "client_example",
                "client_secret": "secret_example",
                "webhook_id": "WH1",
                "is_test_mode": true
            }),
        )
        .await;
    assert_eq!(gateway.status, 201, "{}", gateway.json);
    let _ = app;
}

#[tokio::test]
async fn a_paypal_capture_pays_only_the_invoice_the_order_was_made_for() {
    let app = app().await;
    let admin = app.admin().await;
    let own = bill(&admin, "10").await;
    let victim = bill(&admin, "100").await;
    paypal_gateway(&app, &admin).await;
    let (gw, config) = app
        .read(|r| {
            Ok(
                twb_payments::gateway::active_gateway_with_config(r, "paypal")?
                    .expect("paypal gateway"),
            )
        })
        .await;
    // Stand-in PayPal: the capture was created for invoice `own`.
    let own_for_route = own;
    let captures = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let captured = captures.clone();
    let router = Router::new()
        .route(
            "/v1/oauth2/token",
            post(|| async {
                Json(json!({
                    "access_token": "A21_example_token",
                    "token_type": "Bearer",
                    "expires_in": 32400
                }))
            }),
        )
        .route(
            "/v2/checkout/orders/{id}",
            get(move || async move {
                Json(json!({
                    "id": "ORDER_OWN",
                    "status": "APPROVED",
                    "purchase_units": [{"reference_id": own_for_route.to_string()}]
                }))
            }),
        )
        .route(
            "/v2/checkout/orders/{id}/capture",
            post(move || {
                captured.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async move {
                    (
                        StatusCode::CREATED,
                        Json(json!({
                            "id": "ORDER_OWN",
                            "status": "COMPLETED",
                            "purchase_units": [{
                                "reference_id": own_for_route.to_string(),
                                "custom_id": own_for_route.to_string(),
                                "payments": {"captures": [{
                                    "id": "CAP_OWN",
                                    "status": "COMPLETED",
                                    "amount": {"currency_code": "EUR", "value": "10.00"}
                                }]}
                            }]
                        })),
                    )
                }
            }),
        );
    let _url = app.stand_in(router).await;

    // An address id of another bill is refused; nothing is paid on it.
    let wrong =
        twb_onlinepay::checkout::capture_paypal_return(&app.app, &gw, &config, "ORDER_OWN", victim)
            .await
            .expect("capture call");
    assert!(!wrong.success, "{:?}", wrong.message);
    assert_eq!(
        captures.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "no money is taken for a wrong bill"
    );
    let victim_after =
        admin.get(&format!("/api/v1/invoices/{victim}")).await.json["invoice"].clone();
    assert_eq!(victim_after["amount_paid"], 0);
    assert_eq!(victim_after["payment_status"], "unpaid");

    // The order's own bill is paid.
    let right =
        twb_onlinepay::checkout::capture_paypal_return(&app.app, &gw, &config, "ORDER_OWN", own)
            .await
            .expect("capture call");
    assert!(right.success, "{:?}", right.message);
    let own_after = admin.get(&format!("/api/v1/invoices/{own}")).await.json["invoice"].clone();
    assert_eq!(own_after["amount_paid"], 10);
    assert_eq!(own_after["payment_status"], "fully_paid");
}

#[tokio::test]
async fn a_cancelled_or_written_off_bill_owes_nothing_and_cannot_start_a_checkout() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.set_setting("app_base_url", "https://office.example.test")?;
        Ok(())
    })
    .await;
    let gateway = admin
        .post(
            "/api/v1/payment-gateways",
            json!({"name": "Stripe", "provider": "stripe", "api_key": "sk_test_example", "is_test_mode": true}),
        )
        .await;
    assert_eq!(gateway.status, 201, "{}", gateway.json);
    let invoice = bill(&admin, "50").await;
    let cancel = admin
        .post(
            &format!("/api/v1/invoices/{invoice}/status"),
            json!({"new_status": "cancelled", "cancel_reason": "test"}),
        )
        .await;
    assert_eq!(cancel.status, 200, "{}", cancel.json);
    let pay = admin.get(&format!("/api/v1/invoices/{invoice}/pay")).await;
    assert_eq!(pay.status, 200, "{}", pay.json);
    assert_eq!(pay.json["invoice"]["outstanding"], 0);
    let started = admin
        .post(&format!("/api/v1/invoices/{invoice}/pay"), json!({}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], false);
    assert!(
        started.json["message"]
            .as_str()
            .unwrap_or("")
            .contains("outstanding"),
        "{}",
        started.json
    );

    let written_off = bill(&admin, "50").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'written_off' WHERE id = ?1",
            [written_off],
        )?;
        Ok(())
    })
    .await;
    let pay = admin
        .get(&format!("/api/v1/invoices/{written_off}/pay"))
        .await;
    assert_eq!(pay.json["invoice"]["outstanding"], 0);
    let started = admin
        .post(&format!("/api/v1/invoices/{written_off}/pay"), json!({}))
        .await;
    assert_eq!(started.json["success"], false);
}

#[test]
fn a_crafted_stripe_timestamp_does_not_overflow() {
    assert!(!twb_onlinepay::stripe::check_signature(
        "whsec_test",
        Some("t=-9223372036854775808,v1=abcd"),
        b"{}",
        0
    ));
    assert!(!twb_onlinepay::stripe::check_signature(
        "whsec_test",
        Some("t=9223372036854775807,v1=abcd"),
        b"{}",
        -1
    ));
}
