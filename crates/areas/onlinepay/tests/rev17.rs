//! Review rev17 proofs for fix25 (online payment). Uncommitted: each test shows a fault as it is.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use twb_core::axum::extract::Path as AxumPath;
use twb_core::axum::http::{HeaderMap, Method, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, Reply, TestApp};

const PAY: &str = "/api/v1/invoices";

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
        tx.set_setting("app_base_url", "https://office.example.test")?;
        Ok(())
    })
    .await;
    app
}

async fn sent_bill_currency(who: &Client, total: &str, currency: &str) -> i64 {
    let reply = who
        .post(
            PAY,
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "currency_code": currency,
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": total }]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().expect("invoice id");
    let sent = who
        .post(
            &format!("{PAY}/{id}/status"),
            json!({ "new_status": "sent" }),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

async fn sent_bill(who: &Client, total: &str) -> i64 {
    sent_bill_currency(who, total, "EUR").await
}

async fn link_token(admin: &Client, invoice: i64) -> String {
    let made = admin
        .post(&format!("{PAY}/{invoice}/link"), json!({}))
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    made.json["link"]["token"]
        .as_str()
        .expect("token")
        .to_owned()
}

async fn stripe_gateway(admin: &Client) -> i64 {
    let reply = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "Stripe Test",
                "provider": "stripe",
                "api_key": "sk_test_example",
                "webhook_secret": "whsec_example"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["gateway"]["id"].as_i64().expect("gateway id")
}

async fn stripe_event(app: &TestApp, event: &Value, secret: &str, timestamp: i64) -> Reply {
    let body = event.to_string().into_bytes();
    let signature = twb_onlinepay::stripe::sign_for_test(secret, timestamp, &body);
    app.anonymous()
        .with_header("stripe-signature", format!("t={timestamp},v1={signature}"))
        .send(
            Method::POST,
            "/api/v1/payment-gateways/stripe/webhook",
            "application/json",
            body,
        )
        .await
}

async fn invoice_state(app: &TestApp, invoice: i64) -> (String, i64, i64, i64) {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT coalesce(payment_status, ''), coalesce(amount_paid, 0),
                    (SELECT count(*) FROM payments WHERE invoice_id = ?1),
                    (SELECT count(*) FROM payment_transactions WHERE invoice_id = ?1)
             FROM invoices WHERE id = ?1",
            [invoice],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )?)
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// PayPal stand-in: token, create order, show order, capture (chosen status, fail once, already
// captured). It records the amount.value sent for the order.
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct PaypalState {
    orders: Mutex<HashMap<String, (String, String, String)>>,
    created: AtomicUsize,
    capture_calls: AtomicUsize,
    capture_status: Mutex<String>,
    fail_first_capture: AtomicBool,
    captured: AtomicBool,
    order_bodies: Mutex<Vec<Value>>,
}

fn paypal_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({"name": "INVALID_REQUEST", "message": message})),
    )
        .into_response()
}

