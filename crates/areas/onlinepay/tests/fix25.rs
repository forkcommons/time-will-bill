//! fix25: online payment made safe and simple (review rev15 of fix23, rules A to E).
//!
//! - A new checkout replaces the older open one, closing it at the gateway first; a checkout
//!   request that died half way blocks for at most two minutes.
//! - Money the gateway confirms is always booked, also when it is more than the open amount.
//! - A bill never shows a negative amount to pay; the excess is shown as paid more than the bill.
//! - A PayPal capture is booked only when its status is COMPLETED; the page says it is waiting.
//! - "Payment received" is shown only when the bill shows the payment.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use twb_core::axum::body::Bytes;
use twb_core::axum::extract::Path as AxumPath;
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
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

async fn sent_bill(who: &Client, total: &str) -> i64 {
    let reply = who
        .post(
            PAY,
            json!({
                "client_id": 1,
                "tax_rate": "0",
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

async fn paypal_gateway(admin: &Client) -> i64 {
    let reply = admin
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
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["gateway"]["id"].as_i64().expect("gateway id")
}

async fn mollie_gateway(admin: &Client) -> i64 {
    let reply = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "Mollie Test",
                "provider": "mollie",
                "api_key": "test_mollie_key"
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
            twb_core::axum::http::Method::POST,
            "/api/v1/payment-gateways/stripe/webhook",
            "application/json",
            body,
        )
        .await
}

fn stripe_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": {
                "type": "invalid_request_error",
                "code": "parameter_invalid",
                "message": message
            }
        })),
    )
        .into_response()
}

