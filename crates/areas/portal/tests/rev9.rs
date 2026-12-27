//! The faults of review 9 (client session). Each test tries to break one promise of the
//! client portal.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, Reply, TestApp};

const BASE: &str = "/api/v1/client-portal";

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
    TestApp::new(areas()).await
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

async fn make_project(app: &TestApp, client_id: i64, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO projects (name, client_id, status, billable, created_at, updated_at)
             VALUES (?1, ?2, 'active', 1, ?3, ?3)",
            params![name, client_id, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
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

fn cookie_of(reply: &Reply) -> String {
    reply
        .headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|text| {
            text.split(';')
                .next()?
                .strip_prefix("twb_session=")
                .map(str::to_owned)
        })
        .expect("a twb_session cookie")
}

fn with_cookie(app: &TestApp, cookie: &str) -> Client {
    app.anonymous()
        .with_header("cookie", format!("twb_session={cookie}"))
}

/// A native client (clients.portal_username + password) signed in through the portal door.
async fn native_client(app: &TestApp, client_id: i64, username: &str) -> Client {
    let hash = twb_core::auth::hash_password("clientpass1").unwrap();
    let uname = username.to_owned();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = ?1, portal_password_hash = ?2
             WHERE id = ?3",
            params![uname, hash, client_id],
        )?;
        Ok(())
    })
    .await;
    let login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": username, "password": "clientpass1"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    with_cookie(app, &cookie_of(&login))
}

// ---------------------------------------------------------------------------
// Proof 1: portal sign-in for a staff member with portal access skips the second step
// ---------------------------------------------------------------------------
#[tokio::test]
async fn staff_at_the_portal_door_still_need_the_second_step() {
    let app = app().await;
    let _admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let hash = twb_core::auth::hash_password("staffpass123").unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT OR IGNORE INTO roles (name, created_at, updated_at) VALUES ('user', ?1, ?1)",
            [tx.now()],
        )?;
        tx.execute(
            "INSERT INTO users (username, email, role, is_active, password_hash, auth_provider,
                 client_id, client_portal_enabled, portal_only, two_factor_enabled, two_factor_secret,
                 two_factor_confirmed_at, created_at)
             VALUES ('staffportal', 'staffportal@example.test', 'user', 1, ?1, 'local', ?2, 1, 0,
                 1, 'JBSWY3DPEHPK3PXP', ?3, ?3)",
            params![hash, acme, tx.now()],
        )?;
        Ok(())
    })
    .await;

    // The office door asks for the code first and makes no session.
    let core = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "staffportal", "password": "staffpass123"}),
        )
        .await;
    assert_eq!(core.status, 200, "{}", core.json);
    assert_eq!(core.json["second_step"], json!(true), "{}", core.json);
    let set_cookies: Vec<String> = core
        .headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_owned))
        .collect();
    assert!(
        !set_cookies.iter().any(|c| c.contains("twb_session=")),
        "the password alone must not make a session: {set_cookies:?}"
    );

    // The portal door asks for the code too.
    let portal = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "staffportal", "password": "staffpass123"}),
        )
        .await;
    assert_eq!(portal.status, 200, "{}", portal.json);
    assert_eq!(portal.json["second_step"], json!(true), "{}", portal.json);
    assert!(portal.headers.get("set-cookie").is_none(), "no session yet");
}

