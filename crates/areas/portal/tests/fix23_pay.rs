//! fix23: the private bill link pays in a browser from start to end. The button sends the payer to
//! the gateway, the payer comes back, money is booked only after the gateway confirms it (PayPal
//! capture after the bill number check), a signed-in office person or portal client can use the
//! link, and a forged form from another site can do no harm (review 13 findings 6, 7 and 8).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use twb_core::axum::extract::{Path as AxumPath, Query};
use twb_core::axum::http::{HeaderMap, Method, StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json, Router};
use twb_core::http::{Redirects, Request as OutRequest};
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, Reply, TestApp};

const OFFICE: &str = "https://office.example.test";

fn areas() -> Vec<twb_core::Area> {
    vec![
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
    ]
}

async fn app() -> TestApp {
    let app = TestApp::new(areas()).await;
    app.write(|tx| {
        tx.set_setting("app_base_url", OFFICE)?;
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

async fn sent_bill(admin: &Client, client: i64, total: &str) -> i64 {
    let reply = admin
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": client,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": total}]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().expect("id");
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

async fn link_token(admin: &Client, invoice: i64) -> String {
    let made = admin
        .post(&format!("/api/v1/invoices/{invoice}/link"), json!({}))
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    made.json["link"]["token"]
        .as_str()
        .expect("token")
        .to_owned()
}

async fn stripe_gateway(admin: &Client) {
    let reply = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "Stripe Test",
                "provider": "stripe",
                "is_test_mode": true,
                "api_key": "sk_test_example",
                "webhook_secret": "whsec_example"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
}

async fn paypal_gateway(admin: &Client) {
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
}

async fn bill_state(app: &TestApp, invoice: i64) -> (String, Dec4) {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT coalesce(payment_status, ''), coalesce(amount_paid, 0) FROM invoices WHERE id = ?1",
            [invoice],
            |x| Ok((x.get::<_, String>(0)?, x.get::<_, Dec4>(1)?)),
        )?)
    })
    .await
}

async fn payment_count(app: &TestApp, invoice: i64) -> i64 {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT count(*) FROM payments WHERE invoice_id = ?1 AND status = 'completed'",
            [invoice],
            |x| x.get(0),
        )?)
    })
    .await
}

use twb_core::Dec4;

// ---------------------------------------------------------------------------------------------
// A small browser: same-origin requests through the program, gateway pages through the stand-in,
// redirects followed one step at a time, and no JSON allowed to reach the payer.
// ---------------------------------------------------------------------------------------------

#[derive(Debug)]
struct Page {
    status: u16,
    content_type: String,
    location: Option<String>,
    body: Vec<u8>,
}