fn parse_form(body: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (key, value) in url::form_urlencoded::parse(body.as_bytes()) {
        out.insert(key.into_owned(), value.into_owned());
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Stand-in Stripe: Checkout Session create and expire (docs read 2026-12-27).
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct StripeState {
    created: AtomicUsize,
    expired: Mutex<Vec<String>>,
    status: Mutex<HashMap<String, String>>,
    forms: Mutex<Vec<HashMap<String, String>>>,
}

fn stripe_stand_in(state: Arc<StripeState>) -> Router {
    Router::new()
        .route(
            "/v1/checkout/sessions",
            post({
                let state = state.clone();
                move |headers: HeaderMap, body: String| {
                    let state = state.clone();
                    async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        if !auth.starts_with("Basic ") || headers.get("stripe-version").is_none() {
                            return stripe_error(
                                StatusCode::UNAUTHORIZED,
                                "Missing authentication or API version.",
                            );
                        }
                        let form = parse_form(&body);
                        let Some(unit) = form
                            .get("line_items[0][price_data][unit_amount]")
                            .and_then(|v| v.parse::<i64>().ok())
                        else {
                            return stripe_error(
                                StatusCode::BAD_REQUEST,
                                "Missing required param: unit_amount.",
                            );
                        };
                        if unit <= 0 {
                            return stripe_error(
                                StatusCode::BAD_REQUEST,
                                "unit_amount must be positive.",
                            );
                        }
                        let n = state.created.fetch_add(1, Ordering::SeqCst) + 1;
                        let id = format!("cs_test_{n}");
                        state
                            .status
                            .lock()
                            .unwrap()
                            .insert(id.clone(), "open".to_owned());
                        state.forms.lock().unwrap().push(form.clone());
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": id,
                                "object": "checkout.session",
                                "url": format!("https://checkout.stripe.com/c/pay/{id}"),
                                "amount_total": unit,
                                "currency": form.get("line_items[0][price_data][currency]").cloned().unwrap_or_default(),
                                "metadata": {"invoice_id": form.get("metadata[invoice_id]").cloned().unwrap_or_default()},
                                "payment_intent": null,
                                "status": "open"
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/v1/checkout/sessions/{id}/expire",
            post({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap, _body: Bytes| {
                    let state = state.clone();
                    async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        if !auth.starts_with("Basic ") || headers.get("stripe-version").is_none() {
                            return stripe_error(
                                StatusCode::UNAUTHORIZED,
                                "Missing authentication or API version.",
                            );
                        }
                        let mut guard = state.status.lock().unwrap();
                        match guard.get(&id).map(String::as_str) {
                            Some("open") => {
                                guard.insert(id.clone(), "expired".to_owned());
                                state.expired.lock().unwrap().push(id.clone());
                                (
                                    StatusCode::OK,
                                    Json(json!({
                                        "id": id,
                                        "object": "checkout.session",
                                        "status": "expired",
                                        "url": null
                                    })),
                                )
                                    .into_response()
                            }
                            Some(_) => stripe_error(
                                StatusCode::BAD_REQUEST,
                                "You can only expire a Checkout Session that is open.",
                            ),
                            None => stripe_error(StatusCode::NOT_FOUND, "No such checkout.session"),
                        }
                    }
                }
            }),
        )
        .route(
            "/v1/checkout/sessions/{id}",
            get({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap| {
                    let state = state.clone();
                    async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        if !auth.starts_with("Basic ") || headers.get("stripe-version").is_none() {
                            return stripe_error(
                                StatusCode::UNAUTHORIZED,
                                "Missing authentication or API version.",
                            );
                        }
                        let status = state.status.lock().unwrap().get(&id).cloned();
                        match status {
                            Some(status) => (
                                StatusCode::OK,
                                Json(json!({
                                    "id": id,
                                    "object": "checkout.session",
                                    "status": status,
                                    "url": if status == "open" { json!(format!("https://checkout.stripe.com/c/pay/{id}")) } else { Value::Null }
                                })),
                            )
                                .into_response(),
                            None => stripe_error(StatusCode::NOT_FOUND, "No such checkout.session"),
                        }
                    }
                }
            }),
        )
}

// ---------------------------------------------------------------------------------------------
// Stand-in PayPal: token, create order, show order, capture (with a chosen status), verify
// webhook.
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct PaypalState {
    orders: Mutex<HashMap<String, (String, String, String)>>, // order -> (invoice, value, currency)
    created: AtomicUsize,
    captures: AtomicUsize,
    capture_status: Mutex<String>,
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
                        state.captures.fetch_add(1, Ordering::SeqCst);
                        let capture_status = state.capture_status.lock().unwrap().clone();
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
        .route(
            "/v1/notifications/verify-webhook-signature",
            post(|| async { Json(json!({"verification_status": "SUCCESS"})) }),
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
            twb_core::axum::http::Method::POST,
            "/api/v1/payment-gateways/paypal/webhook",
            "application/json",
            event.to_string().into_bytes(),
        )
        .await
}

async fn invoice_state(app: &TestApp, invoice: i64) -> (String, i64, i64) {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT coalesce(payment_status, ''), coalesce(amount_paid, 0),
                    (SELECT count(*) FROM payments WHERE invoice_id = ?1 AND coalesce(status, 'completed') = 'completed')
             FROM invoices WHERE id = ?1",
            [invoice],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )?)
    })
    .await
}

fn money_json(value: &Value) -> f64 {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(f64::NAN)
}

// ---------------------------------------------------------------------------------------------
// Finding 1 / rule A: a crashed starting checkout blocks for at most two minutes.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_crashed_starting_checkout_does_not_block_payers_for_more_than_two_minutes() {
    let app = app().await;
    let admin = app.admin().await;
    let stripe = Arc::new(StripeState::default());
    app.stand_in(stripe_stand_in(stripe.clone())).await;
    let gateway_id = stripe_gateway(&admin).await;
    let invoice = sent_bill(&admin, "100").await;
    let token = link_token(&admin, invoice).await;

    // The request died after it reserved the slot and before the gateway answered: the old row
    // carries the old 24 h expiry.
    let token_in_db = token.clone();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO onlinepay_checkout_sessions (invoice_id, gateway_id, provider, amount, currency,
               success_url, cancel_url, status, created_at, updated_at, expires_at)
             VALUES (?1, ?2, 'stripe', 1000000, 'EUR', ?3, ?4, 'starting', ?5, ?5, ?6)",
            twb_core::rusqlite::params![
                invoice,
                gateway_id,
                format!("https://office.example.test/public/bills/{token_in_db}/return"),
                format!("https://office.example.test/public/bills/{token_in_db}"),
                now,
                now.add_seconds(24 * 3600)
            ],
        )?;
        Ok(())
    })
    .await;

    // At two minutes and one second the next payer is not blocked.
    app.set_now("2026-03-04T10:02:01Z");
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    assert_eq!(
        stripe.created.load(Ordering::SeqCst),
        1,
        "a died request blocked the next payer"
    );
}