fn paypal_stand_in(state: Arc<PaypalState>) -> Router {
    Router::new()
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
            "/v2/checkout/orders",
            post({
                let state = state.clone();
                move |headers: HeaderMap, body: String| {
                    let state = state.clone();
                    async move {
                        if headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            != "Bearer A21_example_token"
                        {
                            return paypal_error(StatusCode::UNAUTHORIZED, "Invalid token.");
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return paypal_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        };
                        state.order_bodies.lock().unwrap().push(payload.clone());
                        let unit = payload
                            .get("purchase_units")
                            .and_then(Value::as_array)
                            .and_then(|units| units.first())
                            .cloned()
                            .unwrap_or(Value::Null);
                        let invoice = unit
                            .get("custom_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let value = unit
                            .get("amount")
                            .and_then(|a| a.get("value"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let currency = unit
                            .get("amount")
                            .and_then(|a| a.get("currency_code"))
                            .and_then(Value::as_str)
                            .unwrap_or("EUR")
                            .to_owned();
                        if invoice.is_empty() || value.is_empty() || currency.is_empty() {
                            return paypal_error(
                                StatusCode::BAD_REQUEST,
                                "Order body is missing a required field.",
                            );
                        }
                        let n = state.created.fetch_add(1, Ordering::SeqCst) + 1;
                        let id = format!("ORDER{n}");
                        state
                            .orders
                            .lock()
                            .unwrap()
                            .insert(id.clone(), (invoice, value, currency));
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": id,
                                "status": "PAYER_ACTION_REQUIRED",
                                "links": [
                                    {"href": format!("https://www.sandbox.paypal.com/checkoutnow?token={id}"), "rel": "payer-action", "method": "GET"}
                                ]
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
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap| {
                    let state = state.clone();
                    async move {
                        if headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            != "Bearer A21_example_token"
                        {
                            return paypal_error(StatusCode::UNAUTHORIZED, "Invalid token.");
                        }
                        let found = state.orders.lock().unwrap().get(&id).cloned();
                        match found {
                            Some((invoice, _, _)) => (
                                StatusCode::OK,
                                Json(json!({
                                    "id": id,
                                    "status": "APPROVED",
                                    "purchase_units": [{
                                        "reference_id": invoice.clone(),
                                        "custom_id": invoice
                                    }]
                                })),
                            )
                                .into_response(),
                            None => paypal_error(StatusCode::NOT_FOUND, "Order not found."),
                        }
                    }
                }
            }),
        )
        .route(
            "/v2/checkout/orders/{id}/capture",
            post({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap| {
                    let state = state.clone();
                    async move {
                        if headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            != "Bearer A21_example_token"
                        {
                            return paypal_error(StatusCode::UNAUTHORIZED, "Invalid token.");
                        }
                        let found = state.orders.lock().unwrap().get(&id).cloned();
                        let Some((invoice, value, currency)) = found else {
                            return paypal_error(StatusCode::NOT_FOUND, "Order not found.");
                        };
                        state.capture_calls.fetch_add(1, Ordering::SeqCst);
                        if state.fail_first_capture.swap(false, Ordering::SeqCst) {
                            // PayPal took the money, then the answer to us failed.
                            state.captured.store(true, Ordering::SeqCst);
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(json!({"name": "INTERNAL_SERVER_ERROR", "message": "simulated timeout"})),
                            )
                                .into_response();
                        }
                        if state.captured.load(Ordering::SeqCst) {
                            return (
                                StatusCode::UNPROCESSABLE_ENTITY,
                                Json(json!({"name": "ORDER_ALREADY_CAPTURED", "message": "Order was already captured."})),
                            )
                                .into_response();
                        }
                        let capture_status = state.capture_status.lock().unwrap().clone();
                        if capture_status == "COMPLETED" {
                            state.captured.store(true, Ordering::SeqCst);
                        }
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": id,
                                "status": "COMPLETED",
                                "purchase_units": [{
                                    "reference_id": invoice.clone(),
                                    "custom_id": invoice.clone(),
                                    "payments": {"captures": [{
                                        "id": format!("CAP_{id}"),
                                        "status": capture_status,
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

fn paypal_headers() -> Vec<(&'static str, String)> {
    vec![
        ("paypal-auth-algo", "SHA256withRSA".to_owned()),
        (
            "paypal-cert-url",
            "https://api.sandbox.paypal.com/v1/notifications/certs/CERT_example".to_owned(),
        ),
        ("paypal-transmission-id", "transmission-1".to_owned()),
        ("paypal-transmission-sig", "made-up-signature".to_owned()),
        (
            "paypal-transmission-time",
            "2026-03-04T10:00:00Z".to_owned(),
        ),
    ]
}

async fn paypal_webhook(app: &TestApp, event: &Value) -> Reply {
    let mut client = app.anonymous();
    for (name, value) in paypal_headers() {
        client = client.with_header(name, value);
    }
    client
        .send(
            Method::POST,
            "/api/v1/payment-gateways/paypal/webhook",
            "application/json",
            event.to_string().into_bytes(),
        )
        .await
}

// ---------------------------------------------------------------------------------------------
// Mollie stand-in: create payment, records amount.value.
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct MollieState {
    created: AtomicUsize,
    amounts: Mutex<Vec<String>>,
}

fn mollie_stand_in(state: Arc<MollieState>) -> Router {
    Router::new().route(
        "/v2/payments",
        post({
            let state = state.clone();
            move |headers: HeaderMap, body: String| {
                let state = state.clone();
                async move {
                    if headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        != "Bearer test_mollie_key"
                    {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({"status": 401, "title": "Unauthorized"})),
                        )
                            .into_response();
                    }
                    let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"status": 400, "title": "Bad request"})),
                        )
                            .into_response();
                    };
                    let value = payload
                        .pointer("/amount/value")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if value.is_empty() {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"status": 400, "title": "Bad request"})),
                        )
                            .into_response();
                    }
                    state.amounts.lock().unwrap().push(value);
                    let n = state.created.fetch_add(1, Ordering::SeqCst) + 1;
                    (
                        StatusCode::CREATED,
                        Json(json!({
                            "id": format!("tr_test_{n}"),
                            "resource": "payment",
                            "status": "open",
                            "amount": payload["amount"].clone(),
                            "_links": {
                                "checkout": {"href": format!("https://www.mollie.com/checkout/tr_test_{n}")}
                            }
                        })),
                    )
                        .into_response()
                }
            }
        }),
    )
}

// ---------------------------------------------------------------------------------------------
// Finding 1: the gateway confirms money (late webhook) for a bill that was cancelled or written
// off while the checkout was open. The webhook is refused with 400 and the money is never booked.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn finding1_money_confirmed_on_a_cancelled_or_written_off_bill_is_refused_and_never_booked() {
    let app = app().await;
    let admin = app.admin().await;
    stripe_gateway(&admin).await;
    let now = app.read(|r| Ok(r.now().unix())).await;

    // The office cancels a sent bill while a client has its payment link.
    let cancelled = sent_bill(&admin, "100").await;
    let cancel = admin
        .post(
            &format!("{PAY}/{cancelled}/cancel"),
            json!({"reason": "The client said no."}),
        )
        .await;
    assert_eq!(cancel.status, 200, "{}", cancel.json);
    let event = json!({
        "id": "evt_cancel_late",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_cancel_late",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_cancel_late",
            "metadata": {"invoice_id": cancelled.to_string()}
        }}
    });
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    // The gateway has taken the money (signed event), yet the program refuses it:
    assert_eq!(reply.status, 400, "BUG if 2xx? {}", reply.json);
    assert!(
        reply.json["error"]
            .as_str()
            .unwrap_or("")
            .contains("cancelled"),
        "{}",
        reply.json
    );
    assert_eq!(
        invoice_state(&app, cancelled).await,
        ("unpaid".to_owned(), 0, 0, 0),
        "money taken by the gateway is not booked on the cancelled bill"
    );

    // The office writes off a sent bill; the client pays through the link afterwards.
    let written_off = sent_bill(&admin, "100").await;
    let wo = admin
        .post(
            &format!("{PAY}/{written_off}/write-off"),
            json!({"reason": "Given up."}),
        )
        .await;
    assert_eq!(wo.status, 200, "{}", wo.json);
    let event = json!({
        "id": "evt_wo_late",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_wo_late",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_wo_late",
            "metadata": {"invoice_id": written_off.to_string()}
        }}
    });
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(reply.status, 400, "BUG if 2xx? {}", reply.json);
    assert!(
        reply.json["error"]
            .as_str()
            .unwrap_or("")
            .contains("written off"),
        "{}",
        reply.json
    );
    assert_eq!(
        invoice_state(&app, written_off).await,
        ("unpaid".to_owned(), 0, 0, 0),
        "money taken by the gateway is not booked on the written-off bill"
    );
}