// ---------------------------------------------------------------------------
fn paypal_capture_stand_in() -> twb_core::axum::Router {
    use twb_core::axum::extract::Path as AxumPath;
    use twb_core::axum::http::{HeaderMap, StatusCode};
    use twb_core::axum::response::IntoResponse;
    use twb_core::axum::routing::{get, post};
    use twb_core::axum::{Json, Router};

    Router::new()
        .route(
            "/v1/oauth2/token",
            post(|| async {
                Json(json!({"access_token": "TOKEN1", "token_type": "Bearer", "expires_in": 3600}))
            }),
        )
        .route(
            "/v2/checkout/orders",
            post(|| async {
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
            }),
        )
        .route(
            "/v2/checkout/orders/{id}/capture",
            post(|AxumPath(id): AxumPath<String>, headers: HeaderMap| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth != "Bearer TOKEN1" || id != "ORDER1" {
                    return (StatusCode::UNAUTHORIZED, Json(json!({"name": "UNAUTHORIZED"})))
                        .into_response();
                }
                (
                    StatusCode::CREATED,
                    Json(json!({
                        "id": "ORDER1",
                        "status": "COMPLETED",
                        "purchase_units": [{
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
            }),
        )
        .route(
            "/v2/checkout/orders/{id}",
            get(|AxumPath(id): AxumPath<String>| async move {
                if id != "ORDER1" {
                    return (StatusCode::NOT_FOUND, Json(json!({"name": "RESOURCE_NOT_FOUND"})))
                        .into_response();
                }
                (StatusCode::OK, Json(json!({"id": "ORDER1", "status": "APPROVED"}))).into_response()
            }),
        )
}

async fn bill_paid_state(app: &TestApp, invoice: i64) -> (String, i64) {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT (SELECT coalesce(payment_status, '') FROM invoices WHERE id = ?1),
                    (SELECT count(*) FROM payments WHERE invoice_id = ?1 AND status = 'completed')",
            [invoice],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )?)
    })
    .await
}

#[tokio::test]
async fn a_payment_return_cannot_book_on_another_clients_bill() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let client_a = native_client(&app, acme, "acme-portal").await;
    app.write(|tx| tx.set_setting("app_base_url", "http://office.test"))
        .await;
    let gateway = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": "PayPal gateway",
                "provider": "paypal",
                "is_test_mode": true,
                "client_id": "client_example",
                "client_secret": "secret_example",
                "webhook_id": "WH_example"
            }),
        )
        .await;
    assert_eq!(gateway.status, 201, "{}", gateway.json);
    let inv_a = make_invoice(&admin, acme).await;
    let inv_b = make_invoice(&admin, bolt).await;
    app.stand_in(paypal_capture_stand_in()).await;

    // Client A starts the checkout of its own bill and gets the PayPal order id.
    let started = client_a
        .post(&format!("{BASE}/invoices/{inv_a}/checkout"), json!({}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true, "{}", started.json);
    let order = started.json["session_id"].as_str().unwrap().to_owned();

    assert_eq!(bill_paid_state(&app, inv_b).await, ("unpaid".to_owned(), 0));
    // Client A sends the return for client B's bill with its own order id.
    let done = client_a
        .get(&format!(
            "{BASE}/payment/success?invoice_id={inv_b}&token={order}"
        ))
        .await;
    let state_b = bill_paid_state(&app, inv_b).await;
    let state_a = bill_paid_state(&app, inv_a).await;
    assert_eq!(done.status, 404, "{}", done.json);
    assert_eq!(state_b, ("unpaid".to_owned(), 0), "nothing on B's bill");
    assert_eq!(state_a, ("unpaid".to_owned(), 0));
}