// ---------------------------------------------------------------------------------------------
// Finding 2 / rule A: a new checkout replaces the older one; the old Stripe session is expired
// before the new one, the same provider reuses the open one from every entry point, and PayPal
// captures only the current order.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_new_checkout_replaces_the_older_open_one_and_only_the_current_paypal_order_is_captured()
{
    let app = app().await;
    let admin = app.admin().await;
    let stripe = Arc::new(StripeState::default());
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(stripe_stand_in(stripe.clone()).merge(paypal_stand_in(paypal.clone())))
        .await;
    stripe_gateway(&admin).await;
    paypal_gateway(&admin).await;
    let invoice = sent_bill(&admin, "100").await;
    let token = link_token(&admin, invoice).await;

    // An anonymous holder of the link opens Stripe.
    let first = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["success"], true, "{}", first.json);
    assert_eq!(
        first.json["url"],
        "https://checkout.stripe.com/c/pay/cs_test_1"
    );

    // The same provider for the same bill from the office reuses that checkout, also with other
    // success and cancel addresses.
    let staff = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(staff.status, 200, "{}", staff.json);
    assert_eq!(staff.json["success"], true, "{}", staff.json);
    assert_eq!(staff.json["url"], first.json["url"], "{}", staff.json);
    assert_eq!(stripe.created.load(Ordering::SeqCst), 1);

    // The payer goes back and picks PayPal: the old Stripe session is expired at Stripe first.
    let second = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["success"], true, "{}", second.json);
    assert_eq!(
        second.json["url"],
        "https://www.sandbox.paypal.com/checkoutnow?token=ORDER1"
    );
    assert_eq!(
        stripe.expired.lock().unwrap().as_slice(),
        &["cs_test_1".to_owned()],
        "the older Stripe session was not expired at the gateway first"
    );
    let status: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT status FROM onlinepay_checkout_sessions WHERE session_id = 'cs_test_1'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(status, "expired");

    // The office pays too: a new Stripe checkout replaces the PayPal order (no cancel call at
    // PayPal; its return simply is not captured any more).
    let staff_again = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(staff_again.status, 200, "{}", staff_again.json);
    assert_eq!(staff_again.json["success"], true, "{}", staff_again.json);
    assert_eq!(stripe.created.load(Ordering::SeqCst), 2);

    // The old PayPal order comes back: it is not the current order, so nothing is captured.
    let back = app
        .anonymous()
        .get(&format!("/public/bills/{token}/return?token=ORDER1"))
        .await;
    assert_eq!(back.status, 303, "{}", back.text());
    assert_eq!(
        paypal.captures.load(Ordering::SeqCst),
        0,
        "an old PayPal order was captured"
    );
    assert_eq!(
        invoice_state(&app, invoice).await,
        ("unpaid".to_owned(), 0, 0)
    );
}

