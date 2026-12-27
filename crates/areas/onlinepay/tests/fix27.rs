//! fix27: the five points of review rev17 of fix25.
//!
//! 1. Money the gateway confirms for a cancelled or written-off bill is booked as a payment,
//!    the bill keeps its status, the office sees "Money received on a cancelled bill" with an
//!    activity entry and the usual notice, and nothing to pay stays 0.
//! 2. PayPal and Mollie amounts follow the currency decimals (JPY 0) and refuse a three-decimal
//!    currency before anything is charged.
//! 3. "Payment received" only when a payment of this checkout is booked, not an older one.
//! 5. PayPal money is never left unbooked ("already captured" is read and booked); a gateway
//!    without webhook_id says so clearly and cannot be switched on.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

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

async fn sent_bill(who: &Client, total: &str, currency: Option<&str>) -> i64 {
    let mut body = json!({
        "client_id": 1,
        "tax_rate": "0",
        "lines": [{ "description": "Work", "quantity": "1", "unit_price": total }]
    });
    if let Some(currency) = currency {
        body["currency_code"] = json!(currency);
    }
    let reply = who.post(PAY, body).await;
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

#[derive(Default)]
struct StripeState {
    created: AtomicUsize,
    forms: Mutex<Vec<HashMap<String, String>>>,
}

fn stripe_stand_in(state: Arc<StripeState>) -> Router {
    Router::new().route(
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
                    let n = state.created.fetch_add(1, Ordering::SeqCst) + 1;
                    let id = format!("cs_test_{n}");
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
        "/v1/refunds",
        post(|| async {
            (
                StatusCode::OK,
                Json(json!({"id": "re_test_1", "object": "refund", "status": "succeeded"})),
            )
        }),
    )
}

// ---------------------------------------------------------------------------------------------
// Point 1: money confirmed for a cancelled or written-off bill is booked and shown to the office.
// ---------------------------------------------------------------------------------------------

async fn assert_closed_bill_payment(app: &TestApp, admin: &Client, invoice: i64, status: &str) {
    let detail = admin.get(&format!("{PAY}/{invoice}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["invoice"]["status"], status, "{}", detail.json);
    assert_eq!(
        detail.json["invoice"]["amount_paid"], 100,
        "{}",
        detail.json
    );
    assert_eq!(detail.json["invoice"]["outstanding"], 0, "{}", detail.json);
    assert_eq!(
        detail.json["invoice"]["overpaid_amount"], 0,
        "{}",
        detail.json
    );

    let payment = admin.get("/api/v1/payments").await;
    assert_eq!(payment.status, 200, "{}", payment.json);
    let found = payment.json["items"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .find(|row| row["invoice_id"] == json!(invoice))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(found["amount"], 100, "{found}");
    assert_eq!(
        found["notes"], "Money received on a cancelled bill",
        "{found}"
    );
    assert_eq!(found["status"], "completed", "{found}");

    // The activity log has the entry and the usual payment.created event was written.
    let logs: Vec<(String, Option<String>, Option<String>)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT action, entity_type, change_description FROM audit_logs
                 WHERE entity_type = 'payment' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert!(
        logs.iter()
            .any(|(action, entity, description)| action == "created"
                && entity.as_deref() == Some("payment")
                && description.as_deref() == Some("Money received on a cancelled bill")),
        "{logs:?}"
    );
    let events = app.events().await;
    assert!(
        events.iter().any(|(name, payload)| {
            name == "payment.created" && payload["invoice_id"] == json!(invoice)
        }),
        "{events:?}"
    );
    assert!(
        !events.iter().any(
            |(name, payload)| name == "invoice.paid" && payload["invoice_id"] == json!(invoice)
        ),
        "a cancelled or written-off bill must not become paid: {events:?}"
    );
}

#[tokio::test]
async fn money_confirmed_for_a_cancelled_or_written_off_bill_is_booked_and_keeps_the_status() {
    let app = app().await;
    let admin = app.admin().await;
    stripe_gateway(&admin).await;
    let now = app.read(|r| Ok(r.now().unix())).await;

    for (kind, status) in [("cancelled", "cancelled"), ("written_off", "written_off")] {
        let invoice = sent_bill(&admin, "100", None).await;
        if status == "cancelled" {
            let cancel = admin
                .post(
                    &format!("{PAY}/{invoice}/status"),
                    json!({ "new_status": "cancelled", "cancel_reason": "test" }),
                )
                .await;
            assert_eq!(cancel.status, 200, "{}", cancel.json);
        } else {
            app.write(move |tx| {
                tx.execute(
                    "UPDATE invoices SET status = 'written_off' WHERE id = ?1",
                    [invoice],
                )?;
                Ok(())
            })
            .await;
        }
        let event = json!({
            "id": format!("evt_closed_{kind}"),
            "type": "checkout.session.completed",
            "data": {"object": {
                "id": format!("cs_closed_{kind}"),
                "amount_total": 10000,
                "currency": "eur",
                "payment_intent": format!("pi_closed_{kind}"),
                "metadata": {"invoice_id": invoice.to_string()}
            }}
        });
        let reply = stripe_event(&app, &event, "whsec_example", now).await;
        assert_eq!(reply.status, 200, "{}: {}", kind, reply.json);
        assert_closed_bill_payment(&app, &admin, invoice, status).await;
    }
}

// ---------------------------------------------------------------------------------------------
// Point 2: currency decimals for PayPal and Mollie (charge and refund).
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct PaypalState {
    orders: Mutex<HashMap<String, (String, String, String)>>,
    created: AtomicUsize,
    seen: Mutex<Vec<Value>>,
    capture_status: Mutex<String>,
    /// When set, the capture call answers this way instead of succeeding.
    capture_fail: Mutex<Option<(u16, String)>>,
    /// When set, a re-read after a failed capture returns this as a completed capture.
    already_captured: Mutex<Option<(String, String)>>,
    /// True once a capture call was tried (the money was taken even if our reply was cut off).
    capture_tried: std::sync::atomic::AtomicBool,
}

fn paypal_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({"name": "UNPROCESSABLE_ENTITY", "message": message})),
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
                        state.seen.lock().unwrap().push(payload.clone());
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
                        let Some((invoice, value, currency)) = found else {
                            return paypal_error(StatusCode::NOT_FOUND, "Order not found.");
                        };
                        let tried = state.capture_tried.load(Ordering::SeqCst);
                        let already = state.already_captured.lock().unwrap().clone();
                        if tried && let Some((capture_id, status)) = already {
                            return (
                                StatusCode::OK,
                                Json(json!({
                                    "id": id,
                                    "status": "COMPLETED",
                                    "purchase_units": [{
                                        "reference_id": invoice.clone(),
                                        "custom_id": invoice.clone(),
                                        "amount": {"currency_code": currency, "value": value},
                                        "payments": {"captures": [{
                                            "id": capture_id,
                                            "status": status,
                                            "custom_id": invoice,
                                            "amount": {"currency_code": currency, "value": value}
                                        }]}
                                    }]
                                })),
                            )
                                .into_response();
                        }
                        (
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
                            .into_response()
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
                        state.seen.lock().unwrap().push(json!({"path": "capture"}));
                        state.capture_tried.store(true, Ordering::SeqCst);
                        if let Some((code, message)) = state.capture_fail.lock().unwrap().clone() {
                            let status =
                                StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
                            if message == "not json" {
                                return (status, message).into_response();
                            }
                            return paypal_error(status, &message);
                        }
                        let capture_status = state.capture_status.lock().unwrap().clone();
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": id,
                                "status": "COMPLETED",
                                "purchase_units": [{
                                    "reference_id": invoice.clone(),
                                    "custom_id": invoice.clone(),
                                    "amount": {"currency_code": currency, "value": value},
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
            "/v2/payments/captures/{id}/refund",
            post({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap, body: String| {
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
                        state.seen.lock().unwrap().push(json!({
                            "path": format!("/v2/payments/captures/{id}/refund"),
                            "body": payload.clone()
                        }));
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "REF_PAYPAL_1",
                                "status": "COMPLETED",
                                "amount": payload["amount"].clone()
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
}

#[derive(Default)]
struct MollieState {
    seen: Mutex<Vec<Value>>,
}

fn mollie_error(status: StatusCode, title: &str) -> Response {
    (
        status,
        Json(json!({"status": status.as_u16(), "title": title})),
    )
        .into_response()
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
                            return mollie_error(StatusCode::UNAUTHORIZED, "Invalid API key.");
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return mollie_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        };
                        state.seen.lock().unwrap().push(payload.clone());
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "tr_test1",
                                "resource": "payment",
                                "status": "open",
                                "amount": payload["amount"].clone(),
                                "metadata": payload["metadata"].clone(),
                                "_links": {
                                    "checkout": {"href": "https://www.mollie.com/checkout/tr_test1"}
                                }
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/v2/payments/{id}/refunds",
            post({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap, body: String| {
                    let state = state.clone();
                    async move {
                        if headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            != "Bearer test_mollie_key"
                        {
                            return mollie_error(StatusCode::UNAUTHORIZED, "Invalid API key.");
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return mollie_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        };
                        state.seen.lock().unwrap().push(json!({
                            "path": format!("/v2/payments/{id}/refunds"),
                            "body": payload.clone()
                        }));
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "re_test1",
                                "status": "queued",
                                "amount": payload["amount"].clone()
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
}

#[tokio::test]
async fn paypal_and_mollie_amounts_follow_the_currency_decimals_and_refuse_three_decimal_currencies()
 {
    let app = app().await;
    let admin = app.admin().await;
    let paypal = Arc::new(PaypalState::default());
    let mollie = Arc::new(MollieState::default());
    app.stand_in(paypal_stand_in(paypal.clone()).merge(mollie_stand_in(mollie.clone())))
        .await;
    paypal_gateway(&admin).await;
    mollie_gateway(&admin).await;

    // JPY: zero decimals in both order/payment create and refund.
    let jpy = sent_bill(&admin, "1000", Some("JPY")).await;
    let token = link_token(&admin, jpy).await;
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    let paypal_seen = paypal.seen.lock().unwrap().clone();
    assert_eq!(
        paypal_seen[0]["purchase_units"][0]["amount"]["value"], "1000",
        "{paypal_seen:?}"
    );

    let jpy_mollie = sent_bill(&admin, "1000", Some("JPY")).await;
    let token = link_token(&admin, jpy_mollie).await;
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "mollie"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    let mollie_seen = mollie.seen.lock().unwrap().clone();
    assert_eq!(mollie_seen[0]["amount"]["value"], "1000", "{mollie_seen:?}");

    // Refunds use the same currency decimals.
    let (_, paypal_config) = app
        .read(|r| twb_payments::gateway::active_gateway_with_config(r, "paypal"))
        .await
        .expect("paypal gateway");
    let refund = twb_onlinepay::paypal::refund(
        &app.app,
        &paypal_config,
        true,
        "CAP1",
        twb_core::Dec4::parse("1000").unwrap(),
        "JPY",
        None,
    )
    .await
    .expect("paypal refund");
    assert!(refund.success, "{:?}", refund.message);
    {
        let seen = paypal.seen.lock().unwrap().clone();
        let call = seen
            .iter()
            .find(|r| r["path"] == "/v2/payments/captures/CAP1/refund")
            .expect("refund call");
        assert_eq!(call["body"]["amount"]["value"], "1000");
    }
    let (_, mollie_config) = app
        .read(|r| twb_payments::gateway::active_gateway_with_config(r, "mollie"))
        .await
        .expect("mollie gateway");
    let refund = twb_onlinepay::mollie::refund(
        &app.app,
        &mollie_config,
        "tr_test1",
        twb_core::Dec4::parse("1000").unwrap(),
        "JPY",
        None,
    )
    .await
    .expect("mollie refund");
    assert!(refund.success, "{:?}", refund.message);
    {
        let seen = mollie.seen.lock().unwrap().clone();
        let call = seen
            .iter()
            .find(|r| r["path"] == "/v2/payments/tr_test1/refunds")
            .expect("refund call");
        assert_eq!(call["body"]["amount"]["value"], "1000");
    }

    // TND has three decimals: refused with a plain message before anything is charged.
    let tnd = sent_bill(&admin, "10.123", Some("TND")).await;
    let token = link_token(&admin, tnd).await;
    let before = paypal.created.load(Ordering::SeqCst);
    let refused = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(refused.status, 200, "{}", refused.json);
    assert_eq!(refused.json["success"], false, "{}", refused.json);
    let message = refused.json["message"].as_str().unwrap_or("");
    assert!(
        !message.is_empty() && message.to_lowercase().contains("decimal"),
        "a plain message must say why: {message}"
    );
    assert_eq!(
        paypal.created.load(Ordering::SeqCst),
        before,
        "nothing is charged for a three-decimal currency"
    );
    let tnd_mollie = sent_bill(&admin, "10.123", Some("TND")).await;
    let token = link_token(&admin, tnd_mollie).await;
    let refused = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "mollie"}),
        )
        .await;
    assert_eq!(refused.status, 200, "{}", refused.json);
    assert_eq!(refused.json["success"], false, "{}", refused.json);
    let message = refused.json["message"].as_str().unwrap_or("");
    assert!(
        !message.is_empty() && message.to_lowercase().contains("decimal"),
        "a plain message must say why: {message}"
    );
    assert_eq!(
        mollie
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|v| v.get("path").is_none())
            .count(),
        1,
        "nothing is charged for a three-decimal currency"
    );

    let paypal_refund = twb_onlinepay::paypal::refund(
        &app.app,
        &paypal_config,
        true,
        "CAP2",
        twb_core::Dec4::parse("10.123").unwrap(),
        "TND",
        None,
    )
    .await
    .expect("paypal refund");
    assert!(!paypal_refund.success, "{:?}", paypal_refund.message);
    assert!(
        paypal_refund
            .message
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .contains("decimal")
    );
    assert!(
        !paypal
            .seen
            .lock()
            .unwrap()
            .iter()
            .any(|r| r["path"] == "/v2/payments/captures/CAP2/refund"),
        "no refund was sent for TND"
    );
    let mollie_refund = twb_onlinepay::mollie::refund(
        &app.app,
        &mollie_config,
        "tr_test1",
        twb_core::Dec4::parse("10.123").unwrap(),
        "TND",
        None,
    )
    .await
    .expect("mollie refund");
    assert!(!mollie_refund.success, "{:?}", mollie_refund.message);
    assert!(
        mollie_refund
            .message
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .contains("decimal")
    );
    assert_eq!(
        mollie
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r["path"].is_string())
            .count(),
        1,
        "no refund was sent for TND"
    );
}

// ---------------------------------------------------------------------------------------------
// Point 3: "Payment received" only when a payment of this checkout is booked, not an older one.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_return_page_does_not_say_payment_received_for_an_older_payment() {
    let app = app().await;
    let admin = app.admin().await;
    let stripe = Arc::new(StripeState::default());
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(stripe_stand_in(stripe.clone()).merge(paypal_stand_in(paypal.clone())))
        .await;
    stripe_gateway(&admin).await;
    paypal_gateway(&admin).await;

    // Stripe: a bill with an older manual part payment of 20, the remaining 80 is open online.
    let stripe_bill = sent_bill(&admin, "100", None).await;
    let token = link_token(&admin, stripe_bill).await;
    let paid = admin
        .post(
            "/api/v1/payments",
            json!({"invoice_id": stripe_bill, "amount": "20", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);

    // The Stripe return arrives before its signed webhook: the old 20 must not say paid.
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
    assert!(!location.ends_with("paid=1"), "{location}");
    let page = app.anonymous().get(&location).await;
    let html = page.text();
    assert!(
        !html.contains("Payment received"),
        "an unpaid checkout said payment received: {html}"
    );
    assert!(
        html.contains("We are waiting for the payment service"),
        "{html}"
    );

    // Typing paid=1 on the page does not say received either while this checkout is not booked.
    let typed = app
        .anonymous()
        .get(&format!("/public/bills/{token}?paid=1"))
        .await;
    let html = typed.text();
    assert!(
        !html.contains("Payment received"),
        "an old part payment said payment received: {html}"
    );
    assert!(
        html.contains("We are waiting for the payment service"),
        "{html}"
    );

    // The signed webhook books this checkout's 80: now the page says so.
    let now = app.read(|r| Ok(r.now().unix())).await;
    let event = json!({
        "id": "evt_part_paid",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_test_1",
            "amount_total": 8000,
            "currency": "eur",
            "payment_intent": "pi_part_paid",
            "metadata": {"invoice_id": stripe_bill.to_string()}
        }}
    });
    let confirmed = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.json);
    let paid_page = app
        .anonymous()
        .get(&format!("/public/bills/{token}?paid=1"))
        .await;
    let html = paid_page.text();
    assert!(html.contains("Payment received. Thank you!"), "{html}");

    // PayPal: the same older 20, and the new capture FAILS (not booked).
    let paypal_bill = sent_bill(&admin, "100", None).await;
    let token = link_token(&admin, paypal_bill).await;
    let paid = admin
        .post(
            "/api/v1/payments",
            json!({"invoice_id": paypal_bill, "amount": "20", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(paid.status, 201, "{}", paid.json);
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    let order = started.json["session_id"].as_str().unwrap_or("").to_owned();
    *paypal.capture_status.lock().unwrap() = "FAILED".to_owned();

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
    assert!(!location.ends_with("paid=1"), "{location}");
    let page = app.anonymous().get(&location).await;
    let html = page.text();
    assert!(
        !html.contains("Payment received"),
        "a failed capture with an old part payment said payment received: {html}"
    );
    let typed = app
        .anonymous()
        .get(&format!("/public/bills/{token}?paid=1"))
        .await;
    let html = typed.text();
    assert!(
        !html.contains("Payment received"),
        "the old part payment said payment received after a failed capture: {html}"
    );
    let invoice = admin.get(&format!("{PAY}/{paypal_bill}")).await;
    assert_eq!(invoice.json["invoice"]["payment_status"], "partially_paid");
    assert_eq!(invoice.json["invoice"]["amount_paid"], 20);
}

// ---------------------------------------------------------------------------------------------
// Point 5: PayPal money is never left unbooked; a gateway without webhook_id is refused.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn paypal_capture_already_captured_or_cut_off_is_read_from_the_order_and_booked() {
    let app = app().await;
    let admin = app.admin().await;
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(paypal_stand_in(paypal.clone())).await;
    paypal_gateway(&admin).await;

    for (mode, code, message) in [
        ("already", 422, "The order is already captured."),
        ("cut", 200, "not json"),
    ] {
        let invoice = sent_bill(&admin, "100", None).await;
        let started = admin
            .post(
                &format!("{PAY}/{invoice}/pay"),
                json!({"provider": "paypal"}),
            )
            .await;
        assert_eq!(started.status, 200, "{}", started.json);
        assert_eq!(started.json["success"], true, "{}", started.json);
        let order = started.json["session_id"].as_str().unwrap_or("").to_owned();

        // The capture call fails, but PayPal did take the money: a re-read shows the capture.
        *paypal.capture_fail.lock().unwrap() = Some((code, message.to_owned()));
        *paypal.already_captured.lock().unwrap() =
            Some((format!("CAP_{order}"), "COMPLETED".to_owned()));
        let (gateway, config) = app
            .read(|r| twb_payments::gateway::active_gateway_with_config(r, "paypal"))
            .await
            .expect("paypal gateway");
        let outcome = twb_onlinepay::checkout::capture_paypal_return(
            &app.app, &gateway, &config, &order, invoice,
        )
        .await
        .expect("the return is answered, not a server error");
        assert!(outcome.success, "{mode}: {:?}", outcome.message);

        let detail = admin.get(&format!("{PAY}/{invoice}")).await;
        assert_eq!(
            detail.json["invoice"]["payment_status"], "fully_paid",
            "{mode}: {}",
            detail.json
        );
        assert_eq!(
            detail.json["invoice"]["amount_paid"], 100,
            "{mode}: {}",
            detail.json
        );
        let payments: i64 = app
            .read(move |r| {
                Ok(r.query_row(
                    "SELECT count(*) FROM payments WHERE invoice_id = ?1 AND gateway_transaction_id = ?2",
                    twb_core::rusqlite::params![invoice, format!("CAP_{order}")],
                    |x| x.get(0),
                )?)
            })
            .await;
        assert_eq!(payments, 1, "{mode}");
        *paypal.capture_fail.lock().unwrap() = None;
        *paypal.already_captured.lock().unwrap() = None;
        paypal.capture_tried.store(false, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn a_paypal_gateway_without_webhook_id_is_refused_and_shows_the_problem() {
    let app = app().await;
    let admin = app.admin().await;
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(paypal_stand_in(paypal.clone())).await;

    // The create API refuses a PayPal gateway with no webhook ID; it cannot be switched on.
    for body in [
        json!({
            "name": "PayPal without id",
            "provider": "paypal",
            "is_test_mode": true,
            "client_id": "client_example",
            "client_secret": "secret_example"
        }),
        json!({
            "name": "PayPal blank id",
            "provider": "paypal",
            "is_test_mode": true,
            "client_id": "client_example",
            "client_secret": "secret_example",
            "webhook_id": "  "
        }),
    ] {
        let refused = admin.post("/api/v1/payment-gateways", body.clone()).await;
        assert_eq!(refused.status, 400, "{body}: {}", refused.json);
        let field = refused.json["fields"]["webhook_id"].as_str().unwrap_or("");
        assert!(
            field.to_lowercase().contains("webhook"),
            "{body}: {}",
            refused.json
        );
    }
    let list = admin.get("/api/v1/payment-gateways").await;
    assert_eq!(list.json["total"], 0, "{}", list.json);

    // An older gateway row without a webhook ID says so on the pay page and cannot take a payment.
    let invoice = sent_bill(&admin, "100", None).await;
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO payment_gateways (name, provider, config, is_active, is_test_mode, created_at, updated_at)
             VALUES ('Legacy PayPal', 'paypal', '{\"client_id\":\"client_example\",\"client_secret\":\"secret_example\",\"sandbox\":true}', 1, 1, ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    let page = admin.get(&format!("{PAY}/{invoice}/pay")).await;
    assert_eq!(page.status, 200, "{}", page.json);
    let problem = page.json["problem"].as_str().unwrap_or("");
    assert!(
        problem.to_lowercase().contains("webhook"),
        "the pay page must say the PayPal webhook ID is missing: {}",
        page.json
    );
    let started = admin
        .post(
            &format!("{PAY}/{invoice}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], false, "{}", started.json);
    let message = started.json["message"].as_str().unwrap_or("");
    assert!(
        message.to_lowercase().contains("webhook"),
        "starting a checkout must say the webhook ID is missing: {}",
        started.json
    );
    assert_eq!(
        paypal.created.load(Ordering::SeqCst),
        0,
        "no PayPal order was made without a webhook ID"
    );
    let token = link_token(&admin, invoice).await;
    let pub_page = app.anonymous().get(&format!("/public/bills/{token}")).await;
    let html = pub_page.text();
    assert!(
        !html.contains("Legacy PayPal"),
        "a gateway without a webhook ID must not offer a Pay button: {html}"
    );
}

#[tokio::test]
async fn judge_fixes_failed_notice_multi_checkout_and_closed_payment_guard() {
    let app = app().await;
    let admin = app.admin().await;
    let stripe = Arc::new(StripeState::default());
    let paypal = Arc::new(PaypalState::default());
    app.stand_in(stripe_stand_in(stripe.clone()).merge(paypal_stand_in(paypal.clone())))
        .await;
    stripe_gateway(&admin).await;
    paypal_gateway(&admin).await;

    // 1. A failed PayPal capture shows the failure notice instead of "We are waiting".
    let failed_bill = sent_bill(&admin, "100", None).await;
    let failed_token = link_token(&admin, failed_bill).await;
    let started = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{failed_token}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let order = started.json["session_id"].as_str().unwrap().to_owned();
    *paypal.capture_status.lock().unwrap() = "VOIDED".to_owned();
    let back = app
        .anonymous()
        .get(&format!(
            "/public/bills/{failed_token}/return?token={order}"
        ))
        .await;
    assert_eq!(back.status, 303, "{}", back.text());
    let location = back
        .headers
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .to_owned();
    assert!(location.ends_with("?paid=failed"), "{location}");
    let page = app.anonymous().get(&location).await;
    let html = page.text();
    assert!(html.contains("Payment failed. Please try again."), "{html}");
    assert!(!html.contains("We are waiting"), "{html}");

    // 2. Session #1 (Stripe) paid after session #2 (PayPal) was opened still shows Payment received.
    let multi_bill = sent_bill(&admin, "100", None).await;
    let multi_token = link_token(&admin, multi_bill).await;
    let s1 = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{multi_token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(s1.json["success"], true, "{}", s1.json);
    let s1_id = s1.json["session_id"].as_str().unwrap().to_owned();
    let s2 = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{multi_token}/pay"),
            json!({"provider": "paypal"}),
        )
        .await;
    assert_eq!(s2.json["success"], true, "{}", s2.json);
    let now = app.read(|r| Ok(r.now().unix())).await;
    let event = json!({
        "id": "evt_multi_paid",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": s1_id,
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_multi_paid",
            "metadata": {"invoice_id": multi_bill.to_string()}
        }}
    });
    let hook = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(hook.status, 200, "{}", hook.json);
    let multi_page = app
        .anonymous()
        .get(&format!("/public/bills/{multi_token}?paid=1"))
        .await;
    let html = multi_page.text();
    assert!(html.contains("Payment received. Thank you!"), "{html}");

    // 3. A closed bill's gateway payment cannot be arbitrarily edited/deleted, only refunded.
    let closed_bill = sent_bill(&admin, "100", None).await;
    let cancelled = admin
        .post(
            &format!("{PAY}/{closed_bill}/cancel"),
            json!({"reason": "Cancelled by office"}),
        )
        .await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.json);
    let now = app.read(|r| Ok(r.now().unix())).await;
    let late_event = json!({
        "id": "evt_closed_guard",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_closed_guard",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_closed_guard",
            "metadata": {"invoice_id": closed_bill.to_string()}
        }}
    });
    let hook = stripe_event(&app, &late_event, "whsec_example", now).await;
    assert_eq!(hook.status, 200, "{}", hook.json);
    let list = admin
        .get(&format!("/api/v1/payments?invoice_id={closed_bill}"))
        .await;
    let payment_id = list.json["items"][0]["id"].as_i64().unwrap();
    let edit = admin
        .put(
            &format!("/api/v1/payments/{payment_id}"),
            json!({"amount": "50", "notes": "tampered"}),
        )
        .await;
    assert_eq!(edit.status, 409, "{}", edit.json);
    assert_eq!(edit.json["code"], "invoice_cancelled");
    let del = admin
        .delete(&format!("/api/v1/payments/{payment_id}"))
        .await;
    assert_eq!(del.status, 409, "{}", del.json);
    let refunded = admin
        .post(&format!("/api/v1/payments/{payment_id}/refund"), json!({}))
        .await;
    assert_eq!(refunded.status, 200, "{}", refunded.json);
    assert_eq!(refunded.json["payment"]["status"], "refunded");
}
