//! fix25: portal bills never show a negative amount to pay, paid totals match the bills
//! (review rev15 finding 7, rule C), and a PayPal capture that is not completed waits
//! (finding 4, rule D).

use std::sync::{Arc, Mutex};

use twb_core::axum::extract::Path as AxumPath;
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/client-portal";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_bills::area(),
        twb_stock::area(),
        twb_payments::area(),
        twb_projects::area(),
        twb_budgets::area(),
        twb_issues::area(),
        twb_quotes::area(),
        twb_users::area(),
        twb_onlinepay::area(),
        twb_portal::area(),
        twb_core::Area::new("authmethod").settings(&[twb_core::Setting::choice(
            "auth_method",
            &["none", "local", "oidc", "ldap", "saml", "both", "all"],
            "local",
            "Sign-in method",
        )]),
    ])
    .await;
    app.write(|tx| {
        tx.set_setting("app_base_url", "https://office.example.test")?;
        Ok(())
    })
    .await;
    app
}

async fn make_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, status, created_at, updated_at)
             VALUES (?1, 'client@example.test', 'active', ?2, ?2)",
            params![name, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn portal_user(app: &TestApp, client_id: i64) -> Client {
    let client = app.member().await;
    let id = client.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1, portal_only = 0 WHERE id = ?2",
            params![client_id, id],
        )?;
        Ok(())
    })
    .await;
    client
}

async fn make_invoice(admin: &Client, client_id: i64) -> i64 {
    let reply = admin
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": client_id,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().unwrap();
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{id}/status"),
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
async fn an_overpaid_bill_shows_zero_outstanding_and_the_money_received_in_the_portal() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    let invoice = make_invoice(&admin, acme).await;
    for _ in 0..2 {
        let paid = admin
            .post(
                "/api/v1/payments",
                json!({"invoice_id": invoice, "amount": "100", "payment_date": "2026-03-04"}),
            )
            .await;
        assert_eq!(paid.status, 201, "{}", paid.json);
    }

    let detail = a.get(&format!("{BASE}/invoices/{invoice}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    let row = &detail.json["invoice"];
    assert_eq!(money(&row["outstanding_amount"]), 0.0, "{}", row);
    assert_eq!(row["overpaid_amount"], 100, "{}", row);
    assert_eq!(row["amount_paid"], 200, "{}", row);

    let list = a.get(&format!("{BASE}/invoices")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    let item = &list.json["invoices"][0];
    assert_eq!(money(&item["outstanding_amount"]), 0.0, "{}", item);
    assert_eq!(item["overpaid_amount"], 100, "{}", item);

    let report = a.get(&format!("{BASE}/reports?days=30")).await;
    assert_eq!(report.status, 200, "{}", report.json);
    let summary = &report.json["invoice_summary"];
    assert_eq!(money(&summary["paid_amount"]), 200.0, "{}", summary);
    assert_eq!(money(&summary["unpaid"]), 0.0, "{}", summary);
    assert_eq!(summary["overpaid_amount"], 100, "{}", summary);

    let dash = a.get(&format!("{BASE}/dashboard")).await;
    assert_eq!(dash.status, 200, "{}", dash.json);
    assert_eq!(
        money(&dash.json["unpaid_invoice_amount"]),
        0.0,
        "{}",
        dash.json
    );
    assert_eq!(dash.json["overpaid_invoice_amount"], 100, "{}", dash.json);
}

// ---------------------------------------------------------------------------------------------
// A PayPal capture that is PENDING is not booked; the client page says it is waiting.
// ---------------------------------------------------------------------------------------------

struct State {
    capture_status: String,
    invoice: String,
    value: String,
    currency: String,
}

fn paypal_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({"name": "INVALID_REQUEST", "message": message})),
    )
        .into_response()
}