// ---------------------------------------------------------------------------
// Proof 3: switching the client portal off keeps an already signed-in client in
// ---------------------------------------------------------------------------
#[tokio::test]
async fn switching_the_portal_off_or_archiving_ends_the_client_session() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let client_a = native_client(&app, acme, "acme-portal").await;
    assert_eq!(client_a.get(&format!("{BASE}/profile")).await.status, 200);

    let off = admin
        .put(
            &format!("/api/v1/clients/{acme}"),
            json!({"portal_enabled": false}),
        )
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    let again = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(
        again.status, 401,
        "a new sign-in is refused: {}",
        again.json
    );

    assert_eq!(client_a.get(&format!("{BASE}/profile")).await.status, 401);
    assert_eq!(client_a.get(&format!("{BASE}/invoices")).await.status, 401);

    // Switching the portal on again does not bring the old session back.
    let on = admin
        .put(
            &format!("/api/v1/clients/{acme}"),
            json!({"portal_enabled": true, "portal_username": "acme-portal",
                   "portal_password": "clientpass1"}),
        )
        .await;
    assert_eq!(on.status, 200, "{}", on.json);
    assert_eq!(client_a.get(&format!("{BASE}/profile")).await.status, 401);

    // Archiving ends the session, and activating again does not bring it back.
    let client_b = native_client(&app, acme, "acme-portal").await;
    assert_eq!(client_b.get(&format!("{BASE}/profile")).await.status, 200);
    let arch = admin
        .post(&format!("/api/v1/clients/{acme}/archive"), json!({}))
        .await;
    assert_eq!(arch.status, 200, "{}", arch.json);
    assert_eq!(client_b.get(&format!("{BASE}/profile")).await.status, 401);
    let back = admin
        .post(&format!("/api/v1/clients/{acme}/activate"), json!({}))
        .await;
    assert_eq!(back.status, 200, "{}", back.json);
    assert_eq!(client_b.get(&format!("{BASE}/profile")).await.status, 401);

    // Deleting a client ends the client session and the staff portal link (held).
    let acme3 = make_client(&app, "Acme3").await;
    let client3 = native_client(&app, acme3, "acme3-portal").await;
    let staff3 = app.member().await;
    let staff3_id = staff3.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1, portal_only = 0 WHERE id = ?2",
            params![acme3, staff3_id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(client3.get(&format!("{BASE}/profile")).await.status, 200);
    assert_eq!(staff3.get(&format!("{BASE}/profile")).await.status, 200);
    let del = admin.delete(&format!("/api/v1/clients/{acme3}")).await;
    assert_eq!(del.status, 204, "{}", del.json);
    assert_eq!(client3.get(&format!("{BASE}/profile")).await.status, 401);
    assert_eq!(staff3.get(&format!("{BASE}/profile")).await.status, 403);

    // A staff portal user whose person is switched off is refused (held).
    let acme2 = make_client(&app, "Acme2").await;
    let staff = app.member().await;
    let id = staff.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1, portal_only = 0 WHERE id = ?2",
            params![acme2, id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(staff.get(&format!("{BASE}/profile")).await.status, 200);
    app.write(move |tx| {
        tx.execute("UPDATE users SET is_active = 0 WHERE id = ?1", [id])?;
        Ok(())
    })
    .await;
    assert_eq!(staff.get(&format!("{BASE}/profile")).await.status, 401);
}

// ---------------------------------------------------------------------------
// Proof 4: changing the portal password keeps old client sessions alive
// ---------------------------------------------------------------------------
#[tokio::test]
async fn a_new_portal_password_ends_the_old_client_session() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let client_a = native_client(&app, acme, "acme-portal").await;
    let sent = admin
        .post(
            &format!("/api/v1/clients/{acme}/send-portal-password-email"),
            json!({}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let token: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT password_setup_token FROM clients WHERE id = ?1",
                [acme],
                |x| x.get(0),
            )?)
        })
        .await;
    let set = app
        .anonymous()
        .post(
            &format!("{BASE}/set-password"),
            json!({"token": token, "password": "newpass123", "password_confirm": "newpass123"}),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.json);
    let after = client_a.get(&format!("{BASE}/profile")).await;
    assert_eq!(after.status, 401, "{}", after.json);
    // The token is used up and the old password no longer works (held).
    let reuse = app
        .anonymous()
        .post(
            &format!("{BASE}/set-password"),
            json!({"token": token, "password": "other1234", "password_confirm": "other1234"}),
        )
        .await;
    assert_ne!(reuse.status, 200, "{}", reuse.json);
    let old_login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(old_login.status, 401);
    let new_login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "newpass123"}),
        )
        .await;
    assert_eq!(new_login.status, 200, "{}", new_login.json);
}