impl Page {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn page_from_reply(reply: Reply) -> Page {
    let text = |name: &str| {
        reply
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    Page {
        status: reply.status,
        content_type: text("content-type").unwrap_or_default(),
        location: text("location"),
        body: reply.body,
    }
}

fn page_from_out(reply: twb_core::http::Reply) -> Page {
    let find = |name: &str| {
        reply
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let location = find("location");
    Page {
        status: reply.status,
        content_type: find("content-type"),
        location: (!location.is_empty()).then_some(location),
        body: reply.body,
    }
}

fn absolute(url: &str) -> String {
    if url.starts_with("https://") || url.starts_with("http://") {
        url.to_owned()
    } else if url.starts_with('/') {
        format!("{OFFICE}{url}")
    } else {
        format!("{OFFICE}/{url}")
    }
}

fn resolve(current: &str, location: &str) -> String {
    if location.starts_with("https://") || location.starts_with("http://") {
        return location.to_owned();
    }
    if location.starts_with('/') {
        return format!("{OFFICE}{location}");
    }
    let base = current
        .rsplit_once('/')
        .map(|(head, _)| head)
        .unwrap_or(OFFICE);
    format!("{base}/{location}")
}

/// One top-level GET of a browser: the program's own pages through the test client, the gateway's
/// stand-in page through its local address (the office address is never sent there).
async fn step(app: &TestApp, client: &Client, url: &str) -> (String, Page) {
    let url = absolute(url);
    if let Some(path) = url.strip_prefix(OFFICE) {
        let path = if path.is_empty() { "/" } else { path };
        let reply = client.get(path).await;
        (url, page_from_reply(reply))
    } else {
        let request = OutRequest::get(url.clone()).redirects(Redirects::None);
        let reply = app.app.send(request).await.expect("stand-in gateway");
        (url, page_from_out(reply))
    }
}

async fn follow(app: &TestApp, client: &Client, start: &str) -> Vec<(String, Page)> {
    let mut url = absolute(start);
    let mut seen = Vec::new();
    for _ in 0..12 {
        let (at, page) = step(app, client, &url).await;
        let status = page.status;
        let location = page.location.clone();
        seen.push((at.clone(), page));
        if matches!(status, 301 | 302 | 303 | 307 | 308)
            && let Some(location) = location
        {
            url = resolve(&at, &location);
            continue;
        }
        break;
    }
    seen
}

fn assert_no_json_shown(navs: &[(String, Page)]) {
    for (url, page) in navs {
        let content_type = page.content_type.to_ascii_lowercase();
        assert!(
            !content_type.contains("json"),
            "the payer was shown JSON at {url}: {}",
            page.text()
        );
        if (200..300).contains(&page.status) && !page.body.is_empty() {
            assert!(
                content_type.contains("text/html"),
                "the payer was shown {content_type} at {url}: {}",
                page.text()
            );
        }
    }
}

fn assert_html(page: &Page, what: &str) {
    assert_eq!(page.status, 200, "{what}: status {}", page.status);
    assert!(
        page.content_type.to_ascii_lowercase().contains("text/html"),
        "{what}: content type {}",
        page.content_type
    );
    let text = page.text();
    assert!(
        text.trim_start().starts_with('<'),
        "{what}: not an HTML page: {text}"
    );
}

fn browser_client(client: &Client) -> Client {
    client.clone().with_header(
        "accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    )
}

/// What the page script does when the payer clicks a Pay button: a same-origin form POST with the
/// `X-TWB` header, then it reads `url` and goes there.
async fn script_pay(client: &Client, link: &str, provider: &str) -> Reply {
    let client = client
        .clone()
        .without_header("x-twb")
        .without_header("accept")
        .with_header("x-twb", "1")
        .with_header("accept", "application/json");
    client
        .send(
            Method::POST,
            &format!("/api/v1/public/bills/{link}/pay"),
            "application/x-www-form-urlencoded",
            format!("provider={provider}").into_bytes(),
        )
        .await
}

// ---------------------------------------------------------------------------------------------
// Stripe stand-in: creates a session, then the "payer pays" by a redirect to success_url.
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct StripeState {
    sessions: AtomicUsize,
    seen: Mutex<Vec<Value>>,
    success_url: Mutex<Option<String>>,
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
                            return stripe_error("Missing authentication or API version.");
                        }
                        let form = parse_form(&body);
                        for key in [
                            "mode",
                            "success_url",
                            "cancel_url",
                            "line_items[0][price_data][currency]",
                            "line_items[0][price_data][product_data][name]",
                            "line_items[0][price_data][unit_amount]",
                            "line_items[0][quantity]",
                            "metadata[invoice_id]",
                        ] {
                            if form.get(key).is_none_or(|value| value.is_empty()) {
                                return stripe_error(&format!("Missing required param: {key}."));
                            }
                        }
                        let Ok(unit_amount) =
                            form["line_items[0][price_data][unit_amount]"].parse::<i64>()
                        else {
                            return stripe_error("unit_amount must be an integer.");
                        };
                        if unit_amount <= 0 {
                            return stripe_error("unit_amount must be positive.");
                        }
                        let n = state.sessions.fetch_add(1, Ordering::SeqCst) + 1;
                        state.seen.lock().unwrap().push(json!({
                            "path": "/v1/checkout/sessions",
                            "form": form.clone(),
                            "unit_amount": unit_amount,
                        }));
                        *state.success_url.lock().unwrap() = Some(form["success_url"].clone());
                        let id = format!("cs_test_{n}");
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": id,
                                "object": "checkout.session",
                                "url": format!("https://checkout.stripe.com/c/pay/{id}"),
                                "amount_total": unit_amount,
                                "currency": form["line_items[0][price_data][currency]"],
                                "metadata": {"invoice_id": form["metadata[invoice_id]"]},
                                "payment_intent": null
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/c/pay/{id}",
            get({
                let state = state.clone();
                move |AxumPath(id): AxumPath<String>| {
                    let state = state.clone();
                    async move {
                        let Some(success) = state.success_url.lock().unwrap().clone() else {
                            return (StatusCode::NOT_FOUND, "No session").into_response();
                        };
                        let _ = id;
                        // The payer paid: the gateway sends the browser to success_url.
                        (StatusCode::FOUND, [(header::LOCATION, success)]).into_response()
                    }
                }
            }),
        )
}

fn stripe_error(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error": {"type": "invalid_request_error", "code": "parameter_missing", "message": message}
        })),
    )
        .into_response()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        b'A'..=b'F' => Some(b - b'A' + 10),
                        _ => None,
                    }
                };
                if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push(h * 16 + l);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_form(body: &str) -> HashMap<String, String> {
    body.split('&')
        .filter(|part| !part.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect()
}

async fn stripe_event(app: &TestApp, event: &Value, secret: &str, timestamp: i64) -> Reply {
    let body = event.to_string().into_bytes();
    let signature = twb_onlinepay::stripe::sign_for_test(secret, timestamp, &body);
    let client = app
        .anonymous()
        .with_header("stripe-signature", format!("t={timestamp},v1={signature}"));
    client
        .send(
            Method::POST,
            "/api/v1/payment-gateways/stripe/webhook",
            "application/json",
            body,
        )
        .await
}

#[tokio::test]
async fn the_private_link_pays_in_a_browser_with_stripe_and_books_only_after_the_signed_webhook() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app, "Acme").await;
    let state = Arc::new(StripeState::default());
    app.stand_in(stripe_stand_in(state.clone())).await;
    stripe_gateway(&admin).await;
    let invoice = sent_bill(&admin, client, "100").await;
    let token = link_token(&admin, invoice).await;

    let anon = browser_client(&app.anonymous());
    let page = anon.get(&format!("/public/bills/{token}")).await;
    assert_eq!(page.status, 200, "{}", page.text());
    let html = page.text();
    assert!(html.contains("Pay with Stripe Test"), "{html}");
    assert!(html.contains("method=post"), "{html}");
    assert!(
        html.contains(&format!("/api/v1/public/bills/{token}/pay")),
        "{html}"
    );
    assert!(
        html.contains("src=\"/public/bill.js\"") || html.contains("src=/public/bill.js"),
        "the page has no script that sends the payer to the gateway: {html}"
    );

    let script = app.anonymous().get("/public/bill.js").await;
    assert_eq!(script.status, 200, "{}", script.text());
    assert!(
        script
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("javascript"),
        "the script has the wrong type"
    );
    let js = script.text();
    assert!(
        js.contains("X-TWB"),
        "the script does not send the header: {js}"
    );
    assert!(
        js.contains("fetch"),
        "the script does not post the form: {js}"
    );
    assert!(
        js.contains("location"),
        "the script does not go to the gateway: {js}"
    );

    // A plain form post from a visitor without a session is sent on by a redirect, not shown as JSON.
    let plain = app
        .anonymous()
        .without_header("x-twb")
        .with_header("accept", "text/html,application/xhtml+xml");
    let fallback = plain
        .send(
            Method::POST,
            &format!("/api/v1/public/bills/{token}/pay"),
            "application/x-www-form-urlencoded",
            b"provider=stripe".to_vec(),
        )
        .await;
    assert_eq!(fallback.status, 303, "{}", fallback.text());
    let gateway_url = fallback
        .headers
        .get("location")
        .and_then(|v| v.to_str().ok())
        .expect("a redirect to the gateway")
        .to_owned();
    assert!(
        gateway_url.starts_with("https://checkout.stripe.com/"),
        "{gateway_url}"
    );
    assert!(
        !fallback
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("json"),
        "the browser was shown JSON"
    );

    // The page script: form post with X-TWB, read url, go there. The same open session is reused.
    let started = script_pay(&app.anonymous(), &token, "stripe").await;
    assert_eq!(started.status, 200, "{}", started.text());
    assert_eq!(started.json["success"], true, "{}", started.json);
    let checkout_url = started.json["url"].as_str().expect("url").to_owned();
    assert_eq!(checkout_url, gateway_url);
    assert_eq!(
        state.sessions.load(Ordering::SeqCst),
        1,
        "one bill opened two checkout sessions"
    );
    {
        let seen = state.seen.lock().unwrap().clone();
        let form = &seen.last().expect("stripe request")["form"];
        assert_eq!(
            form["success_url"],
            format!("{OFFICE}/public/bills/{token}/return"),
            "the return address must come back to the private link"
        );
        assert_eq!(form["metadata[invoice_id]"], json!(invoice.to_string()));
    }

    // The browser goes to the gateway, pays, and comes back through the return door to the page.
    let navs = follow(&app, &anon, &checkout_url).await;
    assert_no_json_shown(&navs);
    let (_, last) = navs.last().expect("a final page");
    assert_html(last, "the private bill page after the gateway");
    assert_eq!(
        bill_state(&app, invoice).await,
        ("unpaid".to_owned(), Dec4::ZERO),
        "money was booked before the gateway confirmed it"
    );
    assert_eq!(payment_count(&app, invoice).await, 0);

    // Stripe confirms by signed webhook: now the money is booked once.
    let now = app.read(|r| Ok(r.now().unix())).await;
    let event = json!({
        "id": "evt_browser_1",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_test_1",
            "amount_total": 10000,
            "currency": "eur",
            "payment_intent": "pi_browser_1",
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    });
    let confirmed = stripe_event(&app, &event, "whsec_example", now).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.json);
    assert_eq!(
        bill_state(&app, invoice).await,
        ("fully_paid".to_owned(), Dec4::parse("100").unwrap())
    );
    assert_eq!(payment_count(&app, invoice).await, 1);
}

