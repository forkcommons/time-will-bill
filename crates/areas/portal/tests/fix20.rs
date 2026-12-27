//! fix20: the portal person keeps the taxables and paid sums of its client's own papers, and a
//! real client login downloads a visible quote attachment.

use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::json;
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

#[tokio::test]
async fn a_portal_person_keeps_taxable_and_paid_of_the_clients_own_bill_and_report() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app, "Acme").await;
    let created = admin
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": client,
                "tax_rate": "21",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let bill = created.json["invoice"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET amount_paid = total_amount, payment_status = 'fully_paid', status = 'paid' WHERE id = ?1",
            [bill],
        )?;
        Ok(())
    })
    .await;
    let person = app.member().await;
    let pid = person.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1 WHERE id = ?2",
            params![client, pid],
        )?;
        Ok(())
    })
    .await;
    let detail = person.get(&format!("{BASE}/invoices/{bill}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["invoice"]["subtotal"].as_f64(), Some(100.0));
    assert_eq!(
        detail.json["invoice"]["tax_lines"][0]["taxable"].as_f64(),
        Some(100.0),
        "{}",
        detail.json
    );
    let report = person.get(&format!("{BASE}/reports")).await;
    assert_eq!(report.status, 200, "{}", report.json);
    assert_eq!(
        report.json["invoice_summary"]["total"].as_f64(),
        Some(121.0),
        "{}",
        report.json
    );
    assert_eq!(
        report.json["invoice_summary"]["paid_amount"].as_f64(),
        Some(121.0),
        "{}",
        report.json
    );
}

#[tokio::test]
async fn a_client_portal_login_downloads_a_visible_quote_attachment() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app, "Acme").await;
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
    let quote = admin
        .post(
            "/api/v1/quotes",
            json!({"client_id": client, "title": "Plan", "visible_to_client": true,
                   "items": [{"description": "Design", "quantity": 1, "unit_price": 100}]}),
        )
        .await;
    assert_eq!(quote.status, 201, "{}", quote.json);
    let quote_id = quote.json["quote"]["id"].as_i64().unwrap();
    let boundary = "----twbfix20";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"is_visible_to_client\"\r\n\r\ntrue\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"plan.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 body\r\n--{boundary}--\r\n"
    );
    let added = admin
        .send(
            Method::POST,
            &format!("/api/v1/quotes/{quote_id}/attachments"),
            &format!("multipart/form-data; boundary={boundary}"),
            body.into_bytes(),
        )
        .await;
    assert_eq!(added.status, 201, "{}", added.json);
    let file = added.json["attachment"]["id"].as_i64().unwrap();
    let path = format!("/api/v1/quotes/attachments/{file}/download");
    let login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);
    let who = with_cookie(&app, &cookie_of(&login));
    let seen = who.get(&format!("{BASE}/quotes/{quote_id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(
        seen.json["attachments"][0]["download_url"],
        format!("/api/v1/quotes/attachments/{file}/download"),
        "{}",
        seen.json
    );
    let got = who.get(&path).await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert!(got.body.starts_with(b"%PDF"));
    // Another client does not get it.
    let other = make_client(&app, "Other").await;
    let other_hash = twb_core::auth::hash_password("clientpass2").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'other',
                 portal_password_hash = ?1 WHERE id = ?2",
            params![other_hash, other],
        )?;
        Ok(())
    })
    .await;
    let other_login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "other", "password": "clientpass2"}),
        )
        .await;
    let other_who = with_cookie(&app, &cookie_of(&other_login));
    assert_eq!(other_who.get(&path).await.status, 404);
}