// ---------------------------------------------------------------------------
// Proof 5: the portal quote reply carries internal notes and staff names
// ---------------------------------------------------------------------------
#[tokio::test]
async fn client_quote_replies_carry_no_internal_notes_or_staff_names() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let acme = make_client(&app, "Acme").await;
    let client_a = native_client(&app, acme, "acme-portal").await;
    let created = admin
        .post(
            "/api/v1/quotes",
            json!({
                "client_id": acme,
                "title": "Site work",
                "visible_to_client": true,
                "notes": "INTERNAL NOTE: do not show the client, margin 40 percent",
                "coupon_code": "SECRET50",
                "discount_reason": "internal reason",
                "items": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let quote_id = created.json["quote"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE quotes SET approved_by = ?1, rejected_by = ?1, rejection_reason = 'internal rejection note' WHERE id = ?2",
            params![admin_id, quote_id],
        )?;
        Ok(())
    })
    .await;
    let got = client_a
        .get(&format!("/api/v1/client-portal/quotes/{quote_id}"))
        .await;
    assert_eq!(got.status, 200, "{}", got.json);
    let quote = &got.json["quote"];
    let list = client_a.get("/api/v1/client-portal/quotes").await;
    assert_eq!(list.status, 200, "{}", list.json);
    for reply in [quote, &list.json["quotes"][0]] {
        for key in [
            "notes",
            "creator_name",
            "approver_name",
            "rejecter_name",
            "rejection_reason",
            "coupon_code",
            "discount_reason",
            "signed_ip",
            "created_by",
            "template_id",
        ] {
            assert!(
                reply.get(key).is_none(),
                "{key} reaches the client: {reply}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Proof 6: a staff portal user still reads quotes of an archived client
// ---------------------------------------------------------------------------
#[tokio::test]
async fn an_archived_client_closes_quotes_to_staff_with_portal_access() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let created = admin
        .post(
            "/api/v1/quotes",
            json!({
                "client_id": acme,
                "title": "Site work",
                "visible_to_client": true,
                "items": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    // A member of the office with portal access for this client.
    let staff = app.member().await;
    let id = staff.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1, portal_only = 0 WHERE id = ?2",
            params![acme, id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(staff.get("/api/v1/client-portal/quotes").await.status, 200);
    let arch = admin
        .post(&format!("/api/v1/clients/{acme}/archive"), json!({}))
        .await;
    assert_eq!(arch.status, 200, "{}", arch.json);
    let profile = staff.get(&format!("{BASE}/profile")).await;
    let quotes = staff.get("/api/v1/client-portal/quotes").await;
    assert_eq!(profile.status, 403);
    assert_eq!(quotes.status, 403, "{}", quotes.json);
}

// ---------------------------------------------------------------------------
// Proof 7: the old portal API token skips ip_whitelist and the rate limit
// ---------------------------------------------------------------------------
#[tokio::test]
async fn the_old_portal_token_keeps_its_address_list_and_limit() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let acme = make_client(&app, "Acme").await;
    make_project(&app, acme, "Site").await;
    let hash = twb_core::auth::hash_password("clientpass1").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'acme-api', portal_password_hash = ?1 WHERE id = ?2",
            params![hash, acme],
        )?;
        Ok(())
    })
    .await;
    let token = app
        .write(move |tx| {
            let (id, plain) = twb_core::auth::create_api_token(
                tx,
                admin_id,
                "Portal API",
                &["portal:read"],
                None,
            )?;
            tx.execute(
                "UPDATE api_tokens SET client_id = ?1, ip_whitelist = '198.51.100.7' WHERE id = ?2",
                params![acme, id],
            )?;
            Ok(plain)
        })
        .await;
    let bound = app
        .anonymous()
        .with_header("authorization", format!("Bearer {token}"));
    let portal_projects = bound.get("/api/v1/portal/projects").await;
    let core_refusal = bound.get("/api/v1/invoices").await;
    assert_eq!(portal_projects.status, 401, "{}", portal_projects.json);
    assert_eq!(core_refusal.status, 401, "{}", core_refusal.json);

    // The limit of 100 calls a minute holds.
    app.write(move |tx| {
        tx.execute(
            "UPDATE api_tokens SET ip_whitelist = NULL WHERE client_id = ?1",
            [acme],
        )?;
        Ok(())
    })
    .await;
    let (mut ok, mut limited) = (0, 0);
    for _ in 0..105 {
        let reply = bound.get("/api/v1/portal/projects").await;
        if reply.status == 200 {
            ok += 1;
        } else if reply.status == 429 {
            limited += 1;
        }
    }
    assert_eq!((ok, limited), (100, 5));

    // A token whose client portal is off is refused.
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 0, portal_username = NULL, portal_password_hash = NULL WHERE id = ?1",
            [acme],
        )?;
        Ok(())
    })
    .await;
    app.write(|tx| {
        tx.execute("UPDATE api_tokens SET ip_whitelist = NULL", [])?;
        Ok(())
    })
    .await;
    let (_, second) = app
        .write(move |tx| {
            let (id, plain) =
                twb_core::auth::create_api_token(tx, admin_id, "Two", &["portal:read"], None)?;
            tx.execute(
                "UPDATE api_tokens SET client_id = ?1 WHERE id = ?2",
                params![acme, id],
            )?;
            Ok((id, plain))
        })
        .await;
    let other = app
        .anonymous()
        .with_header("authorization", format!("Bearer {second}"));
    assert_eq!(other.get("/api/v1/portal/projects").await.status, 403);
}