// ---------------------------------------------------------------------------------------------
// Finding 2: a bill with an older part payment shows "Payment received" on the return page when
// the online payment is only PENDING/FAILED (or not confirmed yet).
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn finding2_partially_paid_bill_says_payment_received_when_the_online_payment_failed() {
    let app = app().await;
    let admin = app.admin().await;
    stripe_gateway(&admin).await;
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(paypal_stand_in(paypal.clone())).await;
    let pgw = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "PayPal Test",
                "provider": "paypal",
                "is_test_mode": true,
                "client_id": "client_example",
                "client_secret": "secret_example",
                "webhook_id": "WH_example"
            }),
        )
        .await;
    assert_eq!(pgw.status, 201, "{}", pgw.json);

    // A bill of 100 with an older manual part payment of 20 (partially paid).
    let invoice = sent_bill(&admin, "100").await;
    let part = admin
        .post(
            "/api/v1/payments",
            json!({"invoice_id": invoice, "amount": "20", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(part.status, 201, "{}", part.json);
    let token = link_token(&admin, invoice).await;

    // Stripe return address (no order token): nothing is confirmed yet, but the bill says paid.
    let back = app
        .anonymous()
        .get(&format!("/public/bills/{token}/return"))
        .await;
    assert_eq!(back.status, 303, "{}", back.text());
    let location = back
        .headers
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    assert!(
        location.ends_with("paid=1"),
        "BUG: a return before any webhook showed paid: {location}"
    );
    let page = app.anonymous().get(&location).await.text();
    assert!(
        page.contains("Payment received. Thank you!"),
        "BUG: said payment received with no confirmed online payment: {page}"
    );

    // Now PayPal: the capture is FAILED (not booked at all), yet the return says paid.
    let invoice2 = sent_bill(&admin, "100").await;
    let part2 = admin
        .post(
            "/api/v1/payments",
            json!({"invoice_id": invoice2, "amount": "20", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(part2.status, 201, "{}", part2.json);
    let token2 = link_token(&admin, invoice2).await;
    *paypal.capture_status.lock().unwrap() = "FAILED".to_owned();
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token2}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    let back = app
        .anonymous()
        .get(&format!("/public/bills/{token2}/return?token=ORDER1"))
        .await;
    assert_eq!(back.status, 303, "{}", back.text());
    let location = back
        .headers
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    assert_eq!(
        paypal.capture_calls.load(Ordering::SeqCst),
        1,
        "the PayPal capture was attempted"
    );
    assert!(
        location.ends_with("paid=1"),
        "BUG: a FAILED PayPal capture showed paid: {location}"
    );
    let page = app.anonymous().get(&location).await.text();
    assert!(
        page.contains("Payment received. Thank you!"),
        "BUG: FAILED PayPal capture said payment received: {page}"
    );
    assert_eq!(
        invoice_state(&app, invoice2).await,
        ("partially_paid".to_owned(), 200_000, 1, 0),
        "the 80 was never booked, only the older 20 is on the bill"
    );
}

// ---------------------------------------------------------------------------------------------
// Finding 3: PayPal and Mollie checkouts format the amount with two decimals for every currency.
// JPY must be an integer (docs: Orders v2 amount.value), TND has three decimals.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn finding3_paypal_amount_for_jpy_and_tnd_ignores_the_currency_decimals() {
    let app = app().await;
    let admin = app.admin().await;
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(paypal_stand_in(paypal.clone())).await;
    let gw = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "PayPal Test",
                "provider": "paypal",
                "is_test_mode": true,
                "client_id": "client_example",
                "client_secret": "secret_example",
                "webhook_id": "WH_example"
            }),
        )
        .await;
    assert_eq!(gw.status, 201, "{}", gw.json);

    let jpy = sent_bill_currency(&admin, "1000", "JPY").await;
    let started = admin.post(&format!("{PAY}/{jpy}/pay"), json!({})).await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);

    let tnd = sent_bill_currency(&admin, "10.123", "TND").await;
    let started = admin.post(&format!("{PAY}/{tnd}/pay"), json!({})).await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);

    let bodies = paypal.order_bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    let jpy_value = bodies[0]
        .pointer("/purchase_units/0/amount/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    let tnd_value = bodies[1]
        .pointer("/purchase_units/0/amount/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert_eq!(
        jpy_value, "1000.00",
        "BUG: PayPal is sent 1000.00 for JPY (the documented shape is the integer \"1000\")"
    );
    assert_eq!(
        tnd_value, "10.12",
        "BUG: PayPal is sent 10.12 for a 10.123 TND bill (three decimals lost)"
    );
}