// ---------------------------------------------------------------------------------------------
// PayPal stand-in: OAuth token, create order, approval page redirecting back with token, show
// and capture.
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct PaypalState {
    return_url: Option<String>,
    shown_invoice: Option<String>,
    amount_value: String,
    amount_currency: String,
    captures: usize,
    orders: usize,
}

fn paypal_stand_in(state: Arc<Mutex<PaypalState>>) -> Router {
    Router::new()
        .route(
            "/v1/oauth2/token",
            post(|| async {
                Json(json!({"access_token": "TOKEN1", "token_type": "Bearer", "expires_in": 32400}))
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
                            != "Bearer TOKEN1"
                        {
                            return (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"name": "UNAUTHENTICATED", "message": "Invalid token."})),
                            )
                                .into_response();
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({"name": "INVALID_REQUEST", "message": "Body is not JSON."})),
                            )
                                .into_response();
                        };
                        let unit = payload
                            .get("purchase_units")
                            .and_then(Value::as_array)
                            .and_then(|units| units.first())
                            .cloned()
                            .unwrap_or(Value::Null);
                        let context = payload
                            .get("payment_source")
                            .and_then(|s| s.get("paypal"))
                            .and_then(|p| p.get("experience_context"))
                            .cloned()
                            .unwrap_or(Value::Null);
                        let filled = |value: Option<&Value>| {
                            value.and_then(Value::as_str).is_some_and(|t| !t.is_empty())
                        };
                        let invoice_id = unit
                            .get("custom_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let return_url = context
                            .get("return_url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        if payload["intent"] != "CAPTURE"
                            || !filled(unit.get("custom_id"))
                            || !filled(unit.get("reference_id"))
                            || !filled(unit.get("amount").and_then(|a| a.get("currency_code")))
                            || !filled(unit.get("amount").and_then(|a| a.get("value")))
                            || !filled(context.get("return_url"))
                            || !filled(context.get("cancel_url"))
                            || context["user_action"] != "PAY_NOW"
                        {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({"name": "INVALID_REQUEST", "message": "Order body is missing a required field."})),
                            )
                                .into_response();
                        }
                        let mut guard = state.lock().unwrap();
                        guard.return_url = Some(return_url);
                        guard.shown_invoice = Some(invoice_id);
                        guard.amount_currency = unit["amount"]["currency_code"]
                            .as_str()
                            .unwrap_or("EUR")
                            .to_owned();
                        guard.amount_value = unit["amount"]["value"]
                            .as_str()
                            .unwrap_or("0")
                            .to_owned();
                        guard.orders += 1;
                        drop(guard);
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "ORDER1",
                                "status": "PAYER_ACTION_REQUIRED",
                                "links": [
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
            "/checkoutnow",
            get({
                let state = state.clone();
                move |Query(query): Query<HashMap<String, String>>| {
                    let state = state.clone();
                    async move {
                        if query.get("token").map(String::as_str) != Some("ORDER1") {
                            return (StatusCode::NOT_FOUND, "No order").into_response();
                        }
                        let return_url = state
                            .lock()
                            .unwrap()
                            .return_url
                            .clone()
                            .unwrap_or_default();
                        let sep = if return_url.contains('?') { '&' } else { '?' };
                        let target = format!("{return_url}{sep}token=ORDER1&PayerID=PAYER1");
                        (StatusCode::FOUND, [(header::LOCATION, target)]).into_response()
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
                            != "Bearer TOKEN1"
                        {
                            return (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"name": "UNAUTHENTICATED"})),
                            )
                                .into_response();
                        }
                        if id != "ORDER1" {
                            return (
                                StatusCode::NOT_FOUND,
                                Json(json!({"name": "RESOURCE_NOT_FOUND"})),
                            )
                                .into_response();
                        }
                        let invoice = state
                            .lock()
                            .unwrap()
                            .shown_invoice
                            .clone()
                            .unwrap_or_default();
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": "ORDER1",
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
                            != "Bearer TOKEN1"
                        {
                            return (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"name": "UNAUTHENTICATED"})),
                            )
                                .into_response();
                        }
                        if id != "ORDER1" {
                            return (
                                StatusCode::NOT_FOUND,
                                Json(json!({"name": "RESOURCE_NOT_FOUND"})),
                            )
                                .into_response();
                        }
                        let mut guard = state.lock().unwrap();
                        guard.captures += 1;
                        let invoice = guard.shown_invoice.clone().unwrap_or_default();
                        let value = guard.amount_value.clone();
                        let currency = guard.amount_currency.clone();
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
                                        "status": "COMPLETED",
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
async fn the_private_link_pays_in_a_browser_with_paypal_and_captures_only_the_linked_bill() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app, "Acme").await;
    let state = Arc::new(Mutex::new(PaypalState::default()));
    app.stand_in(paypal_stand_in(state.clone())).await;
    paypal_gateway(&admin).await;
    let invoice = sent_bill(&admin, client, "100").await;
    let token = link_token(&admin, invoice).await;

    let anon = browser_client(&app.anonymous());
    let page = anon.get(&format!("/public/bills/{token}")).await;
    assert_eq!(page.status, 200, "{}", page.text());
    let html = page.text();
    assert!(html.contains("Pay with PayPal Test"), "{html}");
    assert!(
        html.contains("src=\"/public/bill.js\"") || html.contains("src=/public/bill.js"),
        "{html}"
    );

    let started = script_pay(&app.anonymous(), &token, "paypal").await;
    assert_eq!(started.status, 200, "{}", started.text());
    assert_eq!(started.json["success"], true, "{}", started.json);
    let approve_url = started.json["url"].as_str().expect("url").to_owned();
    assert_eq!(
        approve_url,
        "https://www.sandbox.paypal.com/checkoutnow?token=ORDER1"
    );
    assert_eq!(
        bill_state(&app, invoice).await,
        ("unpaid".to_owned(), Dec4::ZERO)
    );
    assert_eq!(state.lock().unwrap().captures, 0);

    // Payer approves at PayPal: the browser lands on the return door with token and PayerID.
    let (at_gateway, gateway_page) = step(&app, &anon, &approve_url).await;
    assert_eq!(gateway_page.status, 302, "{}", gateway_page.text());
    let return_at = resolve(&at_gateway, gateway_page.location.as_deref().unwrap_or(""));
    assert!(
        return_at.starts_with(&format!("{OFFICE}/public/bills/{token}/return")),
        "{return_at}"
    );
    assert_eq!(
        bill_state(&app, invoice).await,
        ("unpaid".to_owned(), Dec4::ZERO),
        "approval alone must not book money"
    );

    // The order says it belongs to another bill: no capture, nothing booked.
    state.lock().unwrap().shown_invoice = Some((invoice + 1).to_string());
    let navs = follow(&app, &anon, &return_at).await;
    assert_no_json_shown(&navs);
    assert_eq!(
        state.lock().unwrap().captures,
        0,
        "captured an order whose bill number did not match"
    );
    assert_eq!(
        bill_state(&app, invoice).await,
        ("unpaid".to_owned(), Dec4::ZERO)
    );
    assert_eq!(payment_count(&app, invoice).await, 0);
    let (_, last) = navs.last().expect("a final page");
    assert_html(last, "the private bill page after a refused capture");

    // The right bill: the return door captures and books it, then the page shows the paid bill.
    state.lock().unwrap().shown_invoice = Some(invoice.to_string());
    let navs = follow(&app, &anon, &return_at).await;
    assert_no_json_shown(&navs);
    assert_eq!(state.lock().unwrap().captures, 1);
    assert_eq!(
        bill_state(&app, invoice).await,
        ("fully_paid".to_owned(), Dec4::parse("100").unwrap())
    );
    assert_eq!(payment_count(&app, invoice).await, 1);
    let (_, last) = navs.last().expect("a final page");
    assert_html(last, "the private bill page after PayPal capture");
}