// ---------------------------------------------------------------------------
// Proof 8: the client live stream tells only its own client
// ---------------------------------------------------------------------------
type Screen = twb_core::axum::body::BodyDataStream;

async fn heard(screen: &mut Screen) -> Option<String> {
    use tokio_stream::StreamExt;
    match twb_core::tokio::time::timeout(std::time::Duration::from_millis(700), screen.next()).await
    {
        Ok(frame) => Some(String::from_utf8_lossy(&frame?.unwrap()).into_owned()),
        Err(_) => Some(String::new()),
    }
}

async fn notify_client(app: &TestApp, client_id: i64) {
    app.write(move |tx| {
        twb_portal::store::notify(
            tx,
            twb_portal::store::NewNotification {
                client_id,
                kind: "general".to_owned(),
                title: "Notice".to_owned(),
                message: "Hello".to_owned(),
                link_url: None,
                link_text: None,
                metadata: Value::Null,
                send_email: false,
            },
        )?;
        Ok(())
    })
    .await;
    app.anonymous().get("/api/v1/health").await;
}

#[tokio::test]
async fn the_client_live_stream_hears_only_its_own_client() {
    let app = app().await;
    let _admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let a = native_client(&app, acme, "acme-portal").await;
    let b = native_client(&app, bolt, "bolt-portal").await;
    let mut sa = a.stream("/api/v1/client-portal/live").await;
    let mut sb = b.stream("/api/v1/client-portal/live").await;
    twb_core::tokio::time::sleep(std::time::Duration::from_millis(150)).await;

    notify_client(&app, bolt).await;
    let a_heard = heard(&mut sa).await.unwrap_or_default();
    let b_heard = heard(&mut sb).await.unwrap_or_default();
    assert_eq!(a_heard, "", "client A heard client B's event: {a_heard}");
    assert!(
        b_heard.contains("client_notification.created"),
        "client B got its own event: {b_heard}"
    );

    notify_client(&app, acme).await;
    let a_own = heard(&mut sa).await.unwrap_or_default();
    assert!(
        a_own.contains("client_notification.created"),
        "client A got its own event: {a_own}"
    );
    // notify writes two events (the notice and portal.refresh); read the second one.
    let a_refresh = heard(&mut sa).await.unwrap_or_default();
    assert!(
        a_refresh.contains("portal.refresh"),
        "client A refreshes on its own event: {a_refresh}"
    );

    // A client session has no office live stream (closed).
    assert_eq!(a.get("/api/v1/live").await.status, 403);
    // Signing out ends the client stream.
    let out = a.post(&format!("{BASE}/logout"), json!({})).await;
    assert_eq!(out.status, 204, "{}", out.json);
    assert_eq!(
        heard(&mut sa).await,
        None,
        "the client stream ends on sign-out"
    );
}