#[tokio::test]
async fn finding3_mollie_amount_for_jpy_is_sent_with_two_decimals() {
    let app = app().await;
    let admin = app.admin().await;
    let mollie = Arc::new(MollieState::default());
    app.stand_in(mollie_stand_in(mollie.clone())).await;
    let gw = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "Mollie Test",
                "provider": "mollie",
                "api_key": "test_mollie_key"
            }),
        )
        .await;
    assert_eq!(gw.status, 201, "{}", gw.json);
    let jpy = sent_bill_currency(&admin, "1000", "JPY").await;
    let started = admin.post(&format!("{PAY}/{jpy}/pay"), json!({})).await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    let amounts = mollie.amounts.lock().unwrap().clone();
    assert_eq!(
        amounts,
        vec!["1000.00".to_owned()],
        "BUG: Mollie is sent 1000.00 for a 1000 JPY bill"
    );
}

// ---------------------------------------------------------------------------------------------
// Finding 5: PayPal capture call times out after PayPal took the money; the gateway was saved
// without a webhook id (the form does not require it), so the later webhook is refused and the
// captured money is never booked.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn finding5_captured_paypal_money_is_lost_when_capture_times_out_and_webhook_id_is_blank() {
    let app = app().await;
    let admin = app.admin().await;
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(paypal_stand_in(paypal.clone())).await;
    let gw = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "PayPal Test",
                "provider": "paypal",
                "is_test_mode": true,
                "client_id": "client_example",
                "client_secret": "secret_example"
            }),
        )
        .await;
    assert_eq!(gw.status, 201, "{}", gw.json);

    let invoice = sent_bill(&admin, "100").await;
    let token = link_token(&admin, invoice).await;
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);

    // PayPal captures (money taken), but its answer to us fails.
    paypal.fail_first_capture.store(true, Ordering::SeqCst);
    let back = app
        .anonymous()
        .get(&format!("/public/bills/{token}/return?token=ORDER1"))
        .await;
    assert_eq!(back.status, 303, "{}", back.text());
    assert_eq!(
        paypal.capture_calls.load(Ordering::SeqCst),
        1,
        "capture was called"
    );
    assert!(
        paypal.captured.load(Ordering::SeqCst),
        "PayPal took the money"
    );

    // The payer tries again: PayPal says already captured; still not booked.
    let back2 = app
        .anonymous()
        .get(&format!("/public/bills/{token}/return?token=ORDER1"))
        .await;
    assert_eq!(back2.status, 303, "{}", back2.text());
    assert_eq!(
        paypal.capture_calls.load(Ordering::SeqCst),
        2,
        "capture was retried"
    );

    // PayPal sends PAYMENT.CAPTURE.COMPLETED; the gateway has no webhook id, so it is refused.
    let event = json!({
        "id": "WH-CAP-FAIL",
        "event_type": "PAYMENT.CAPTURE.COMPLETED",
        "resource": {
            "id": "CAP_ORDER1",
            "custom_id": invoice.to_string(),
            "amount": {"currency_code": "EUR", "value": "100.00"}
        }
    });
    let hook = paypal_webhook(&app, &event).await;
    assert_eq!(hook.status, 400, "{}", hook.json);
    assert_eq!(
        hook.json["error"], "PayPal webhook not configured",
        "{}",
        hook.json
    );
    assert_eq!(
        invoice_state(&app, invoice).await,
        ("unpaid".to_owned(), 0, 0, 0),
        "BUG: captured money at PayPal is never booked on the bill"
    );
}
