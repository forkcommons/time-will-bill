//! Online payment through the real doors: gateways, the staff pay page, the Stripe, PayPal and
//! Mollie checkout calls against stand-in servers, the webhook signature and amount checks, part
//! payments, repeated events, refunds and provider refunds. Clock: 2026-03-04 10:00 UTC.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use twb_core::Dec4;
use twb_core::axum::extract::Path as AxumPath;
use twb_core::axum::http::{HeaderMap, Method, StatusCode};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, Reply, TestApp};

const BASE: &str = "/api/v1/payment-gateways";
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
        Ok(())
    })
    .await;
    app
}

async fn set_base(app: &TestApp) {
    app.write(|tx| {
        tx.set_setting("app_base_url", "https://office.example.test")?;
        Ok(())
    })
    .await;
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
    let id = reply.json["invoice"]["id"].as_i64().expect("invoice id");
    let sent = who
        .post(
            &format!("/api/v1/invoices/{id}/status"),
            json!({ "new_status": "sent" }),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

async fn gateway(who: &Client, body: Value) -> i64 {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["gateway"]["id"].as_i64().expect("gateway id")
}

async fn raw(
    who: &Client,
    path: &str,
    content_type: &str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
) -> Reply {
    let mut client = who.clone();
    for (name, value) in headers {
        client = client.with_header(name, value);
    }
    client.send(Method::POST, path, content_type, body).await
}

fn header(headers: &HeaderMap, name: &str) -> String {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn stripe_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": {
                "type": "invalid_request_error",
                "code": "parameter_missing",
                "message": message
            }
        })),
    )
        .into_response()
}

fn stripe_stand_in(seen: Arc<Mutex<Vec<Value>>>) -> Router {
    Router::new().route(
        "/v1/checkout/sessions",
        post({
            move |headers: HeaderMap, body: String| {
                let seen = seen.clone();
                async move {
                    let auth = header(&headers, "authorization");
                    if !auth.starts_with("Basic ") || header(&headers, "stripe-version").is_empty()
                    {
                        return stripe_error(
                            StatusCode::UNAUTHORIZED,
                            "Missing authentication or API version.",
                        );
                    }
                    let mut form = HashMap::new();
                    for (key, value) in url::form_urlencoded::parse(body.as_bytes()) {
                        form.insert(key.into_owned(), value.into_owned());
                    }
                    let required = [
                        "mode",
                        "success_url",
                        "cancel_url",
                        "line_items[0][price_data][currency]",
                        "line_items[0][price_data][product_data][name]",
                        "line_items[0][price_data][unit_amount]",
                        "line_items[0][quantity]",
                        "metadata[invoice_id]",
                    ];
                    for key in required {
                        if form.get(key).is_none_or(|value| value.is_empty()) {
                            return stripe_error(
                                StatusCode::BAD_REQUEST,
                                &format!("Missing required param: {key}."),
                            );
                        }
                    }
                    if form["mode"] != "payment" {
                        return stripe_error(StatusCode::BAD_REQUEST, "mode must be payment.");
                    }
                    let Ok(unit_amount) =
                        form["line_items[0][price_data][unit_amount]"].parse::<i64>()
                    else {
                        return stripe_error(
                            StatusCode::BAD_REQUEST,
                            "unit_amount must be an integer.",
                        );
                    };
                    if unit_amount <= 0 {
                        return stripe_error(
                            StatusCode::BAD_REQUEST,
                            "unit_amount must be positive.",
                        );
                    }
                    let currency = form["line_items[0][price_data][currency]"].clone();
                    let invoice = form["metadata[invoice_id]"].clone();
                    seen.lock().unwrap().push(json!({
                        "path": "/v1/checkout/sessions",
                        "form": form,
                        "auth": auth,
                    }));
                    (
                        StatusCode::OK,
                        Json(json!({
                            "id": "cs_test_1",
                            "object": "checkout.session",
                            "url": "https://checkout.stripe.com/c/pay/cs_test_1",
                            "amount_total": unit_amount,
                            "currency": currency,
                            "metadata": {"invoice_id": invoice},
                            "payment_intent": null
                        })),
                    )
                        .into_response()
                }
            }
        }),
    )
}