// ---------------------------------------------------------------------------
// Proof 9: CSRF, cookie flags, session fixing, office password change
// ---------------------------------------------------------------------------
#[tokio::test]
async fn client_cookies_need_the_header_and_office_password_ends_sessions() {
    let app = app().await;
    let _admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let hash = twb_core::auth::hash_password("clientpass1").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'acme-portal', portal_password_hash = ?1 WHERE id = ?2",
            params![hash, acme],
        )?;
        Ok(())
    })
    .await;
    // Sign-in without X-TWB is refused.
    let no_header = app
        .anonymous()
        .without_header("x-twb")
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(no_header.status, 403, "{}", no_header.json);
    assert_eq!(no_header.json["code"], json!("missing_header"));
    let login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    let cookie = cookie_of(&login);
    let set_cookie = login
        .headers
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Lax"), "{set_cookie}");
    assert!(set_cookie.contains("Path=/"), "{set_cookie}");
    let login2 = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "clientpass1"}),
        )
        .await;
    let cookie2 = cookie_of(&login2);
    assert_ne!(cookie, cookie2, "each sign-in makes a new token");
    let session = with_cookie(&app, &cookie);
    let no_csrf = session
        .clone()
        .without_header("x-twb")
        .post(&format!("{BASE}/messages"), json!({"body": "hi"}))
        .await;
    assert_eq!(no_csrf.status, 403, "{}", no_csrf.json);
    assert_eq!(no_csrf.json["code"], json!("missing_header"));
    let ok = session
        .post(&format!("{BASE}/messages"), json!({"body": "hi"}))
        .await;
    assert_eq!(ok.status, 201, "{}", ok.json);
    let out = session.post(&format!("{BASE}/logout"), json!({})).await;
    assert_eq!(out.status, 204);
    assert_eq!(session.get(&format!("{BASE}/profile")).await.status, 401);

    // An office person's password change ends the old office session (held).
    let member = app.member().await;
    let changed = member
        .post(
            "/api/v1/auth/change-password",
            json!({"new_password": "memberpass1", "confirm_password": "memberpass1"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(
        member.get("/api/v1/me").await.status,
        401,
        "old office session after password change"
    );
}

// ---------------------------------------------------------------------------
// Proof 10: another client's ids in path, query and lists on the client doors
// ---------------------------------------------------------------------------
#[tokio::test]
async fn another_clients_ids_give_nothing_on_the_client_doors() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let p_bolt = make_project(&app, bolt, "Bolt Depot").await;
    let _p_acme = make_project(&app, acme, "Acme Site").await;
    let inv_bolt = make_invoice(&admin, bolt).await;
    let inv_acme = make_invoice(&admin, acme).await;
    let q = admin
        .post(
            "/api/v1/quotes",
            json!({
                "client_id": bolt,
                "title": "Bolt secret quote",
                "visible_to_client": true,
                "items": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(q.status, 201, "{}", q.json);
    let q_bolt = q.json["quote"]["id"].as_i64().unwrap();
    let client_a = native_client(&app, acme, "acme-portal").await;

    // Path ids of the other client.
    for path in [
        format!("{BASE}/invoices/{inv_bolt}"),
        format!("{BASE}/invoices/{inv_bolt}/pdf"),
        format!("{BASE}/invoices/{inv_bolt}/pay"),
        format!("{BASE}/projects/{p_bolt}/comments"),
        format!("/api/v1/client-portal/quotes/{q_bolt}"),
    ] {
        let reply = client_a.get(&path).await;
        assert_eq!(
            reply.status, 404,
            "GET {path}: {} {}",
            reply.status, reply.json
        );
    }
    for path in [
        format!("{BASE}/invoices/{inv_bolt}/checkout"),
        format!("{BASE}/projects/{p_bolt}/comments"),
        format!("/api/v1/client-portal/quotes/{q_bolt}/accept"),
        format!("/api/v1/client-portal/quotes/{q_bolt}/sign"),
        format!("/api/v1/client-portal/quotes/{q_bolt}/reject"),
    ] {
        let reply = client_a
            .post(&path, json!({"comment": "x", "signature_data": "data:image/png;base64,AAAA", "reason": "x"}))
            .await;
        assert_eq!(
            reply.status, 404,
            "POST {path}: {} {}",
            reply.status, reply.json
        );
    }

    // Another client's project id in the query of time entries.
    let te = client_a
        .get(&format!("{BASE}/time-entries?project_id={p_bolt}"))
        .await;
    assert_eq!(te.status, 200, "{}", te.json);
    assert_eq!(te.json["time_entries"].as_array().unwrap().len(), 0);
    assert!(!te.text().contains("Bolt Depot"), "{}", te.text());

    // Lists show only the own client.
    for path in [
        format!("{BASE}/invoices"),
        format!("{BASE}/projects"),
        format!("{BASE}/documents"),
        format!("{BASE}/issues"),
        format!("{BASE}/notifications"),
        format!("{BASE}/messages"),
        format!("{BASE}/activity"),
        format!("{BASE}/reports"),
        "/api/v1/client-portal/quotes".to_owned(),
    ] {
        let reply = client_a.get(&path).await;
        assert_eq!(
            reply.status, 200,
            "GET {path}: {} {}",
            reply.status, reply.json
        );
        assert!(
            !reply.text().contains("Bolt Depot"),
            "GET {path} leaked B: {}",
            reply.text()
        );
        assert!(
            !reply.text().contains("Bolt secret quote"),
            "GET {path} leaked B quote"
        );
        assert!(
            !reply.text().contains(&format!("\"id\":{inv_bolt}")),
            "GET {path} leaked B invoice id: {}",
            reply.text()
        );
    }
    // Own invoice still readable.
    assert_eq!(
        client_a
            .get(&format!("{BASE}/invoices/{inv_acme}"))
            .await
            .status,
        200
    );

    // Old portal API token with client_id in the query: own client only.
    let admin_id = admin.user_id;
    let hash = twb_core::auth::hash_password("boltpass123").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'bolt-api', portal_password_hash = ?1 WHERE id = ?2",
            params![hash, bolt],
        )?;
        Ok(())
    })
    .await;
    let token = app
        .write(move |tx| {
            let (id, plain) = twb_core::auth::create_api_token(
                tx,
                admin_id,
                "Acme API",
                &["portal:read", "portal:write"],
                None,
            )?;
            tx.execute(
                "UPDATE api_tokens SET client_id = ?1 WHERE id = ?2",
                params![acme, id],
            )?;
            Ok(plain)
        })
        .await;
    let bound = app
        .anonymous()
        .with_header("authorization", format!("Bearer {token}"));
    for path in [
        format!("/api/v1/portal/projects?client_id={bolt}"),
        format!("/api/v1/portal/invoices?client_id={bolt}"),
        format!("/api/v1/portal/time-entries?client_id={bolt}"),
        format!("/api/v1/portal/documents?client_id={bolt}"),
    ] {
        let reply = bound.get(&path).await;
        assert_eq!(
            reply.status, 200,
            "GET {path}: {} {}",
            reply.status, reply.json
        );
        assert!(
            !reply.text().contains("Bolt"),
            "GET {path} leaked client B: {}",
            reply.text()
        );
    }
    let other_invoice = bound
        .get(&format!(
            "/api/v1/portal/invoices/{inv_bolt}?client_id={bolt}"
        ))
        .await;
    assert_eq!(other_invoice.status, 403, "{}", other_invoice.json);
    // A client_id of another client in the body of the token API is ignored for a bound token.
    let posted = bound
        .post(
            "/api/v1/portal/messages",
            json!({"client_id": bolt, "body": "hello from Acme"}),
        )
        .await;
    assert_eq!(posted.status, 201, "{}", posted.json);
    let owner: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT client_id FROM client_messages WHERE body = 'hello from Acme' ORDER BY id DESC LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(
        owner, acme,
        "the message belongs to the token's client, not the body's"
    );

    // A member of the office with portal access for Acme sees only Acme.
    let staff = app.member().await;
    let staff_id = staff.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1, portal_only = 0 WHERE id = ?2",
            params![acme, staff_id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        staff
            .get(&format!("{BASE}/invoices/{inv_bolt}"))
            .await
            .status,
        404
    );
    let staff_list = staff.get(&format!("{BASE}/invoices")).await;
    assert_eq!(staff_list.status, 200, "{}", staff_list.json);
    assert!(!staff_list.text().contains("Bolt"), "{}", staff_list.text());
    assert_eq!(
        staff
            .get(&format!("{BASE}/invoices/{inv_acme}"))
            .await
            .status,
        200
    );
}

// ---------------------------------------------------------------------------
// F10: an OAuth access token on the old portal API
// ---------------------------------------------------------------------------
#[tokio::test]
async fn the_old_portal_api_takes_an_oauth_access_token() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let acme = make_client(&app, "Acme").await;
    make_project(&app, acme, "Site").await;
    let plain = "tto_0000000000000000000example".to_owned();
    let mac = app
        .read({
            let token = plain.clone();
            move |r| Ok(twb_core::auth::token_hash(r, &token))
        })
        .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO oauth_applications (client_id, name, owner_user_id, redirect_uris,
                 allowed_scopes, grant_types, is_confidential, is_active, created_at, updated_at)
             VALUES ('app', 'app', ?1, '[]', '', '[]', 1, 1, ?2, ?2)",
            params![admin_id, now],
        )?;
        let application = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO oauth_access_tokens (token_hash, token_prefix, application_id, user_id,
                 scopes, expires_at, created_at)
             VALUES (?1, 'tto_0000', ?2, ?3, 'admin:all', '2099-01-01T00:00:00Z', ?4)",
            params![mac, application, admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let oauth = app
        .anonymous()
        .with_header("authorization", format!("Bearer {plain}"));
    let reply = oauth
        .get(&format!("/api/v1/portal/projects?client_id={acme}"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["projects"][0]["name"], json!("Site"));
}

// ---------------------------------------------------------------------------
// Every client door asks the same questions
// ---------------------------------------------------------------------------
async fn staff_of(app: &TestApp, client_id: i64) -> Client {
    let staff = app.member().await;
    let id = staff.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1, portal_only = 0 WHERE id = ?2",
            params![client_id, id],
        )?;
        Ok(())
    })
    .await;
    staff
}

