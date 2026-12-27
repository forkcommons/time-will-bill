//! fix23: two open checkouts for one bill are not opened twice, and a second confirmed payment
//! is never dropped in silence (review 13 finding 2).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use twb_core::axum::http::StatusCode;
use twb_core::axum::routing::post;
use twb_core::axum::{Json, Router};
use twb_core::serde_json::{Value, json};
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
        tx.set_setting("app_base_url", "https://office.example.test")?;
        Ok(())
    })
    .await;
    app
}

async fn sent_bill(who: &Client, total: &str) -> i64 {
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

fn stripe_stand_in(calls: Arc<AtomicUsize>) -> Router {
    Router::new().route(
        "/v1/checkout/sessions",
        post(move |headers: twb_core::axum::http::HeaderMap, body: String| {
            let calls = calls.clone();
            async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if !auth.starts_with("Basic ") || headers.get("stripe-version").is_none() {
                    return (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({"error": {"type": "invalid_request_error", "message": "Missing authentication or API version."}})),
                    )
                        .into_response();
                }
                let mut form = HashMap::new();
                for (key, value) in url::form_urlencoded::parse(body.as_bytes()) {
                    form.insert(key.into_owned(), value.into_owned());
                }
                let Some(unit_amount) = form
                    .get("line_items[0][price_data][unit_amount]")
                    .and_then(|v| v.parse::<i64>().ok())
                else {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error": {"type": "invalid_request_error", "message": "unit_amount must be an integer."}})),
                    )
                        .into_response();
                };
                let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                (
                    StatusCode::OK,
                    Json(json!({
                        "id": format!("cs_test_{n}"),
                        "object": "checkout.session",
                        "url": format!("https://checkout.stripe.com/c/pay/cs_test_{n}"),
                        "amount_total": unit_amount,
                        "currency": form.get("line_items[0][price_data][currency]").cloned().unwrap_or_default(),
                        "metadata": {"invoice_id": form.get("metadata[invoice_id]").cloned().unwrap_or_default()},
                        "payment_intent": null
                    })),
                )
                    .into_response()
            }
        }),
    )
}

use twb_core::axum::response::IntoResponse;

async fn stripe_event(
    app: &TestApp,
    event: &Value,
    secret: &str,
    timestamp: i64,
) -> twb_core::testing::Reply {
    let body = event.to_string().into_bytes();
    let signature = twb_onlinepay::stripe::sign_for_test(secret, timestamp, &body);
    let client = app
        .anonymous()
        .with_header("stripe-signature", format!("t={timestamp},v1={signature}"));
    client
        .send(
            twb_core::axum::http::Method::POST,
            "/api/v1/payment-gateways/stripe/webhook",
            "application/json",
            body,
        )
        .await
}

#[tokio::test]
async fn two_requests_at_once_reuse_one_open_checkout_and_a_second_confirmed_payment_is_booked() {
    let app = app().await;
    let admin = app.admin().await;
    let calls = Arc::new(AtomicUsize::new(0));
    app.stand_in(stripe_stand_in(calls.clone())).await;
    let made = admin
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
    assert_eq!(made.status, 201, "{}", made.json);
    let invoice = sent_bill(&admin, "100").await;
    let link = admin
        .post(&format!("/api/v1/invoices/{invoice}/link"), json!({}))
        .await;
    assert_eq!(link.status, 200, "{}", link.json);
    let token = link.json["link"]["token"].as_str().unwrap().to_owned();
    let path = format!("/api/v1/public/bills/{token}/pay");

    let first = app.anonymous();
    let second = app.anonymous();
    let (a, b) = tokio::join!(
        first.post(&path, json!({"provider": "stripe"})),
        second.post(&path, json!({"provider": "stripe"})),
    );
    assert_eq!(a.status, 200, "{}", a.json);
    assert_eq!(b.status, 200, "{}", b.json);
    assert_eq!(a.json["success"], true, "{}", a.json);
    assert_eq!(b.json["success"], true, "{}", b.json);
    assert_eq!(a.json["url"], b.json["url"], "{} / {}", a.json, b.json);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "two requests at once opened two gateway checkout sessions"
    );

    // Both gateways confirm a payment for the full amount (for example two open sessions).
    let now = app.read(|r| Ok(r.now().unix())).await;
    let event = |id: &str, intent: &str| {
        json!({
            "id": id,
            "type": "checkout.session.completed",
            "data": {"object": {
                "id": "cs_test_1",
                "amount_total": 10000,
                "currency": "eur",
                "payment_intent": intent,
                "metadata": {"invoice_id": invoice.to_string()}
            }}
        })
    };
    let first_webhook =
        stripe_event(&app, &event("evt_first", "pi_first"), "whsec_example", now).await;
    assert_eq!(first_webhook.status, 200, "{}", first_webhook.json);
    let second_webhook = stripe_event(
        &app,
        &event("evt_second", "pi_second"),
        "whsec_example",
        now,
    )
    .await;
    assert_eq!(
        second_webhook.status, 200,
        "a second confirmed payment must be booked, not refused: {}",
        second_webhook.json
    );
    let bill = admin.get(&format!("/api/v1/invoices/{invoice}")).await;
    assert_eq!(bill.json["invoice"]["amount_paid"], 200, "{}", bill.json);
    assert_eq!(
        bill.json["invoice"]["payment_status"], "overpaid",
        "{}",
        bill.json
    );
    let payments: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1 AND status = 'completed'",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(payments, 2);
}