fn paypal_stand_in(state: Arc<Mutex<State>>) -> Router {
    Router::new()
        .route(
            "/v1/oauth2/token",
            post(|| async {
                Json(json!({
                    "access_token": "TOKEN1",
                    "token_type": "Bearer",
                    "expires_in": 32400
                }))
            }),
        )
        .route(
            "/v2/checkout/orders",
            post({
                let state = state.clone();
                move |_headers: HeaderMap, body: String| {
                    let state = state.clone();
                    async move {
                        let payload: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                        let unit = payload
                            .get("purchase_units")
                            .and_then(Value::as_array)
                            .and_then(|u| u.first())
                            .cloned()
                            .unwrap_or(Value::Null);
                        let mut guard = state.lock().unwrap();
                        guard.invoice = unit
                            .get("custom_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        guard.value = unit
                            .get("amount")
                            .and_then(|a| a.get("value"))
                            .and_then(Value::as_str)
                            .unwrap_or("0")
                            .to_owned();
                        guard.currency = unit
                            .get("amount")
                            .and_then(|a| a.get("currency_code"))
                            .and_then(Value::as_str)
                            .unwrap_or("EUR")
                            .to_owned();
                        drop(guard);
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "ORDER1",
                                "status": "PAYER_ACTION_REQUIRED",
                                "links": [{
                                    "href": "https://www.sandbox.paypal.com/checkoutnow?token=ORDER1",
                                    "rel": "payer-action",
                                    "method": "GET"
                                }]
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/v2/checkout/orders/{id}",
            get({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>| {
                    let state = state.clone();
                    async move {
                        if id != "ORDER1" {
                            return paypal_error(StatusCode::NOT_FOUND, "Order not found.");
                        }
                        let invoice = state.lock().unwrap().invoice.clone();
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": "ORDER1",
                                "status": "APPROVED",
                                "purchase_units": [{"reference_id": invoice.clone(), "custom_id": invoice}]
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/v2/checkout/orders/{id}/capture",
            post({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>| {
                    let state = state.clone();
                    async move {
                        if id != "ORDER1" {
                            return paypal_error(StatusCode::NOT_FOUND, "Order not found.");
                        }
                        let guard = state.lock().unwrap();
                        let status = guard.capture_status.clone();
                        let invoice = guard.invoice.clone();
                        let value = guard.value.clone();
                        let currency = guard.currency.clone();
                        drop(guard);
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "ORDER1",
                                "status": "COMPLETED",
                                "purchase_units": [{
                                    "reference_id": invoice.clone(),
                                    "custom_id": invoice,
                                    "payments": {"captures": [{
                                        "id": "CAP1",
                                        "status": status,
                                        "custom_id": invoice,
                                        "amount": {"currency_code": currency, "value": value}
                                    }]}
                                }]
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
}

#[tokio::test]
async fn a_pending_paypal_capture_in_the_client_page_is_not_booked_and_says_waiting() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    let gateway = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "PayPal",
                "provider": "paypal",
                "is_test_mode": true,
                "client_id": "client_example",
                "client_secret": "secret_example",
                "webhook_id": "WH_example"
            }),
        )
        .await;
    assert_eq!(gateway.status, 201, "{}", gateway.json);
    let invoice = make_invoice(&admin, acme).await;
    app.stand_in(paypal_stand_in(Arc::new(Mutex::new(State {
        capture_status: "PENDING".to_owned(),
        invoice: String::new(),
        value: "100.00".to_owned(),
        currency: "EUR".to_owned(),
    }))))
    .await;

    let started = a
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    assert_eq!(
        started.json["url"],
        "https://www.sandbox.paypal.com/checkoutnow?token=ORDER1"
    );

    let done = a
        .get(&format!(
            "{BASE}/payment/success?invoice_id={invoice}&token=ORDER1"
        ))
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    assert_eq!(done.json["is_paid"], false, "{}", done.json);
    assert_eq!(done.json["ledger_written"], false, "{}", done.json);
    assert_eq!(
        done.json["message"],
        "We are waiting for the payment service"
    );
    let (status, paid, payments): (String, i64, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT coalesce(payment_status, ''), coalesce(amount_paid, 0),
                        (SELECT count(*) FROM payments WHERE invoice_id = ?1)
                 FROM invoices WHERE id = ?1",
                [invoice],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!((status.as_str(), paid, payments), ("unpaid", 0, 0));
}