// ---------------------------------------------------------------------------------------------
// Signed-in office person and portal client, and a forged form from another site.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_signed_in_office_person_and_a_portal_client_can_use_the_private_link_and_forged_forms_cannot()
 {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app, "Acme").await;
    let state = Arc::new(StripeState::default());
    app.stand_in(stripe_stand_in(state.clone())).await;
    stripe_gateway(&admin).await;

    // Office person.
    let invoice = sent_bill(&admin, client, "100").await;
    let token = link_token(&admin, invoice).await;
    let office_browser = browser_client(&admin);
    let page = office_browser.get(&format!("/public/bills/{token}")).await;
    assert_eq!(page.status, 200, "{}", page.text());
    assert_html(
        &page_from_reply(page),
        "the private page for an office person",
    );
    let json = admin.get(&format!("/api/v1/public/bills/{token}")).await;
    assert_eq!(json.status, 200, "{}", json.json);
    let pdf = admin
        .get(&format!("/api/v1/public/bills/{token}/pdf"))
        .await;
    assert_eq!(pdf.status, 200, "{}", pdf.text());

    // A forged plain form from another site: the session cookie is sent, but no X-TWB header.
    let forged = admin
        .clone()
        .without_header("x-twb")
        .with_header("accept", "text/html,application/xhtml+xml");
    let attack = forged
        .send(
            Method::POST,
            &format!("/api/v1/public/bills/{token}/pay"),
            "application/x-www-form-urlencoded",
            b"provider=stripe".to_vec(),
        )
        .await;
    assert_eq!(attack.status, 403, "{}", attack.text());
    assert_eq!(attack.json["code"], "missing_header", "{}", attack.json);
    assert_eq!(
        state.sessions.load(Ordering::SeqCst),
        0,
        "a forged form started a checkout session"
    );

    // The page script sends X-TWB, so the office person can pay through the link.
    let started = script_pay(&admin, &token, "stripe").await;
    assert_eq!(started.status, 200, "{}", started.text());
    assert_eq!(started.json["success"], true, "{}", started.json);
    let checkout_url = started.json["url"].as_str().expect("url").to_owned();
    let navs = follow(&app, &office_browser, &checkout_url).await;
    assert_no_json_shown(&navs);
    let (_, last) = navs.last().expect("final page");
    assert_html(
        last,
        "the private bill page for the office person after checkout",
    );
    assert_eq!(state.sessions.load(Ordering::SeqCst), 1);

    // Portal client.
    let invoice2 = sent_bill(&admin, client, "50").await;
    let token2 = link_token(&admin, invoice2).await;
    let hash = twb_core::auth::hash_password("clientpass1").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'acme',
                 portal_password_hash = ?1 WHERE id = ?2",
            params![hash, client],
        )?;
        Ok(())
    })
    .await;
    let login = app
        .anonymous()
        .post(
            "/api/v1/client-portal/login",
            json!({"username": "acme", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    let cookie = login
        .headers
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|text| text.split(';').next())
        .expect("a session cookie")
        .to_owned();
    let portal = app
        .anonymous()
        .without_header("x-twb")
        .with_header("cookie", cookie);
    let portal_browser = browser_client(&portal);
    let page = portal_browser.get(&format!("/public/bills/{token2}")).await;
    assert_eq!(page.status, 200, "{}", page.text());
    assert_html(
        &page_from_reply(page),
        "the private page for a portal client",
    );
    let json = portal.get(&format!("/api/v1/public/bills/{token2}")).await;
    assert_eq!(json.status, 200, "{}", json.json);
    let pdf = portal
        .get(&format!("/api/v1/public/bills/{token2}/pdf"))
        .await;
    assert_eq!(pdf.status, 200, "{}", pdf.text());
    let forged_portal = portal
        .clone()
        .with_header("accept", "text/html,application/xhtml+xml");
    let attack = forged_portal
        .send(
            Method::POST,
            &format!("/api/v1/public/bills/{token2}/pay"),
            "application/x-www-form-urlencoded",
            b"provider=stripe".to_vec(),
        )
        .await;
    assert_eq!(attack.status, 403, "{}", attack.text());
    assert_eq!(attack.json["code"], "missing_header", "{}", attack.json);
    let started = script_pay(&portal, &token2, "stripe").await;
    assert_eq!(started.status, 200, "{}", started.text());
    assert_eq!(started.json["success"], true, "{}", started.json);
    assert_eq!(state.sessions.load(Ordering::SeqCst), 2);

    // A client portal API key is a client identity too, and the token link works for it.
    let admin_id = admin.user_id;
    let (token_id, plain) = app
        .write(move |tx| {
            twb_core::auth::create_api_token(tx, admin_id, "key", &["read:invoices"], None)
        })
        .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE api_tokens SET client_id = ?1 WHERE id = ?2",
            params![client, token_id],
        )?;
        Ok(())
    })
    .await;
    let key = app
        .anonymous()
        .without_header("x-twb")
        .with_header("authorization", format!("Bearer {plain}"));
    let by_key = key.get(&format!("/api/v1/public/bills/{token2}")).await;
    assert_eq!(by_key.status, 200, "{}", by_key.json);
}