fn client_doors() -> Vec<(String, String)> {
    let described = twb_core::describe::describe(areas()).expect("describe");
    described["routes"]
        .as_array()
        .expect("routes")
        .iter()
        .filter(|route| route["need"] == json!("client"))
        .map(|route| {
            let path = route["path"].as_str().unwrap().replace("{id}", "1");
            (route["method"].as_str().unwrap().to_owned(), path)
        })
        .collect()
}

#[tokio::test]
async fn every_client_door_refuses_staff_of_an_archived_client() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let staff = staff_of(&app, acme).await;
    let arch = admin
        .post(&format!("/api/v1/clients/{acme}/archive"), json!({}))
        .await;
    assert_eq!(arch.status, 200, "{}", arch.json);
    let doors = client_doors();
    assert!(doors.len() > 30, "{}", doors.len());
    for (method, path) in doors {
        let reply = match method.as_str() {
            "GET" => staff.get(&path).await,
            "PUT" => staff.put(&path, json!({})).await,
            "PATCH" => staff.patch(&path, json!({})).await,
            "DELETE" => staff.delete(&path).await,
            _ => staff.post(&path, json!({})).await,
        };
        assert_eq!(reply.status, 403, "{method} {path}: {}", reply.json);
    }
}

// ---------------------------------------------------------------------------
// A portal-only account: its client session ends and is checked like the person
// ---------------------------------------------------------------------------
async fn portal_only_session(app: &TestApp, client_id: i64, name: &str) -> (i64, Client) {
    let hash = twb_core::auth::hash_password("outsider123").unwrap();
    let username = name.to_owned();
    let id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, created_at, is_active) VALUES (?1, ?2, 'user', ?3, 1, 1, ?4, 1)",
                params![username, hash, client_id, tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": name, "password": "outsider123"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    (id, with_cookie(app, &cookie_of(&login)))
}

#[tokio::test]
async fn a_portal_only_session_ends_with_the_persons_rights() {
    let app = app().await;
    // A client with no portal login of its own: the person's switch is what counts.
    let acme = make_client(&app, "Acme").await;
    for (name, change) in [
        ("off1", "UPDATE users SET is_active = 0 WHERE id = ?1"),
        (
            "off2",
            "UPDATE users SET client_portal_enabled = 0 WHERE id = ?1",
        ),
        (
            "off3",
            "UPDATE users SET password_hash = 'changed' WHERE id = ?1",
        ),
        ("off4", "UPDATE users SET client_id = NULL WHERE id = ?1"),
    ] {
        let (id, session) = portal_only_session(&app, acme, name).await;
        let profile = session.get(&format!("{BASE}/profile")).await;
        assert_eq!(profile.status, 200, "{name}: {}", profile.json);
        app.write(move |tx| {
            tx.execute(change, [id])?;
            Ok(())
        })
        .await;
        let after = session.get(&format!("{BASE}/profile")).await;
        assert_eq!(after.status, 401, "{name}: {}", after.json);
    }
}