async fn stripe_event(app: &TestApp, event: &Value, secret: &str, timestamp: i64) -> Reply {
    let body = event.to_string().into_bytes();
    let signature = twb_onlinepay::stripe::sign_for_test(secret, timestamp, &body);
    raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/stripe/webhook",
        "application/json",
        vec![("stripe-signature", format!("t={timestamp},v1={signature}"))],
        body,
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// Gateways
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn gateways_are_created_listed_sealed_and_guarded() {
    let app = app().await;
    let admin = app.admin().await;
    let id = gateway(
        &admin,
        json!({
            "name": "Stripe Test",
            "provider": "stripe",
            "is_test_mode": true,
            "api_key": "sk_test_example",
            "publishable_key": "pk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;
    gateway(
        &admin,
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
    gateway(
        &admin,
        json!({
            "name": "Mollie Test",
            "provider": "mollie",
            "api_key": "test_example_key"
        }),
    )
    .await;

    // The secret configuration is sealed in the database and opens through the payments area.
    let stored: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT config FROM payment_gateways WHERE id = ?1",
                [id],
                |row| row.get(0),
            )?)
        })
        .await;
    assert!(!stored.contains("sk_test_example"));
    let opened = app
        .read(move |r| twb_payments::gateway::gateway_config(r, id))
        .await;
    assert_eq!(opened["api_key"], "sk_test_example");
    assert_eq!(opened["publishable_key"], "pk_test_example");

    let list = admin.get(BASE).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 3);
    assert_eq!(list.json["items"][0]["name"], "Stripe Test");
    assert_eq!(list.json["items"][0]["provider"], "stripe");
    assert_eq!(list.json["items"][0]["is_test_mode"], true);
    assert!(list.json["items"][0].get("config").is_none());
    let page = admin
        .get(&format!("{BASE}?per_page=1&page=2&sort=-name"))
        .await;
    assert_eq!(page.status, 200, "{}", page.json);
    assert_eq!(page.json["total"], 3);
    assert_eq!(page.json["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(page.json["items"][0]["name"], "PayPal Test");
    let searched = admin.get(&format!("{BASE}?q=MOLLIE")).await;
    assert_eq!(searched.json["total"], 1, "{}", searched.json);
    assert_eq!(searched.json["items"][0]["provider"], "mollie");

    // Duplicate name and wrong input.
    let duplicate = admin
        .post(
            BASE,
            json!({ "name": "Stripe Test", "provider": "stripe", "api_key": "sk_other" }),
        )
        .await;
    assert_eq!(duplicate.status, 409, "{}", duplicate.json);
    for (body, field) in [
        (
            json!({ "name": "X", "provider": "square", "api_key": "k" }),
            "provider",
        ),
        (json!({ "name": "X", "provider": "stripe" }), "api_key"),
        (
            json!({ "name": "X", "provider": "paypal", "client_id": "c" }),
            "client_secret",
        ),
        (
            json!({ "name": "  ", "provider": "mollie", "api_key": "k" }),
            "name",
        ),
    ] {
        let reply = admin.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert!(
            reply.json["fields"][field].is_string(),
            "{body}: {}",
            reply.json
        );
    }

    // Permission and sign-in.
    let member = app.member().await;
    assert_eq!(member.get(BASE).await.status, 403);
    assert_eq!(
        member
            .post(
                BASE,
                json!({ "name": "N", "provider": "stripe", "api_key": "k" })
            )
            .await
            .status,
        403
    );
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    let manager = app.with_permissions(&["manage_payment_gateways"]).await;
    assert_eq!(manager.get(BASE).await.status, 200);

    // The module switch turns the staff doors off, but not the webhook door.
    app.write(|tx| {
        tx.set_setting("disabled_module_ids", "[\"payment_gateways\"]")?;
        Ok(())
    })
    .await;
    let off = admin.get(BASE).await;
    assert_eq!(off.status, 403, "{}", off.json);
    assert_eq!(off.json["code"], "module_disabled");
    let hook = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/stripe/webhook",
        "application/json",
        vec![],
        b"{}".to_vec(),
    )
    .await;
    assert_eq!(hook.status, 400, "{}", hook.json);
    assert_ne!(hook.json["code"], "module_disabled");
}

// ---------------------------------------------------------------------------------------------
// Stripe
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn stripe_checkout_and_webhook_pay_the_bill_once() {
    let app = app().await;
    let admin = app.admin().await;
    set_base(&app).await;
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    app.stand_in(stripe_stand_in(seen.clone())).await;
    let invoice = bill(&admin, "100").await;
    gateway(
        &admin,
        json!({
            "name": "Stripe",
            "provider": "stripe",
            "is_test_mode": true,
            "api_key": "sk_test_example",
            "publishable_key": "pk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;

    let page = admin.get(&format!("{PAY}/{invoice}/pay")).await;
    assert_eq!(page.status, 200, "{}", page.json);
    assert_eq!(page.json["gateway"]["provider"], "stripe");
    assert_eq!(page.json["invoice"]["total_amount"], 100);
    assert_eq!(page.json["invoice"]["outstanding"], 100);
    assert!(
        page.json["invoice"]["display_number"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{}",
        page.json
    );

    let start = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(start.status, 200, "{}", start.json);
    assert_eq!(start.json["success"], true);
    assert_eq!(
        start.json["url"],
        "https://checkout.stripe.com/c/pay/cs_test_1"
    );
    assert_eq!(start.json["gateway"]["provider"], "stripe");
    assert_eq!(start.json["session_id"], "cs_test_1");

    let requests = seen.lock().unwrap().clone();
    let create = requests
        .iter()
        .find(|r| r["path"] == "/v1/checkout/sessions")
        .expect("checkout session request");
    let form = &create["form"];
    assert_eq!(form["mode"], "payment");
    assert_eq!(form["line_items[0][price_data][unit_amount]"], "10000");
    assert_eq!(form["line_items[0][price_data][currency]"], "eur");
    assert_eq!(form["line_items[0][quantity]"], "1");
    assert_eq!(form["metadata[invoice_id]"], invoice.to_string());
    assert_eq!(
        form["success_url"],
        format!("https://office.example.test/payment-gateways/payment-success/{invoice}")
    );
    assert_eq!(
        form["cancel_url"],
        format!("https://office.example.test/invoices/{invoice}")
    );
    assert!(create["auth"].as_str().unwrap_or("").starts_with("Basic "));

    let now = app.read(|r| Ok(r.now().unix())).await;
    let event = json!({
        "id": "evt_example_1",
        "object": "event",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_test_1",
            "object": "checkout.session",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_example_1",
            "metadata": {"invoice_id": invoice.to_string()},
            "payment_status": "paid"
        }}
    });
    let body = event.to_string().into_bytes();
    let signature = twb_onlinepay::stripe::sign_for_test("whsec_example", now, &body);
    let reply = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/stripe/webhook",
        "application/json",
        vec![("stripe-signature", format!("t={now},v1={signature}"))],
        body.clone(),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json, json!({"status": "success"}));

    let inv = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "fully_paid");
    assert_eq!(inv["status"], "paid");
    let (payments, transactions): (i64, i64) = app
        .read(move |r| {
            let payments: i64 = r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?;
            let transactions: i64 = r.query_row(
                "SELECT count(*) FROM payment_transactions
                 WHERE transaction_id = 'pi_example_1' AND status = 'completed'",
                [],
                |x| x.get(0),
            )?;
            Ok((payments, transactions))
        })
        .await;
    assert_eq!(payments, 1);
    assert_eq!(transactions, 1);

    // The same event again counts once.
    let again = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/stripe/webhook",
        "application/json",
        vec![("stripe-signature", format!("t={now},v1={signature}"))],
        body,
    )
    .await;
    assert_eq!(again.status, 200, "{}", again.json);
    let (payments, counted): (i64, i64) = app
        .read(move |r| {
            let payments: i64 = r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?;
            let events: i64 = r.query_row(
                "SELECT count(*) FROM onlinepay_webhook_events WHERE event_key = 'stripe:evt_example_1'",
                [],
                |x| x.get(0),
            )?;
            Ok((payments, events))
        })
        .await;
    assert_eq!(payments, 1);
    assert_eq!(counted, 1);

    // A fresh event for the same already-completed charge is ignored too.
    let duplicate_charge = json!({
        "id": "evt_example_2",
        "object": "event",
        "type": "payment_intent.succeeded",
        "data": {"object": {
            "id": "pi_example_1",
            "object": "payment_intent",
            "amount_received": 10000,
            "currency": "eur",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let second = stripe_event(&app, &duplicate_charge, "whsec_example", now).await;
    assert_eq!(second.status, 200, "{}", second.json);
    let payments: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(payments, 1);
}

#[tokio::test]
async fn stripe_webhook_refuses_a_bad_signature_time_amount_and_currency() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(&admin, "100").await;
    gateway(
        &admin,
        json!({
            "name": "Stripe",
            "provider": "stripe",
            "is_test_mode": true,
            "api_key": "sk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;
    let now = app.read(|r| Ok(r.now().unix())).await;
    let base_event = |id: &str, kind: &str, object: Value| {
        json!({
            "id": id,
            "object": "event",
            "type": kind,
            "data": {"object": object}
        })
    };
    let good_object = |amount: i64, currency: &str| {
        json!({
            "id": "cs_test_1",
            "object": "checkout.session",
            "amount_total": amount,
            "currency": currency,
            "payment_intent": "pi_reject_1",
            "metadata": {"invoice_id": invoice.to_string()}
        })
    };

    // Wrong secret.
    let event = base_event(
        "evt_bad_sig",
        "checkout.session.completed",
        good_object(10000, "eur"),
    );
    let body = event.to_string().into_bytes();
    let wrong = twb_onlinepay::stripe::sign_for_test("wrong_secret", now, &body);
    let reply = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/stripe/webhook",
        "application/json",
        vec![("stripe-signature", format!("t={now},v1={wrong}"))],
        body.clone(),
    )
    .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "Invalid Stripe webhook signature");

    // A timestamp more than five minutes away.
    let old = twb_onlinepay::stripe::sign_for_test("whsec_example", now - 301, &body);
    let reply = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/stripe/webhook",
        "application/json",
        vec![("stripe-signature", format!("t={},v1={old}", now - 301))],
        body,
    )
    .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "Invalid Stripe webhook signature");

    // Signed body that is not JSON.
    let garbage = b"not json".to_vec();
    let signature = twb_onlinepay::stripe::sign_for_test("whsec_example", now, &garbage);
    let reply = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/stripe/webhook",
        "application/json",
        vec![("stripe-signature", format!("t={now},v1={signature}"))],
        garbage,
    )
    .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "Invalid Stripe webhook payload");

    // Wrong currency.
    let event = base_event(
        "evt_currency",
        "checkout.session.completed",
        good_object(10000, "usd"),
    );
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(
        reply.json["error"],
        "The payment currency does not match the invoice currency."
    );

    // More than the outstanding amount: confirmed money is booked in full as overpaid (rule B).
    let event = base_event(
        "evt_too_much",
        "checkout.session.completed",
        good_object(12000, "eur"),
    );
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(reply.status, 200, "{}", reply.json);

    // Zero amount (a fresh charge, not the same transaction as the one booked above).
    let mut zero_object = good_object(0, "eur");
    zero_object["payment_intent"] = json!("pi_reject_zero");
    let event = base_event("evt_zero", "checkout.session.completed", zero_object);
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "The payment amount is not valid.");

    // An event type that is not a completed payment is ignored.
    let event = base_event(
        "evt_other",
        "payment_intent.created",
        good_object(10000, "eur"),
    );
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json, json!({"status": "success"}));

    // A completed event without an invoice id is ignored.
    let event = base_event(
        "evt_no_invoice",
        "checkout.session.completed",
        json!({
            "id": "cs_test_2",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_reject_2",
            "metadata": {}
        }),
    );
    let reply = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(reply.status, 200, "{}", reply.json);

    let inv = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "overpaid");
    assert_eq!(inv["amount_paid"], 120);
    assert_eq!(inv["overpaid_amount"], 20);
    let payments: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(payments, 1);
}