// ---------------------------------------------------------------------------------------------
// Finding 3 / rules B and C: an amount change replaces the checkout; a stale payment is booked
// in full as overpaid and the screens never show a negative amount to pay.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn an_amount_change_replaces_the_checkout_and_a_stale_payment_is_booked_as_overpaid() {
    let app = app().await;
    let admin = app.admin().await;
    let stripe = Arc::new(StripeState::default());
    app.stand_in(stripe_stand_in(stripe.clone())).await;
    stripe_gateway(&admin).await;
    let invoice = sent_bill(&admin, "100").await;
    let token = link_token(&admin, invoice).await;

    let first = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(first.json["success"], true, "{}", first.json);

    // A part payment of 20 lowers the open amount to 80.
    let paid = admin
        .post(
            "/api/v1/payments",
            json!({
                "invoice_id": invoice,
                "amount": "20",
                "payment_date": "2026-03-04"
            }),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);

    let second = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["success"], true, "{}", second.json);
    assert_eq!(
        second.json["url"],
        "https://checkout.stripe.com/c/pay/cs_test_2"
    );
    assert_eq!(
        stripe.expired.lock().unwrap().as_slice(),
        &["cs_test_1".to_owned()],
        "the checkout above the open amount was not expired first"
    );
    let forms = stripe.forms.lock().unwrap().clone();
    assert_eq!(
        forms[1]["line_items[0][price_data][unit_amount]"], "8000",
        "the new checkout must be for the open amount"
    );

    // The payer pays the stale 100 checkout: the gateway confirmed it, so it is booked in full.
    let now = app.read(|r| Ok(r.now().unix())).await;
    let stale = json!({
        "id": "evt_stale",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_test_1",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_stale",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let reply = stripe_event(&app, &stale, "whsec_example", now).await;
    assert_eq!(reply.status, 200, "{}", reply.json);

    let (payment_status, paid_raw, payments) = invoice_state(&app, invoice).await;
    assert_eq!(payment_status, "overpaid");
    assert_eq!(paid_raw, 1_200_000, "20 + 100");
    assert_eq!(payments, 2);

    let bill = admin.get(&format!("{PAY}/{invoice}")).await;
    assert_eq!(bill.status, 200, "{}", bill.json);
    let detail = &bill.json["invoice"];
    assert_eq!(money_json(&detail["outstanding"]), 0.0, "{}", detail);
    assert_eq!(detail["overpaid_amount"], 20, "{}", detail);
    assert_eq!(detail["amount_paid"], 120, "{}", detail);

    let list = admin.get(PAY).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(money_json(&list.json["items"][0]["outstanding"]), 0.0);
    assert_eq!(list.json["items"][0]["overpaid_amount"], 20);
    let sum = &list.json["summary"][0];
    assert_eq!(money_json(&sum["outstanding_amount"]), 0.0, "{}", sum);
    assert_eq!(sum["overpaid_amount"], 20, "{}", sum);

    let public = app
        .anonymous()
        .get(&format!("/api/v1/public/bills/{token}"))
        .await;
    assert_eq!(public.status, 200, "{}", public.json);
    assert_eq!(money_json(&public.json["invoice"]["outstanding"]), 0.0);
    assert_eq!(public.json["invoice"]["overpaid_amount"], 20);

    let page = app.anonymous().get(&format!("/public/bills/{token}")).await;
    let html = page.text();
    assert!(html.contains("To pay: 0.00 EUR"), "{html}");
    assert!(!html.contains("To pay: -"), "{html}");
    assert!(
        html.contains("Paid more than the bill: 20.00 EUR"),
        "{html}"
    );
}

#[tokio::test]
async fn money_the_gateway_confirms_is_booked_even_without_a_prior_paid_checkout() {
    let app = app().await;
    let admin = app.admin().await;
    stripe_gateway(&admin).await;
    let invoice = sent_bill(&admin, "50").await;
    let now = app.read(|r| Ok(r.now().unix())).await;
    let event = json!({
        "id": "evt_no_checkout",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_never_made",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_no_checkout",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(
        reply.status, 200,
        "confirmed money must never be refused: {}",
        reply.json
    );
    let (status, paid, payments) = invoice_state(&app, invoice).await;
    assert_eq!(status, "overpaid");
    assert_eq!(paid, 1_000_000, "the full 100 is kept");
    assert_eq!(payments, 1);
    let bill = admin.get(&format!("{PAY}/{invoice}")).await;
    assert_eq!(money_json(&bill.json["invoice"]["outstanding"]), 0.0);
    assert_eq!(bill.json["invoice"]["overpaid_amount"], 50);
}

// ---------------------------------------------------------------------------------------------
// Finding 4 / rules D and E: capture status decides; pending waits for the webhook; the page
// says it is waiting.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_paypal_capture_that_is_pending_declined_or_failed_is_not_booked() {
    let app = app().await;
    let admin = app.admin().await;
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(paypal_stand_in(paypal.clone())).await;
    paypal_gateway(&admin).await;

    let mut orders = 0;
    for status in ["PENDING", "DECLINED", "FAILED"] {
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
        orders += 1;
        let order = format!("ORDER{orders}");
        *paypal.capture_status.lock().unwrap() = status.to_owned();

        let back = app
            .anonymous()
            .get(&format!("/public/bills/{token}/return?token={order}"))
            .await;
        assert_eq!(back.status, 303, "{}", back.text());
        let location = back
            .headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        assert!(
            !location.ends_with("paid=1"),
            "a {status} capture must not say paid: {location}"
        );
        let state = invoice_state(&app, invoice).await;
        assert_eq!(
            state,
            ("unpaid".to_owned(), 0, 0),
            "a {status} capture was booked"
        );
        let page = app.anonymous().get(&location).await;
        let html = page.text();
        assert!(
            html.contains("We are waiting for the payment service"),
            "the page must say it is waiting: {html}"
        );
        assert!(
            !html.contains("Payment received"),
            "the page said payment received before the bill showed it: {html}"
        );

        if status == "PENDING" {
            // The later signed webhook books the capture that is now completed.
            let event = json!({
                "id": format!("WH-PENDING-{orders}"),
                "event_type": "PAYMENT.CAPTURE.COMPLETED",
                "resource": {
                    "id": format!("CAP_{order}"),
                    "custom_id": invoice.to_string(),
                    "amount": {"currency_code": "EUR", "value": "100.00"}
                }
            });
            let confirmed = paypal_webhook(&app, &event).await;
            assert_eq!(confirmed.status, 200, "{}", confirmed.json);
            let state = invoice_state(&app, invoice).await;
            assert_eq!(state, ("fully_paid".to_owned(), 1_000_000, 1));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Finding 5 / rules B and C: after the open checkout expires, the next checkout expires the old
// one at the gateway first; if the old one is paid too, both are booked and shown as overpaid.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn after_expiry_the_old_checkout_is_expired_and_both_payments_are_booked_as_overpaid() {
    let app = app().await;
    let admin = app.admin().await;
    let stripe = Arc::new(StripeState::default());
    app.stand_in(stripe_stand_in(stripe.clone())).await;
    stripe_gateway(&admin).await;
    let invoice = sent_bill(&admin, "100").await;
    let token = link_token(&admin, invoice).await;

    let first = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(first.json["success"], true, "{}", first.json);
    assert_eq!(
        first.json["url"],
        "https://checkout.stripe.com/c/pay/cs_test_1"
    );

    // A day later the open checkout expires. The next checkout expires it at Stripe first.
    app.set_now("2026-03-05T10:00:01Z");
    let second = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["success"], true, "{}", second.json);
    assert_eq!(
        second.json["url"],
        "https://checkout.stripe.com/c/pay/cs_test_2"
    );
    assert_eq!(
        stripe.expired.lock().unwrap().as_slice(),
        &["cs_test_1".to_owned()],
        "the expired checkout was not closed at the gateway before the new one"
    );

    // Both sessions are confirmed by signed webhooks (the old one was paid just in time).
    let now = app.read(|r| Ok(r.now().unix())).await;
    for (event_id, intent) in [("evt_old", "pi_old"), ("evt_new", "pi_new")] {
        let event = json!({
            "id": event_id,
            "type": "checkout.session.completed",
            "data": {"object": {
                "id": "cs_test_1",
                "amount_total": 10000,
                "currency": "eur",
                "payment_intent": intent,
                "metadata": {"invoice_id": invoice.to_string()}
            }}
        });
        let reply = stripe_event(&app, &event, "whsec_example", now).await;
        assert_eq!(reply.status, 200, "{}", reply.json);
    }
    let (status, paid, payments) = invoice_state(&app, invoice).await;
    assert_eq!(status, "overpaid");
    assert_eq!(paid, 2_000_000);
    assert_eq!(payments, 2);

    let detail = admin.get(&format!("{PAY}/{invoice}")).await;
    assert_eq!(money_json(&detail.json["invoice"]["outstanding"]), 0.0);
    assert_eq!(detail.json["invoice"]["overpaid_amount"], 100);
    let list = admin.get(PAY).await;
    assert_eq!(
        money_json(&list.json["summary"][0]["outstanding_amount"]),
        0.0
    );
    assert_eq!(list.json["summary"][0]["overpaid_amount"], 100);
    let page = app.anonymous().get(&format!("/public/bills/{token}")).await;
    assert!(page.text().contains("Paid more than the bill: 100.00 EUR"));
}

// ---------------------------------------------------------------------------------------------
// Finding 9 / rule E: the return page shows "Payment received" only when the bill shows it.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_return_page_says_payment_received_only_when_the_bill_shows_the_payment() {
    let app = app().await;
    let admin = app.admin().await;
    stripe_gateway(&admin).await;
    let invoice = sent_bill(&admin, "100").await;
    let token = link_token(&admin, invoice).await;

    // The Stripe success address has no order token: nothing is confirmed yet.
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
    let page = app.anonymous().get(&location).await;
    let html = page.text();
    assert!(
        html.contains("We are waiting for the payment service"),
        "{html}"
    );
    assert!(!html.contains("Payment received"), "{html}");
    assert_eq!(
        invoice_state(&app, invoice).await,
        ("unpaid".to_owned(), 0, 0)
    );

    // Typing the paid flag on an unpaid bill does not change the notice.
    let typed = app
        .anonymous()
        .get(&format!("/public/bills/{token}?paid=1"))
        .await;
    let html = typed.text();
    assert!(
        html.contains("We are waiting for the payment service"),
        "{html}"
    );
    assert!(!html.contains("Payment received"), "{html}");

    // The signed webhook confirms the payment; now the bill shows it and the page says so.
    let now = app.read(|r| Ok(r.now().unix())).await;
    let event = json!({
        "id": "evt_return_1",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_test_1",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_return_1",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let confirmed = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.json);
    let paid = app
        .anonymous()
        .get(&format!("/public/bills/{token}?paid=1"))
        .await;
    let html = paid.text();
    assert!(html.contains("Payment received. Thank you!"), "{html}");
    assert!(
        !html.contains("We are waiting for the payment service"),
        "{html}"
    );
}

// ---------------------------------------------------------------------------------------------
// Rule A for Mollie: DELETE /v2/payments/{id} cancels the older open payment before a new one.
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct MollieState {
    created: AtomicUsize,
    cancelled: Mutex<Vec<String>>,
    amounts: Mutex<Vec<String>>,
}

fn mollie_stand_in(state: Arc<MollieState>) -> Router {
    Router::new()
        .route(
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
                        let n = state.created.fetch_add(1, Ordering::SeqCst) + 1;
                        state.amounts.lock().unwrap().push(value);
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
        .route(
            "/v2/payments/{id}",
            twb_core::axum::routing::delete({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap| {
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
                        let open = {
                            let mut guard = state.cancelled.lock().unwrap();
                            let id = id.clone();
                            if guard.contains(&id) {
                                false
                            } else {
                                guard.push(id.clone());
                                true
                            }
                        };
                        if open {
                            (
                                StatusCode::OK,
                                Json(json!({
                                    "id": id,
                                    "resource": "payment",
                                    "status": "canceled"
                                })),
                            )
                                .into_response()
                        } else {
                            (
                                StatusCode::UNPROCESSABLE_ENTITY,
                                Json(json!({"status": 422, "title": "Unprocessable Entity"})),
                            )
                                .into_response()
                        }
                    }
                }
            }),
        )
}

#[tokio::test]
async fn a_new_mollie_checkout_cancels_the_older_open_payment_first() {
    let app = app().await;
    let admin = app.admin().await;
    let mollie = Arc::new(MollieState::default());
    app.stand_in(mollie_stand_in(mollie.clone())).await;
    mollie_gateway(&admin).await;
    let invoice = sent_bill(&admin, "100").await;
    let token = link_token(&admin, invoice).await;

    let first = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "mollie"}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["success"], true, "{}", first.json);
    assert_eq!(
        first.json["url"],
        "https://www.mollie.com/checkout/tr_test_1"
    );

    let paid = admin
        .post(
            "/api/v1/payments",
            json!({"invoice_id": invoice, "amount": "20", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);

    let second = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "mollie"}),
        )
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["success"], true, "{}", second.json);
    assert_eq!(
        second.json["url"],
        "https://www.mollie.com/checkout/tr_test_2"
    );
    assert_eq!(
        mollie.cancelled.lock().unwrap().as_slice(),
        &["tr_test_1".to_owned()],
        "the older Mollie payment was not canceled at the gateway first"
    );
    assert_eq!(
        mollie.amounts.lock().unwrap().as_slice(),
        &["100.00".to_owned(), "80.00".to_owned()]
    );
}