#[tokio::test]
async fn part_payments_count_up_to_a_paid_bill() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(&admin, "100").await;
    gateway(
        &admin,
        json!({
            "name": "Stripe",
            "provider": "stripe",
            "api_key": "sk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;
    let now = app.read(|r| Ok(r.now().unix())).await;

    let first = json!({
        "id": "evt_part_1",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_part_1",
            "amount_total": 4000,
            "currency": "eur",
            "payment_intent": "pi_part_1",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let reply = stripe_event(&app, &first, "whsec_example", now).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let inv = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "partially_paid");
    assert_eq!(inv["amount_paid"], 40);

    let second = json!({
        "id": "evt_part_2",
        "type": "payment_intent.succeeded",
        "data": {"object": {
            "id": "pi_part_2",
            "amount_received": 6000,
            "currency": "eur",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let reply = stripe_event(&app, &second, "whsec_example", now).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let inv = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "fully_paid");
    assert_eq!(inv["status"], "paid");
    assert_eq!(inv["amount_paid"], 100);
    let (count, sum): (i64, i64) = app
        .read(move |r| {
            let count: i64 = r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?;
            let sum: i64 = r.query_row(
                "SELECT coalesce(sum(amount), 0) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?;
            Ok((count, sum))
        })
        .await;
    assert_eq!(count, 2);
    assert_eq!(sum, Dec4::parse("100").unwrap().raw());

    // A third confirmed payment is booked too (rule B): money taken by the gateway is never lost.
    let third = json!({
        "id": "evt_part_3",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_part_3",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_part_3",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let reply = stripe_event(&app, &third, "whsec_example", now).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let inv = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "overpaid");
    assert_eq!(inv["amount_paid"], 200);
    assert_eq!(inv["outstanding"], 0);
    assert_eq!(inv["overpaid_amount"], 100);
}

// ---------------------------------------------------------------------------------------------
// PayPal
// ---------------------------------------------------------------------------------------------

fn paypal_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "name": "INVALID_REQUEST",
            "message": message,
            "debug_id": "debug-example",
            "details": []
        })),
    )
        .into_response()
}

fn paypal_stand_in(seen: Arc<Mutex<Vec<Value>>>) -> Router {
    let expected_basic = format!("Basic {}", STANDARD.encode("client_example:secret_example"));
    Router::new()
        .route(
            "/v1/oauth2/token",
            post({
                let expected_basic = expected_basic.clone();
                let seen = seen.clone();
                move |headers: HeaderMap, body: String| {
                    let seen = seen.clone();
                    let expected_basic = expected_basic.clone();
                    async move {
                        if header(&headers, "authorization") != expected_basic
                            || !header(&headers, "content-type")
                                .contains("application/x-www-form-urlencoded")
                        {
                            return paypal_error(
                                StatusCode::UNAUTHORIZED,
                                "Invalid client credentials.",
                            );
                        }
                        if !body.contains("grant_type=client_credentials") {
                            return paypal_error(
                                StatusCode::BAD_REQUEST,
                                "Missing grant_type=client_credentials.",
                            );
                        }
                        seen.lock().unwrap().push(json!({"path": "/v1/oauth2/token"}));
                        (
                            StatusCode::OK,
                            Json(json!({
                                "access_token": "A21_example_token",
                                "token_type": "Bearer",
                                "expires_in": 32400
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/v2/checkout/orders",
            post({
                let seen = seen.clone();
                move |headers: HeaderMap, body: String| {
                    let seen = seen.clone();
                    async move {
                        if header(&headers, "authorization") != "Bearer A21_example_token" {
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
                        let context = payload
                            .get("payment_source")
                            .and_then(|source| source.get("paypal"))
                            .and_then(|paypal| paypal.get("experience_context"))
                            .cloned()
                            .unwrap_or(Value::Null);
                        let filled = |value: Option<&Value>| {
                            value.and_then(Value::as_str).is_some_and(|text| !text.is_empty())
                        };
                        if payload["intent"] != "CAPTURE"
                            || !filled(unit.get("reference_id"))
                            || !filled(unit.get("custom_id"))
                            || !filled(unit.get("description"))
                            || !filled(unit.get("amount").and_then(|a| a.get("currency_code")))
                            || !filled(unit.get("amount").and_then(|a| a.get("value")))
                            || !filled(context.get("return_url"))
                            || !filled(context.get("cancel_url"))
                            || context["user_action"] != "PAY_NOW"
                        {
                            return paypal_error(
                                StatusCode::BAD_REQUEST,
                                "Order body is missing a required field.",
                            );
                        }
                        seen.lock().unwrap().push(json!({"path": "/v2/checkout/orders", "body": payload.clone()}));
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "ORDER1",
                                "status": "PAYER_ACTION_REQUIRED",
                                "links": [
                                    {"href": "https://api-m.sandbox.paypal.com/v2/checkout/orders/ORDER1", "rel": "self", "method": "GET"},
                                    {"href": "https://www.sandbox.paypal.com/checkoutnow?token=ORDER1", "rel": "payer-action", "method": "GET"}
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
            get(|AxumPath(id): AxumPath<String>, headers: HeaderMap| async move {
                if header(&headers, "authorization") != "Bearer A21_example_token" {
                    return paypal_error(StatusCode::UNAUTHORIZED, "Invalid token.");
                }
                if id != "ORDER1" {
                    return paypal_error(StatusCode::NOT_FOUND, "Order not found.");
                }
                Json(json!({
                    "id": "ORDER1",
                    "status": "APPROVED",
                    "purchase_units": [{"reference_id": "1", "custom_id": "1"}]
                }))
                .into_response()
            }),
        )
        .route(
            "/v2/checkout/orders/{id}/capture",
            post({
                let seen = seen.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap, body: String| {
                    let seen = seen.clone();
                    async move {
                        if header(&headers, "authorization") != "Bearer A21_example_token" {
                            return paypal_error(StatusCode::UNAUTHORIZED, "Invalid token.");
                        }
                        if header(&headers, "prefer") != "return=representation" {
                            return paypal_error(
                                StatusCode::BAD_REQUEST,
                                "Prefer return=representation is required.",
                            );
                        }
                        if id != "ORDER1" {
                            return paypal_error(StatusCode::NOT_FOUND, "Order not found.");
                        }
                        if serde_json::from_str::<Value>(&body).is_err() {
                            return paypal_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        }
                        seen.lock().unwrap().push(json!({"path": "/v2/checkout/orders/ORDER1/capture"}));
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "ORDER1",
                                "status": "COMPLETED",
                                "purchase_units": [{
                                    "reference_id": "1",
                                    "custom_id": "1",
                                    "payments": {"captures": [{
                                        "id": "CAP1",
                                        "status": "COMPLETED",
                                        "amount": {"currency_code": "EUR", "value": "100.00"}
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
            post({
                let seen = seen.clone();
                move |headers: HeaderMap, body: String| {
                    let seen = seen.clone();
                    async move {
                        if header(&headers, "authorization") != "Bearer A21_example_token" {
                            return paypal_error(StatusCode::UNAUTHORIZED, "Invalid token.");
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return paypal_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        };
                        let filled = |key: &str| {
                            payload
                                .get(key)
                                .and_then(Value::as_str)
                                .is_some_and(|text| !text.is_empty())
                        };
                        if ![
                            "auth_algo",
                            "cert_url",
                            "transmission_id",
                            "transmission_sig",
                            "transmission_time",
                            "webhook_id",
                        ]
                        .iter()
                        .all(|key| filled(key))
                            || !payload
                                .get("webhook_event")
                                .is_some_and(Value::is_object)
                        {
                            return paypal_error(
                                StatusCode::BAD_REQUEST,
                                "Missing required field in verify request.",
                            );
                        }
                        seen.lock().unwrap().push(json!({"path": "/v1/notifications/verify-webhook-signature"}));
                        let status = if payload["transmission_id"] == "bad-transmission" {
                            "FAILURE"
                        } else {
                            "SUCCESS"
                        };
                        (
                            StatusCode::OK,
                            Json(json!({"verification_status": status})),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/v2/payments/captures/{id}/refund",
            post({
                let seen = seen.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap, body: String| {
                    let seen = seen.clone();
                    async move {
                        if header(&headers, "authorization") != "Bearer A21_example_token" {
                            return paypal_error(StatusCode::UNAUTHORIZED, "Invalid token.");
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return paypal_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        };
                        let amount = payload.get("amount").cloned().unwrap_or(Value::Null);
                        let filled = |value: Option<&Value>| {
                            value.and_then(Value::as_str).is_some_and(|text| !text.is_empty())
                        };
                        if !filled(amount.get("value"))
                            || !filled(amount.get("currency_code"))
                            || payload
                                .get("note_to_payer")
                                .and_then(Value::as_str)
                                .is_some_and(|note| note.chars().count() > 255)
                        {
                            return paypal_error(
                                StatusCode::BAD_REQUEST,
                                "Refund body is missing a required field.",
                            );
                        }
                        seen.lock().unwrap().push(json!({
                            "path": format!("/v2/payments/captures/{id}/refund"),
                            "body": payload.clone()
                        }));
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "REF_PAYPAL_1",
                                "status": "COMPLETED",
                                "amount": amount
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
}

fn paypal_headers(transmission: &str, algo: &str) -> Vec<(&'static str, String)> {
    vec![
        ("paypal-auth-algo", algo.to_owned()),
        (
            "paypal-cert-url",
            "https://api.sandbox.paypal.com/v1/notifications/certs/CERT_example".to_owned(),
        ),
        ("paypal-transmission-id", transmission.to_owned()),
        ("paypal-transmission-sig", "made-up-signature".to_owned()),
        (
            "paypal-transmission-time",
            "2026-03-04T10:00:00Z".to_owned(),
        ),
    ]
}

#[tokio::test]
async fn paypal_checkout_capture_webhook_and_refund_follow_the_documented_shape() {
    let app = app().await;
    let admin = app.admin().await;
    set_base(&app).await;
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    app.stand_in(paypal_stand_in(seen.clone())).await;
    let invoice = bill(&admin, "100").await;
    gateway(
        &admin,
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

    let start = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(start.status, 200, "{}", start.json);
    assert_eq!(start.json["success"], true);
    assert_eq!(
        start.json["url"],
        "https://www.sandbox.paypal.com/checkoutnow?token=ORDER1"
    );
    assert_eq!(start.json["session_id"], "ORDER1");
    assert_eq!(start.json["gateway"]["provider"], "paypal");
    {
        let requests = seen.lock().unwrap().clone();
        assert!(requests.iter().any(|r| r["path"] == "/v1/oauth2/token"));
        let order = requests
            .iter()
            .find(|r| r["path"] == "/v2/checkout/orders")
            .expect("order request");
        assert_eq!(order["body"]["intent"], "CAPTURE");
        assert_eq!(
            order["body"]["purchase_units"][0]["custom_id"],
            invoice.to_string()
        );
        assert_eq!(
            order["body"]["purchase_units"][0]["amount"]["currency_code"],
            "EUR"
        );
        assert_eq!(
            order["body"]["purchase_units"][0]["amount"]["value"],
            "100.00"
        );
        assert_eq!(
            order["body"]["payment_source"]["paypal"]["experience_context"]["user_action"],
            "PAY_NOW"
        );
    }

    // The payer comes back from PayPal: capture the order.
    let (gateway, config) = app
        .read(|r| twb_payments::gateway::active_gateway_with_config(r, "paypal"))
        .await
        .expect("paypal gateway");
    let outcome = twb_onlinepay::checkout::capture_paypal_return(
        &app.app, &gateway, &config, "ORDER1", invoice,
    )
    .await
    .expect("capture");
    assert!(outcome.success, "{:?}", outcome.message);
    let inv = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "fully_paid");
    assert_eq!(inv["status"], "paid");
    let payments: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1 AND gateway_transaction_id = 'CAP1'",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(payments, 1);

    // A webhook for the same capture, with another event id, counts once.
    let event = json!({
        "id": "WH-CAP-1",
        "event_type": "PAYMENT.CAPTURE.COMPLETED",
        "resource": {
            "id": "CAP1",
            "custom_id": invoice.to_string(),
            "amount": {"currency_code": "EUR", "value": "100.00"}
        }
    });
    let reply = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/paypal/webhook",
        "application/json",
        paypal_headers("transmission-1", "SHA256withRSA"),
        event.to_string().into_bytes(),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json, json!({"status": "success"}));
    let payments: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(payments, 1);

    // The verification fails: refused.
    let failed = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/paypal/webhook",
        "application/json",
        paypal_headers("bad-transmission", "SHA256withRSA"),
        event.to_string().into_bytes(),
    )
    .await;
    assert_eq!(failed.status, 400, "{}", failed.json);
    assert_eq!(failed.json["error"], "PayPal signature invalid: FAILURE");

    // A signature header is missing: refused before the verify call.
    let missing = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/paypal/webhook",
        "application/json",
        vec![],
        event.to_string().into_bytes(),
    )
    .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(
        missing.json["error"],
        "PayPal webhook signature headers are missing"
    );

    // A second bill is paid by its webhook alone.
    let second = bill(&admin, "50").await;
    let event2 = json!({
        "id": "WH-CAP-2",
        "event_type": "PAYMENT.CAPTURE.COMPLETED",
        "resource": {
            "id": "CAP2",
            "custom_id": second.to_string(),
            "amount": {"currency_code": "EUR", "value": "50.00"}
        }
    });
    // The stand-in capture endpoint always answers CAP1; for the webhook only the verify endpoint is used.
    let reply = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/paypal/webhook",
        "application/json",
        paypal_headers("transmission-2", "SHA256withRSA"),
        event2.to_string().into_bytes(),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let inv = admin.get(&format!("/api/v1/invoices/{second}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "fully_paid");

    // Refund a capture through the Payments v2 API.
    let refund = twb_onlinepay::paypal::refund(
        &app.app,
        &config,
        true,
        "CAP1",
        Dec4::parse("50").unwrap(),
        "EUR",
        Some("Returned"),
    )
    .await
    .expect("refund");
    assert!(refund.success, "{:?}", refund.message);
    assert_eq!(refund.refund_id.as_deref(), Some("REF_PAYPAL_1"));
    {
        let requests = seen.lock().unwrap().clone();
        let call = requests
            .iter()
            .find(|r| r["path"] == "/v2/payments/captures/CAP1/refund")
            .expect("refund request");
        assert_eq!(call["body"]["amount"]["value"], "50.00");
        assert_eq!(call["body"]["amount"]["currency_code"], "EUR");
        assert_eq!(call["body"]["note_to_payer"], "Returned");
    }
    // The staff refund door refunds the PayPal capture too.
    let payment_id: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM payments WHERE invoice_id = ?1 AND gateway_transaction_id = 'CAP1'",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    let staff = admin
        .post(
            &format!("/api/v1/payments/{payment_id}/refund"),
            json!({"reason": "Returned"}),
        )
        .await;
    assert_eq!(staff.status, 200, "{}", staff.json);
    assert_eq!(staff.json["payment"]["status"], "refunded");
    {
        let requests = seen.lock().unwrap().clone();
        let calls: Vec<&Value> = requests
            .iter()
            .filter(|r| r["path"] == "/v2/payments/captures/CAP1/refund")
            .collect();
        assert!(calls.len() >= 2, "{calls:?}");
        assert!(
            calls
                .iter()
                .any(|c| c["body"]["amount"]["value"] == "100.00"
                    && c["body"]["note_to_payer"] == "Returned"),
            "{calls:?}"
        );
    }
    let no_creds = twb_onlinepay::paypal::refund(
        &app.app,
        &json!({}),
        true,
        "CAP1",
        Dec4::parse("50").unwrap(),
        "EUR",
        None,
    )
    .await
    .expect("refund");
    assert!(!no_creds.success);
}

// ---------------------------------------------------------------------------------------------
// Mollie
// ---------------------------------------------------------------------------------------------

fn mollie_error(status: StatusCode, title: &str) -> Response {
    (
        status,
        Json(json!({"status": status.as_u16(), "title": title})),
    )
        .into_response()
}

fn mollie_stand_in(seen: Arc<Mutex<Vec<Value>>>) -> Router {
    let payment = Arc::new(Mutex::new(Value::Null));
    Router::new()
        .route(
            "/v2/payments",
            post({
                let payment = payment.clone();
                let seen = seen.clone();
                move |headers: HeaderMap, body: String| {
                    let seen = seen.clone();
                    let payment = payment.clone();
                    async move {
                        if header(&headers, "authorization") != "Bearer test_mollie_key" {
                            return mollie_error(StatusCode::UNAUTHORIZED, "Invalid API key.");
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return mollie_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        };
                        let amount = payload.get("amount").cloned().unwrap_or(Value::Null);
                        let filled = |value: Option<&Value>| {
                            value.and_then(Value::as_str).is_some_and(|text| !text.is_empty())
                        };
                        if !filled(amount.get("currency"))
                            || !filled(amount.get("value"))
                            || !filled(payload.get("description"))
                            || !filled(payload.get("redirectUrl"))
                            || !filled(payload.get("metadata").and_then(|m| m.get("invoice_id")))
                        {
                            return mollie_error(
                                StatusCode::BAD_REQUEST,
                                "Payment body is missing a required field.",
                            );
                        }
                        seen.lock().unwrap().push(json!({"path": "/v2/payments", "body": payload.clone()}));
                        let stored = json!({
                            "id": "tr_test1",
                            "resource": "payment",
                            "mode": "test",
                            "status": "open",
                            "amount": amount,
                            "description": payload["description"],
                            "metadata": payload["metadata"],
                            "_links": {
                                "checkout": {"href": "https://www.mollie.com/checkout/tr_test1", "type": "text/html"},
                                "self": {"href": "https://api.mollie.com/v2/payments/tr_test1", "type": "application/hal+json"}
                            }
                        });
                        *payment.lock().unwrap() = stored.clone();
                        (StatusCode::CREATED, Json(stored)).into_response()
                    }
                }
            }),
        )
        .route(
            "/v2/payments/{id}",
            get({
                let payment = payment.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap| {
                    let payment = payment.clone();
                    async move {
                        if header(&headers, "authorization") != "Bearer test_mollie_key" {
                            return mollie_error(StatusCode::UNAUTHORIZED, "Invalid API key.");
                        }
                        if id != "tr_test1" {
                            return mollie_error(StatusCode::NOT_FOUND, "Payment not found.");
                        }
                        let mut stored = payment.lock().unwrap().clone();
                        stored["status"] = json!("paid");
                        (StatusCode::OK, Json(stored)).into_response()
                    }
                }
            }),
        )
        .route(
            "/v2/payments/{id}/refunds",
            post({
                let seen = seen.clone();
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap, body: String| {
                    let seen = seen.clone();
                    async move {
                        if header(&headers, "authorization") != "Bearer test_mollie_key" {
                            return mollie_error(StatusCode::UNAUTHORIZED, "Invalid API key.");
                        }
                        if id != "tr_test1" {
                            return mollie_error(StatusCode::NOT_FOUND, "Payment not found.");
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return mollie_error(StatusCode::BAD_REQUEST, "Body is not JSON.");
                        };
                        let amount = payload.get("amount").cloned().unwrap_or(Value::Null);
                        let filled = |value: Option<&Value>| {
                            value.and_then(Value::as_str).is_some_and(|text| !text.is_empty())
                        };
                        if !filled(amount.get("currency")) || !filled(amount.get("value")) {
                            return mollie_error(
                                StatusCode::BAD_REQUEST,
                                "Refund body is missing a required field.",
                            );
                        }
                        seen.lock().unwrap().push(json!({
                            "path": format!("/v2/payments/{id}/refunds"),
                            "body": payload.clone()
                        }));
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "re_test1",
                                "resource": "refund",
                                "status": "queued",
                                "amount": amount,
                                "paymentId": id
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
}

#[tokio::test]
async fn mollie_checkout_webhook_and_refund_follow_the_documented_shape() {
    let app = app().await;
    let admin = app.admin().await;
    set_base(&app).await;
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    app.stand_in(mollie_stand_in(seen.clone())).await;
    let invoice = bill(&admin, "100").await;
    gateway(
        &admin,
        json!({
            "name": "Mollie",
            "provider": "mollie",
            "is_test_mode": true,
            "api_key": "test_mollie_key"
        }),
    )
    .await;

    let start = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(start.status, 200, "{}", start.json);
    assert_eq!(start.json["success"], true);
    assert_eq!(
        start.json["url"],
        "https://www.mollie.com/checkout/tr_test1"
    );
    assert_eq!(start.json["session_id"], "tr_test1");
    assert_eq!(start.json["gateway"]["provider"], "mollie");
    {
        let requests = seen.lock().unwrap().clone();
        let create = requests
            .iter()
            .find(|r| r["path"] == "/v2/payments")
            .expect("payment request");
        assert_eq!(create["body"]["amount"]["currency"], "EUR");
        assert_eq!(create["body"]["amount"]["value"], "100.00");
        assert_eq!(
            create["body"]["metadata"]["invoice_id"],
            invoice.to_string()
        );
        assert!(
            create["body"]["description"]
                .as_str()
                .unwrap_or("")
                .starts_with("Invoice "),
            "{}",
            create["body"]
        );
    }

    let body = b"id=tr_test1".to_vec();
    let reply = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/mollie/webhook",
        "application/x-www-form-urlencoded",
        vec![],
        body.clone(),
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json, json!({"status": "success"}));
    let inv = admin.get(&format!("/api/v1/invoices/{invoice}")).await.json["invoice"].clone();
    assert_eq!(inv["payment_status"], "fully_paid");
    assert_eq!(inv["status"], "paid");
    let (count, method): (i64, String) = app
        .read(move |r| {
            let count: i64 = r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1 AND reference = 'tr_test1'",
                [invoice],
                |x| x.get(0),
            )?;
            let method: String = r.query_row(
                "SELECT coalesce(method, '') FROM payments WHERE invoice_id = ?1 LIMIT 1",
                [invoice],
                |x| x.get(0),
            )?;
            Ok((count, method))
        })
        .await;
    assert_eq!(count, 1);
    assert_eq!(method, "mollie");

    // The same webhook again counts once.
    let again = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/mollie/webhook",
        "application/x-www-form-urlencoded",
        vec![],
        body,
    )
    .await;
    assert_eq!(again.status, 200, "{}", again.json);
    let count: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 1);

    let missing = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/mollie/webhook",
        "application/x-www-form-urlencoded",
        vec![],
        b"foo=bar".to_vec(),
    )
    .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(
        missing.json["error"],
        "Missing Mollie payment id in webhook body"
    );
    let unknown = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/mollie/webhook",
        "application/x-www-form-urlencoded",
        vec![],
        b"id=tr_missing".to_vec(),
    )
    .await;
    assert_eq!(unknown.status, 400, "{}", unknown.json);
    assert_eq!(unknown.json["error"], "Mollie payment lookup failed (404)");

    let (_, config) = app
        .read(|r| twb_payments::gateway::active_gateway_with_config(r, "mollie"))
        .await
        .expect("mollie gateway");
    let refund = twb_onlinepay::mollie::refund(
        &app.app,
        &config,
        "tr_test1",
        Dec4::parse("25.5").unwrap(),
        "EUR",
        Some("Part back"),
    )
    .await
    .expect("refund");
    assert!(refund.success, "{:?}", refund.message);
    assert_eq!(refund.refund_id.as_deref(), Some("re_test1"));
    {
        let requests = seen.lock().unwrap().clone();
        let call = requests
            .iter()
            .find(|r| r["path"] == "/v2/payments/tr_test1/refunds")
            .expect("refund request");
        assert_eq!(call["body"]["amount"]["value"], "25.50");
        assert_eq!(call["body"]["amount"]["currency"], "EUR");
        assert_eq!(call["body"]["description"], "Part back");
    }
    // The staff refund door refunds the Mollie payment too.
    let payment_id: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM payments WHERE invoice_id = ?1 AND gateway_transaction_id = 'tr_test1'",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    let staff = admin
        .post(
            &format!("/api/v1/payments/{payment_id}/refund"),
            json!({"reason": "Part back"}),
        )
        .await;
    assert_eq!(staff.status, 200, "{}", staff.json);
    assert_eq!(staff.json["payment"]["status"], "refunded");
    {
        let requests = seen.lock().unwrap().clone();
        let calls: Vec<&Value> = requests
            .iter()
            .filter(|r| r["path"] == "/v2/payments/tr_test1/refunds")
            .collect();
        assert!(calls.len() >= 2, "{calls:?}");
        assert!(
            calls
                .iter()
                .any(|c| c["body"]["amount"]["value"] == "100.00"),
            "{calls:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Pay page scope, hidden prices and missing setup
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn pay_page_hides_prices_and_another_persons_bill_is_not_found() {
    let app = app().await;
    let admin = app.admin().await;
    gateway(
        &admin,
        json!({
            "name": "Stripe",
            "provider": "stripe",
            "api_key": "sk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;
    let admin_bill = bill(&admin, "100").await;
    let member = app.member().await;
    assert_eq!(
        member.get(&format!("{PAY}/{admin_bill}/pay")).await.status,
        404
    );
    assert_eq!(
        member
            .post(&format!("{PAY}/{admin_bill}/pay"), json!({}))
            .await
            .status,
        404
    );

    // A person without see_prices makes a bill: they may see it, but not its prices.
    let own_user = app
        .with_permissions(&["create_invoices", "view_all_clients"])
        .await;
    let own = own_user
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }]
            }),
        )
        .await;
    assert_eq!(own.status, 201, "{}", own.json);
    let own_bill = own.json["invoice"]["id"].as_i64().expect("id");
    let page = own_user.get(&format!("{PAY}/{own_bill}/pay")).await;
    assert_eq!(page.status, 200, "{}", page.json);
    assert!(
        page.json["invoice"]["total_amount"].is_null(),
        "{}",
        page.json
    );
    assert!(
        page.json["invoice"]["amount_paid"].is_null(),
        "{}",
        page.json
    );
    assert!(
        page.json["invoice"]["outstanding"].is_null(),
        "{}",
        page.json
    );
    assert_eq!(page.json["invoice"]["currency_code"], "EUR");
    assert_eq!(page.json["gateway"]["provider"], "stripe");
    assert!(page.json["gateway"].get("config").is_none());
}

#[tokio::test]
async fn starting_a_checkout_needs_a_gateway_and_the_office_web_address() {
    let app = app().await;
    let admin = app.admin().await;
    let invoice = bill(&admin, "100").await;

    // No gateway yet.
    let none = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(none.status, 200, "{}", none.json);
    assert_eq!(none.json["success"], false);
    assert_eq!(none.json["message"], "No payment gateway configured");
    let page = admin.get(&format!("{PAY}/{invoice}/pay")).await;
    assert_eq!(page.status, 200, "{}", page.json);
    assert!(page.json["gateway"].is_null());

    // A gateway, but the office has not set its web address.
    gateway(
        &admin,
        json!({
            "name": "Stripe",
            "provider": "stripe",
            "api_key": "sk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;
    let no_base = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(no_base.status, 400, "{}", no_base.json);
    assert!(
        no_base.json["error"]
            .as_str()
            .unwrap_or("")
            .contains("web address"),
        "{}",
        no_base.json
    );

    // A provider without an active gateway answers 404 {"error": "Gateway not found"}.
    let hook = raw(
        &app.anonymous(),
        "/api/v1/payment-gateways/paypal/webhook",
        "application/json",
        vec![],
        b"{}".to_vec(),
    )
    .await;
    assert_eq!(hook.status, 404, "{}", hook.json);
    assert_eq!(hook.json["error"], "Gateway not found");
}

// ---------------------------------------------------------------------------------------------
// Provider error replies
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn provider_error_replies_and_retry_after_are_handled() {
    // Stripe: 429 with Retry-After, 500, and a cut-off 200 body.
    let stripe_app = app().await;
    let admin = stripe_app.admin().await;
    set_base(&stripe_app).await;
    let invoice = bill(&admin, "100").await;
    gateway(
        &admin,
        json!({
            "name": "Stripe",
            "provider": "stripe",
            "api_key": "sk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;
    stripe_app.stand_in(Router::new().route(
        "/v1/checkout/sessions",
        post(|| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", "7")],
                Json(
                    json!({"error": {"type": "rate_limit_error", "message": "Too many requests"}}),
                ),
            )
        }),
    ))
    .await;
    let limited = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(limited.status, 429, "{}", limited.json);
    assert_eq!(limited.json["code"], "rate_limited");
    assert_eq!(
        limited
            .headers
            .get("retry-after")
            .and_then(|value| value.to_str().ok()),
        Some("7")
    );

    stripe_app.stand_in(Router::new().route(
        "/v1/checkout/sessions",
        post(|| async {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(
                    json!({"error": {"type": "api_error", "code": "api_error", "message": "boom"}}),
                ),
            )
        }),
    ))
    .await;
    let failed = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(failed.status, 502, "{}", failed.json);
    assert_eq!(failed.json["code"], "stripe_error");
    assert_eq!(failed.json["error_code"], "api_error");

    stripe_app
        .stand_in(Router::new().route(
            "/v1/checkout/sessions",
            post(|| async { (StatusCode::OK, "not json") }),
        ))
        .await;
    let cut = admin.post(&format!("{PAY}/{invoice}/pay"), json!({})).await;
    assert_eq!(cut.status, 200, "{}", cut.json);
    assert_eq!(cut.json["success"], false);
    assert_eq!(cut.json["message"], "Stripe did not return a checkout URL");

    // PayPal: a refused token, a 422 order, and a 500 on webhook verify.
    let paypal_app = app().await;
    let paypal_admin = paypal_app.admin().await;
    set_base(&paypal_app).await;
    let paypal_bill = bill(&paypal_admin, "100").await;
    gateway(
        &paypal_admin,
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
    paypal_app
        .stand_in(Router::new().route(
            "/v1/oauth2/token",
            post(|| async {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(
                        json!({"name": "AUTHENTICATION_FAILURE", "message": "Invalid credentials"}),
                    ),
                )
            }),
        ))
        .await;
    let refused = paypal_admin
        .post(&format!("{PAY}/{paypal_bill}/pay"), json!({}))
        .await;
    assert_eq!(refused.status, 200, "{}", refused.json);
    assert_eq!(refused.json["success"], false);
    assert_eq!(refused.json["message"], "PayPal credentials not configured");
    paypal_app
        .stand_in(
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
                    post(|| async {
                        (
                            StatusCode::UNPROCESSABLE_ENTITY,
                            Json(json!({
                                "name": "UNPROCESSABLE_ENTITY",
                                "message": "The requested action could not be performed.",
                                "debug_id": "debug-example"
                            })),
                        )
                    }),
                ),
        )
        .await;
    let invalid = paypal_admin
        .post(&format!("{PAY}/{paypal_bill}/pay"), json!({}))
        .await;
    assert_eq!(invalid.status, 200, "{}", invalid.json);
    assert_eq!(invalid.json["success"], false);
    assert_eq!(invalid.json["message"], "Failed to create PayPal order");
    paypal_app
        .stand_in(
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
                    "/v1/notifications/verify-webhook-signature",
                    post(|| async {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({"name": "INTERNAL_SERVER_ERROR", "message": "boom"})),
                        )
                    }),
                ),
        )
        .await;
    let event = json!({
        "id": "WH-ERR-1",
        "event_type": "PAYMENT.CAPTURE.COMPLETED",
        "resource": {
            "id": "CAPERR",
            "custom_id": paypal_bill.to_string(),
            "amount": {"currency_code": "EUR", "value": "100.00"}
        }
    });
    let down = raw(
        &paypal_app.anonymous(),
        "/api/v1/payment-gateways/paypal/webhook",
        "application/json",
        paypal_headers("transmission-err", "SHA256withRSA"),
        event.to_string().into_bytes(),
    )
    .await;
    assert_eq!(down.status, 400, "{}", down.json);
    assert_eq!(down.json["error"], "PayPal verify call failed (500)");

    // Mollie: a 429 on create and a 500 on the webhook payment lookup.
    let mollie_app = app().await;
    let mollie_admin = mollie_app.admin().await;
    set_base(&mollie_app).await;
    let mollie_bill = bill(&mollie_admin, "100").await;
    gateway(
        &mollie_admin,
        json!({
            "name": "Mollie",
            "provider": "mollie",
            "is_test_mode": true,
            "api_key": "test_mollie_key"
        }),
    )
    .await;
    mollie_app
        .stand_in(
            Router::new()
                .route(
                    "/v2/payments",
                    post(|| async { (StatusCode::TOO_MANY_REQUESTS, "slow down") }),
                )
                .route(
                    "/v2/payments/{id}",
                    get(|| async {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({"status": 500, "title": "Internal Server Error"})),
                        )
                    }),
                ),
        )
        .await;
    let limited = mollie_admin
        .post(&format!("{PAY}/{mollie_bill}/pay"), json!({}))
        .await;
    assert_eq!(limited.status, 200, "{}", limited.json);
    assert_eq!(limited.json["success"], false);
    assert_eq!(limited.json["message"], "Mollie error (429): slow down");
    let failed = raw(
        &mollie_app.anonymous(),
        "/api/v1/payment-gateways/mollie/webhook",
        "application/x-www-form-urlencoded",
        vec![],
        b"id=tr_test1".to_vec(),
    )
    .await;
    assert_eq!(failed.status, 400, "{}", failed.json);
    assert_eq!(failed.json["error"], "Mollie payment lookup failed (500)");
}

// ---------------------------------------------------------------------------------------------
// fix20 plan line 73: the private bill link pays without an account.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_private_link_pays_only_that_bill_and_only_its_open_amount() {
    let app = app().await;
    let admin = app.admin().await;
    set_base(&app).await;
    gateway(
        &admin,
        json!({
            "name": "Stripe Test",
            "provider": "stripe",
            "api_key": "sk_test_example",
            "webhook_secret": "whsec_example"
        }),
    )
    .await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    app.stand_in(stripe_stand_in(seen.clone())).await;
    let invoice = bill(&admin, "100").await;
    let other = bill(&admin, "77").await;
    let made = admin
        .post(&format!("/api/v1/invoices/{invoice}/link"), json!({}))
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    let token = made.json["link"]["token"].as_str().unwrap().to_owned();

    let page = app.anonymous().get(&format!("/public/bills/{token}")).await;
    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        page.text().contains("Pay with Stripe Test"),
        "{}",
        page.text()
    );
    assert!(
        page.text()
            .contains(&format!("/api/v1/public/bills/{token}/pay")),
        "{}",
        page.text()
    );

    // A partial payment: only what is open is charged, and the body cannot name another bill.
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET amount_paid = 400000 WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    let paid = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe", "invoice_id": other}),
        )
        .await;
    assert_eq!(paid.status, 200, "{}", paid.json);
    assert_eq!(paid.json["success"], true, "{}", paid.json);
    assert_eq!(
        paid.json["url"].as_str().unwrap_or(""),
        "https://checkout.stripe.com/c/pay/cs_test_1"
    );
    {
        let requests = seen.lock().unwrap().clone();
        let call = requests.last().expect("stripe call");
        assert_eq!(
            call["form"]["metadata[invoice_id]"],
            json!(invoice.to_string())
        );
        assert_eq!(
            call["form"]["line_items[0][price_data][unit_amount]"],
            json!("6000")
        );
    }

    // A paid or void bill is refused.
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'paid', payment_status = 'fully_paid' WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    let paid_again = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(paid_again.status, 409, "{}", paid_again.json);
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'sent', payment_status = 'unpaid', amount_paid = 0 WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'written_off' WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    let void = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(void.status, 409, "{}", void.json);
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'sent' WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;

    // A switched-off link is refused.
    assert_eq!(
        admin
            .delete(&format!("/api/v1/invoices/{invoice}/link"))
            .await
            .status,
        200
    );
    let off = app
        .anonymous()
        .post(
            &format!("/api/v1/public/bills/{token}/pay"),
            json!({"provider": "stripe"}),
        )
        .await;
    assert_eq!(off.status, 404, "{}", off.json);
}
