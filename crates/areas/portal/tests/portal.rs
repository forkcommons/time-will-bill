//! The client portal through the real doors. Clock: 2026-03-04 10:00 UTC, EUR.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/client-portal";

async fn app() -> TestApp {
    TestApp::new(vec![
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
    .await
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

async fn make_project(app: &TestApp, client_id: i64, name: &str, status: &str) -> i64 {
    let (name, status) = (name.to_owned(), status.to_owned());
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO projects (name, client_id, status, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?4)",
            params![name, client_id, status, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

/// A signed-in person who belongs to this client (the core user session).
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

fn session_cookie(reply: &twb_core::testing::Reply) -> String {
    reply
        .headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|text| {
            let first = text.split(';').next()?;
            first
                .starts_with("twb_session=")
                .then(|| first.trim_start_matches("twb_session=").to_owned())
        })
        .expect("a session cookie")
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

#[tokio::test]
async fn a_client_sees_own_data_and_never_another_clients() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let p_acme = make_project(&app, acme, "Site", "active").await;
    let p_bolt = make_project(&app, bolt, "Depot", "active").await;
    let a = portal_user(&app, acme).await;
    let b = portal_user(&app, bolt).await;
    let member = app.member().await;
    let admin = app.admin().await;

    let inv = admin
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": acme,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(inv.status, 201, "{}", inv.json);
    let invoice_id = inv.json["invoice"]["id"].as_i64().unwrap();
    // The member is not a portal user.
    assert_eq!(member.get(&format!("{BASE}/profile")).await.status, 403);
    assert_eq!(
        app.anonymous().get(&format!("{BASE}/profile")).await.status,
        401
    );

    let profile = a.get(&format!("{BASE}/profile")).await;
    assert_eq!(profile.status, 200, "{}", profile.json);
    assert_eq!(profile.json["client"]["name"], "Acme");

    let projects = a.get(&format!("{BASE}/projects")).await;
    assert_eq!(projects.status, 200, "{}", projects.json);
    assert_eq!(projects.json["projects"].as_array().unwrap().len(), 1);
    assert_eq!(projects.json["projects"][0]["name"], "Site");
    assert_eq!(
        b.get(&format!("{BASE}/projects")).await.json["projects"][0]["name"],
        "Depot"
    );

    let invoices = a.get(&format!("{BASE}/invoices")).await;
    assert_eq!(invoices.status, 200, "{}", invoices.json);
    assert_eq!(invoices.json["invoices"].as_array().unwrap().len(), 1);
    assert_eq!(invoices.json["invoices"][0]["total_amount"], json!(100));
    assert_eq!(
        b.get(&format!("{BASE}/invoices")).await.json["invoices"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let detail = a.get(&format!("{BASE}/invoices/{invoice_id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["invoice"]["total_amount"], json!(100));
    assert_eq!(detail.json["invoice"]["items"][0]["unit_price"], json!(100));
    assert_eq!(
        b.get(&format!("{BASE}/invoices/{invoice_id}")).await.status,
        404
    );
    assert_eq!(
        b.get(&format!("{BASE}/invoices/{invoice_id}/pdf"))
            .await
            .status,
        404
    );

    // Direct database rows of the other client's project never show up.
    assert_ne!(p_acme, p_bolt);
    let b_projects = b.get(&format!("{BASE}/projects")).await;
    assert!(!b_projects.json.to_string().contains("Site"));
}

#[tokio::test]
async fn portal_login_works_for_a_portal_user_and_a_native_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    make_project(&app, acme, "Site", "active").await;
    // A user account with portal access and a password.
    let hash = twb_core::auth::hash_password("password123").unwrap();
    let username = "portaluser";
    let user_id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, created_at, is_active) VALUES (?1, ?2, 'user', ?3, 1, 0, ?4, 1)",
                params![username, hash, acme, tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let wrong = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "portaluser", "password": "nope"}),
        )
        .await;
    assert_eq!(wrong.status, 401, "{}", wrong.json);
    let ok = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "PORTALUSER", "password": "password123"}),
        )
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    assert_eq!(ok.json["ok"], true);
    assert_eq!(ok.json["client"]["name"], "Acme");
    let cookie = session_cookie(&ok);
    let logged_in = app
        .anonymous()
        .with_header("cookie", format!("twb_session={cookie}"));
    let me = logged_in.get("/api/v1/me").await;
    assert_eq!(me.status, 200, "{}", me.json);
    assert_eq!(me.json["user"]["id"], user_id);
    let profile = logged_in.get(&format!("{BASE}/profile")).await;
    assert_eq!(profile.status, 200, "{}", profile.json);
    assert_eq!(profile.json["client"]["id"], acme);

    // A native client account (clients.portal_username and password).
    let nhash = twb_core::auth::hash_password("clientpass1").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'acme-portal',
                 portal_password_hash = ?1 WHERE id = ?2",
            params![nhash, acme],
        )?;
        Ok(())
    })
    .await;
    let native = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "ACME-PORTAL", "password": "clientpass1"}),
        )
        .await;
    assert_eq!(native.status, 200, "{}", native.json);
    let cookie = session_cookie(&native);
    let native_client = app
        .anonymous()
        .with_header("cookie", format!("twb_session={cookie}"));
    let profile = native_client.get(&format!("{BASE}/profile")).await;
    assert_eq!(profile.status, 200, "{}", profile.json);
    assert_eq!(profile.json["client"]["name"], "Acme");
    // Sign out ends the session.
    let out = native_client
        .post(&format!("{BASE}/logout"), json!({}))
        .await;
    assert_eq!(out.status, 204, "{}", out.json);
    assert_eq!(
        native_client.get(&format!("{BASE}/profile")).await.status,
        401
    );
}

async fn make_entry(
    app: &TestApp,
    user_id: i64,
    project_id: i64,
    day: &str,
    seconds: i64,
    billable: bool,
) -> i64 {
    let (day, day2) = (day.to_owned(), day.to_owned());
    app.write(move |tx| {
        let start = format!("{day}T08:00:00Z");
        let end = format!("{day2}T09:00:00Z");
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
               duration_seconds, billable, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'portal work', ?4, ?4)",
            params![user_id, project_id, day, start, end, seconds, billable],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_invoice(admin: &Client, client_id: i64, status: &str) -> i64 {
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
    if status != "draft" {
        let sent = admin
            .post(
                &format!("/api/v1/invoices/{id}/status"),
                json!({"new_status": status}),
            )
            .await;
        assert_eq!(sent.status, 200, "{}", sent.json);
    }
    id
}

async fn add_prefs_and_contact(app: &TestApp, client_id: i64, email: &str) {
    let email = email.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO client_notification_preferences (client_id, created_at, updated_at)
             VALUES (?1, ?2, ?2)",
            params![client_id, tx.now()],
        )?;
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, is_active, created_by, created_at, updated_at)
             VALUES (?1, 'Pat', 'Client', ?2, 1, 1, ?3, ?3)",
            params![client_id, email, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn dashboard_shows_counts_hours_and_saved_widgets() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let project = make_project(&app, acme, "Site", "active").await;
    let inactive = make_project(&app, acme, "Old", "inactive").await;
    let a = portal_user(&app, acme).await;
    make_entry(&app, a.user_id, project, "2026-03-02", 3600, true).await;
    make_entry(&app, a.user_id, project, "2026-03-03", 5400, false).await;
    make_entry(&app, a.user_id, inactive, "2026-03-03", 1800, true).await;
    let admin = app.admin().await;
    make_invoice(&admin, acme, "sent").await;

    let prefs = a.get(&format!("{BASE}/dashboard/preferences")).await;
    assert_eq!(prefs.status, 200, "{}", prefs.json);
    assert_eq!(
        prefs.json,
        json!({"widget_ids": ["stats", "pending_actions", "projects", "invoices", "time_entries"],
               "widget_order": ["stats", "pending_actions", "projects", "invoices", "time_entries"]})
    );
    let save = a
        .post(
            &format!("{BASE}/dashboard/preferences"),
            json!({"widget_ids": ["stats", "projects"], "widget_order": ["projects", "stats"]}),
        )
        .await;
    assert_eq!(save.status, 200, "{}", save.json);
    assert_eq!(save.json["widget_ids"], json!(["stats", "projects"]));
    assert_eq!(save.json["widget_order"], json!(["projects", "stats"]));
    let bad = a
        .post(
            &format!("{BASE}/dashboard/preferences"),
            json!({"widget_ids": ["stats", "nope"]}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert_eq!(bad.json["code"], "validation_error");
    let not_list = a
        .post(
            &format!("{BASE}/dashboard/preferences"),
            json!({"widget_ids": "stats"}),
        )
        .await;
    assert_eq!(not_list.status, 400);

    let dash = a.get(&format!("{BASE}/dashboard")).await;
    assert_eq!(dash.status, 200, "{}", dash.json);
    assert_eq!(dash.json["total_projects"], 1);
    assert_eq!(dash.json["total_invoices"], 1);
    assert_eq!(dash.json["total_time_entries"], 2);
    assert_eq!(dash.json["total_hours"], json!(2.5));
    assert_eq!(dash.json["total_invoice_amount"], json!(100));
    assert_eq!(dash.json["unpaid_invoice_amount"], json!(100));
    assert_eq!(dash.json["projects"][0]["name"], "Site");
    assert_eq!(dash.json["projects"][0]["total_hours"], json!(2.5));
    assert_eq!(dash.json["projects"][0]["entry_count"], 2);
    assert_eq!(
        dash.json["widgets"]["widget_ids"],
        json!(["stats", "projects"])
    );
    assert_eq!(dash.json["project_hours"][0]["hours"], json!(2.5));
    let profile = a.get(&format!("{BASE}/profile")).await;
    assert_eq!(
        profile.json["widgets"]["widget_order"],
        json!(["projects", "stats"])
    );
}

#[tokio::test]
async fn a_visible_quote_tells_the_client_and_the_mail_follows_preferences() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let a = portal_user(&app, acme).await;
    let b = portal_user(&app, bolt).await;
    add_prefs_and_contact(&app, acme, "pat@acme.test").await;
    let admin = app.admin().await;
    let quote = admin
        .post(
            "/api/v1/quotes",
            json!({"client_id": acme, "title": "Portal quote", "items": [{"description": "Work", "quantity": 1, "unit_price": 100}]}),
        )
        .await;
    assert_eq!(quote.status, 201, "{}", quote.json);
    let qid = quote.json["quote"]["id"].as_i64().unwrap();
    let qnumber = quote.json["quote"]["quote_number"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = app.mails().await.len();
    let upd = admin
        .put(
            &format!("/api/v1/quotes/{qid}"),
            json!({"visible_to_client": true}),
        )
        .await;
    assert_eq!(upd.status, 200, "{}", upd.json);
    let list = a.get(&format!("{BASE}/notifications")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["unread_count"], 1);
    assert_eq!(list.json["notifications"][0]["type"], "quote_available");
    assert_eq!(
        list.json["notifications"][0]["title"],
        format!("New Quote: {qnumber}")
    );
    assert_eq!(
        list.json["notifications"][0]["link_url"],
        format!("/client-portal/quotes/{qid}")
    );
    let nid = list.json["notifications"][0]["id"].as_i64().unwrap();
    let mails = app.mails().await.split_off(before);
    assert!(mails.iter().any(|m| m.subject.contains("New Quote:")));
    // The client's own quote doors show the amounts.
    let quotes = a.get("/api/v1/client-portal/quotes").await;
    assert_eq!(quotes.status, 200, "{}", quotes.json);
    assert_eq!(quotes.json["quotes"][0]["total_amount"], json!(100));

    // Another client sees none and cannot mark it read.
    assert_eq!(
        b.get(&format!("{BASE}/notifications")).await.json["unread_count"],
        0
    );
    assert_eq!(
        b.post(&format!("{BASE}/notifications/{nid}/read"), json!({}))
            .await
            .status,
        404
    );
    let read = a
        .post(&format!("{BASE}/notifications/{nid}/read"), json!({}))
        .await;
    assert_eq!(read.status, 200, "{}", read.json);
    assert_eq!(
        a.get(&format!("{BASE}/notifications?filter=unread"))
            .await
            .json["unread_count"],
        0
    );
    assert_eq!(
        a.get(&format!("{BASE}/notifications")).await.json["notifications"][0]["is_read"],
        true
    );

    // A second quote with mail turned off: the row stays, no new mail.
    app.write(move |tx| {
        tx.execute(
            "UPDATE client_notification_preferences SET email_enabled = 0 WHERE client_id = ?1",
            [acme],
        )?;
        Ok(())
    })
    .await;
    let quote2 = admin
        .post(
            "/api/v1/quotes",
            json!({"client_id": acme, "title": "Quiet quote", "items": [{"description": "Work", "quantity": 1, "unit_price": 50}]}),
        )
        .await;
    let qid2 = quote2.json["quote"]["id"].as_i64().unwrap();
    let mails_before = app.mails().await.len();
    admin
        .put(
            &format!("/api/v1/quotes/{qid2}"),
            json!({"visible_to_client": true}),
        )
        .await;
    let mails_after = app.mails().await;
    assert!(
        !mails_after[mails_before..]
            .iter()
            .any(|m| m.subject.contains("New Quote:"))
    );
    let all = a.get(&format!("{BASE}/notifications")).await;
    assert_eq!(all.json["notifications"].as_array().unwrap().len(), 2);
    let marked = a
        .post(&format!("{BASE}/notifications/mark-all-read"), json!({}))
        .await;
    assert_eq!(marked.status, 200, "{}", marked.json);
    assert_eq!(marked.json["marked"], 1);
    assert_eq!(
        a.get(&format!("{BASE}/notifications?filter=unread"))
            .await
            .json["unread_count"],
        0
    );
    let _ = &admin;
    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"client_notification.created".to_owned()));
    assert!(names.contains(&"portal.refresh".to_owned()));
}

#[tokio::test]
async fn a_paid_bill_notifies_and_sends_one_survey() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    make_project(&app, acme, "Site", "active").await;
    let a = portal_user(&app, acme).await;
    add_prefs_and_contact(&app, acme, "pat@acme.test").await;
    let admin = app.admin().await;
    let invoice = make_invoice(&admin, acme, "draft").await;
    // A draft says nothing yet.
    assert_eq!(
        a.get(&format!("{BASE}/notifications")).await.json["notifications"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let list = a.get(&format!("{BASE}/notifications")).await;
    assert_eq!(list.json["notifications"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["notifications"][0]["type"], "invoice_created");
    assert!(
        list.json["notifications"][0]["title"]
            .as_str()
            .unwrap()
            .starts_with("New Invoice: ")
    );
    assert_eq!(
        list.json["notifications"][0]["message"],
        "A new invoice has been created for 100.00 EUR."
    );

    let mails_before = app.mails().await.len();
    let pay = admin
        .post(
            "/api/v1/payments",
            json!({"invoice_id": invoice, "amount": "100", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(pay.status, 201, "{}", pay.json);
    let payment_id = pay.json["payment"]["id"].as_i64().unwrap();
    let list = a.get(&format!("{BASE}/notifications")).await;
    let kinds: Vec<String> = list.json["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["type"].as_str().unwrap().to_owned())
        .collect();
    assert!(kinds.contains(&"invoice_paid".to_owned()), "{kinds:?}");
    let paid = list.json["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "invoice_paid")
        .unwrap();
    assert!(
        paid["title"]
            .as_str()
            .unwrap()
            .starts_with("Invoice Paid: ")
    );
    assert_eq!(
        paid["link_url"],
        format!("/client-portal/invoices/{invoice}")
    );
    let mails = app.mails().await.split_off(mails_before);
    assert!(
        mails
            .iter()
            .any(|m| m.subject == "How did we do? Quick feedback")
    );
    let survey: (i64, String, Option<i64>, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*), coalesce(max(trigger), ''), max(invoice_id), max(project_id)
                 FROM client_surveys WHERE client_id = ?1",
                [acme],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )?)
        })
        .await;
    assert_eq!(survey.0, 1);
    assert_eq!(survey.1, "invoice_paid");
    assert_eq!(survey.2, Some(invoice));

    // Listeners are safe to run twice: the same events again change nothing.
    let payload = json!({"id": payment_id, "payment_id": payment_id, "invoice_id": invoice, "amount": 100, "status": "completed"});
    let paid_payload = json!({"id": invoice, "invoice_id": invoice, "client_id": acme, "payment_status": "fully_paid", "project_id": null});
    app.write(move |tx| {
        tx.event("payment.created", payload)?;
        tx.event("invoice.paid", paid_payload)?;
        Ok(())
    })
    .await;
    let _ = app.anonymous().get("/api/v1/health").await;
    let list = a.get(&format!("{BASE}/notifications")).await;
    let paid_count = list.json["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["type"] == "invoice_paid")
        .count();
    assert_eq!(paid_count, 1);
    let surveys: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM client_surveys WHERE client_id = ?1",
                [acme],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(surveys, 1);

    // An overdue bill tells the client once.
    app.write(move |tx| {
        tx.event(
            "invoice.overdue",
            json!({"id": invoice, "invoice_id": invoice, "client_id": acme}),
        )
    })
    .await;
    let _ = app.anonymous().get("/api/v1/health").await;
    let list = a.get(&format!("{BASE}/notifications")).await;
    let overdue = list.json["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "invoice_overdue")
        .expect("overdue notification");
    assert!(
        overdue["title"]
            .as_str()
            .unwrap()
            .starts_with("Overdue Invoice: ")
    );
}

#[tokio::test]
async fn a_new_bill_is_told_once_and_never_again_after_it_was_noticed_before() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let admin = app.admin().await;
    add_prefs_and_contact(&app, acme, "pat@acme.test").await;
    let invoice = make_invoice(&admin, acme, "draft").await;
    let before: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM client_notifications WHERE client_id = ?1 AND type = 'invoice_created'",
                [acme],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(before, 0, "a draft tells nobody");
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{invoice}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let rows: Vec<(String, Option<String>, Option<String>)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT type, link_url, extra_data FROM client_notifications WHERE client_id = ?1",
            )?;
            let rows = q.query_map([acme], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].0, "invoice_created");
    assert_eq!(
        rows[0].1.as_deref(),
        Some(&format!("/client-portal/invoices/{invoice}")[..])
    );
    assert_eq!(
        serde_json::from_str::<Value>(rows[0].2.as_deref().unwrap_or("{}")).unwrap()["invoice_id"],
        invoice
    );
    // The same event again does not tell the client a second time.
    app.write(move |tx| {
        tx.event(
            "invoice.sent",
            json!({"id": invoice, "invoice_id": invoice, "client_id": acme}),
        )?;
        tx.event(
            "invoice.created",
            json!({"id": invoice, "invoice_id": invoice, "client_id": acme}),
        )?;
        Ok(())
    })
    .await;
    let _ = app.anonymous().get("/api/v1/health").await;
    let after: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM client_notifications WHERE client_id = ?1 AND type = 'invoice_created'",
                [acme],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(after, 1);

    // A notification from before, matched by its link only (no invoice id in its data), stops a new one.
    let second = make_invoice(&admin, acme, "draft").await;
    let link = format!("/client-portal/invoices/{second}");
    let link_for_row = link.clone();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO client_notifications (client_id, type, title, message, link_url, is_read, created_at)
             VALUES (?1, 'invoice_created', 'New Invoice: old', 'from before', ?2, 0, ?3)",
            params![acme, link_for_row, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let sent = admin
        .post(
            &format!("/api/v1/invoices/{second}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let rows_for_second: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM client_notifications WHERE client_id = ?1 AND type = 'invoice_created' AND link_url = ?2",
                params![acme, link],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(
        rows_for_second, 1,
        "the earlier notice of the same link counts"
    );
}

#[tokio::test]
async fn a_budget_alert_and_a_closed_project_reach_the_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let project = make_project(&app, acme, "Site", "active").await;
    let a = portal_user(&app, acme).await;
    add_prefs_and_contact(&app, acme, "pat@acme.test").await;
    let admin = app.admin().await;
    let alert_id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO budget_alerts (project_id, alert_type, alert_level, budget_consumed_percent,
                     budget_amount, consumed_amount, message, created_at)
                 VALUES (?1, 'budget_threshold', 'warning', ?2, 1000000, 850000, 'Over budget', ?3)",
                params![project, twb_core::Dec4::from_int(85).unwrap(), tx.now()],
            )?;
            let id = tx.last_insert_rowid();
            tx.event("budget_alert.created", json!({"id": id, "project_id": project}))?;
            Ok(id)
        })
        .await;
    let mails_before = app.mails().await.len();
    let _ = app.anonymous().get("/api/v1/health").await;
    let list = a.get(&format!("{BASE}/notifications")).await;
    let alert = list.json["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "budget_alert")
        .expect("budget alert notification");
    assert_eq!(alert["title"], "Budget Alert: Site");
    assert_eq!(
        alert["message"],
        "Project Site has reached 85% of its budget."
    );
    assert!(
        app.mails()
            .await
            .split_off(mails_before)
            .iter()
            .any(|m| m.subject == "Budget Alert: Site")
    );

    // Archiving the project asks for feedback.
    let mails_before = app.mails().await.len();
    let archived = admin
        .post(
            &format!("/api/v1/projects/{project}/archive"),
            json!({"reason": "Done"}),
        )
        .await;
    assert_eq!(archived.status, 200, "{}", archived.json);
    let surveys: Vec<(String, Option<i64>, Option<i64>)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT trigger, project_id, invoice_id FROM client_surveys WHERE client_id = ?1",
            )?;
            let rows = q.query_map([acme], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(surveys.len(), 1);
    assert_eq!(surveys[0].0, "project_close");
    assert_eq!(surveys[0].1, Some(project));
    assert!(
        app.mails()
            .await
            .split_off(mails_before)
            .iter()
            .any(|m| m.subject == "How did we do? Quick feedback")
    );
    // A plain update of an active project asks nothing.
    let other = make_project(&app, acme, "Quiet", "active").await;
    let rename = admin
        .put(
            &format!("/api/v1/projects/{other}"),
            json!({"name": "Quiet 2"}),
        )
        .await;
    assert_eq!(rename.status, 200, "{}", rename.json);
    let count: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM client_surveys WHERE client_id = ?1 AND project_id = ?2",
                params![acme, other],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 0);
    let _ = alert_id;
}

#[tokio::test]
async fn a_portal_only_user_signs_in_through_the_portal_door_only() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let hash = twb_core::auth::hash_password("password123").unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                 portal_only, created_at, is_active) VALUES ('outside', ?1, 'user', ?2, 1, 1, ?3, 1)",
            params![hash, acme, tx.now()],
        )?;
        Ok(())
    })
    .await;
    // The main sign-in refuses a portal-only account.
    let core = app
        .anonymous()
        .post(
            "/api/v1/auth/login",
            json!({"username": "outside", "password": "password123"}),
        )
        .await;
    assert_eq!(core.status, 401, "{}", core.json);
    // The portal sign-in takes it and binds a portal user of the client.
    let ok = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "outside", "password": "password123"}),
        )
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    let cookie = session_cookie(&ok);
    let session = app
        .anonymous()
        .with_header("cookie", format!("twb_session={cookie}"));
    let profile = session.get(&format!("{BASE}/profile")).await;
    assert_eq!(profile.status, 200, "{}", profile.json);
    assert_eq!(profile.json["client"]["name"], "Acme");
    // The portal account that the sign-in made has no office permissions and no office doors.
    assert_eq!(
        session.get("/api/v1/admin/client-surveys").await.status,
        403
    );
    assert_eq!(session.get("/api/v1/me").await.status, 403);
    assert_eq!(session.get("/api/v1/invoices").await.status, 403);
    // No hidden users row is made: the session itself knows the client.
    let hidden: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM users WHERE username LIKE 'portal-client-%'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(hidden, 0);
    let (kind, client): (String, Option<i64>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT kind, client_id FROM core_sessions ORDER BY created_at DESC, rowid DESC LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!((kind, client), ("client".to_owned(), Some(acme)));
    let portal_only_still: bool = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT portal_only FROM users WHERE username = 'outside'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(portal_only_still);
}

#[tokio::test]
async fn approvals_are_approved_and_rejected_by_their_own_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let project = make_project(&app, acme, "Site", "active").await;
    let a = portal_user(&app, acme).await;
    let b = portal_user(&app, bolt).await;
    let admin = app.admin().await;
    let entry = make_entry(&app, a.user_id, project, "2026-03-02", 7200, true).await;
    let other_entry = make_entry(&app, a.user_id, project, "2026-03-02", 3600, true).await;
    let admin_id = admin.user_id;
    let approval = app
        .write(move |tx| {
            twb_portal::store::request_approval(tx, entry, admin_id, Some("Please check"))
        })
        .await;
    let approval_id = approval.id;
    assert_eq!(approval.status, "pending");
    assert_eq!(approval.project_name.as_deref(), Some("Site"));
    // Asking twice for the same entry is refused.
    let refused = app
        .write(move |tx| {
            Ok(twb_portal::store::request_approval(tx, entry, admin_id, None).is_err())
        })
        .await;
    assert!(refused);
    let other_approval_id = app
        .write(move |tx| twb_portal::store::request_approval(tx, other_entry, admin_id, None))
        .await
        .id;
    assert_ne!(other_approval_id, approval_id);

    let list = a.get(&format!("{BASE}/approvals")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["pending_count"], 2);
    let mine = list.json["approvals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["id"] == approval_id)
        .unwrap();
    assert_eq!(mine["entry"]["id"], entry);
    assert_eq!(mine["entry"]["duration_hours"], json!(2));
    let detail = a.get(&format!("{BASE}/approvals/{approval_id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["request_comment"], "Please check");
    assert_eq!(
        b.get(&format!("{BASE}/approvals/{approval_id}"))
            .await
            .status,
        404
    );
    assert_eq!(
        b.post(
            &format!("{BASE}/approvals/{approval_id}/approve"),
            json!({})
        )
        .await
        .status,
        404
    );

    let approved = a
        .post(
            &format!("{BASE}/approvals/{approval_id}/approve"),
            json!({"comment": "Looks right"}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(approved.json["approval"]["status"], "approved");
    assert_eq!(approved.json["approval"]["approval_comment"], "Looks right");
    let contact: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM contacts WHERE client_id = ?1",
                [acme],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(contact, 1);
    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"client_approval.updated".to_owned()));
    let twice = a
        .post(
            &format!("{BASE}/approvals/{approval_id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(twice.status, 409, "{}", twice.json);
    assert_eq!(
        a.get(&format!("{BASE}/approvals?status=approved"))
            .await
            .json["approvals"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Rejection needs a reason; then the row is rejected.
    let no_reason = a
        .post(
            &format!("{BASE}/approvals/{other_approval_id}/reject"),
            json!({}),
        )
        .await;
    assert_eq!(no_reason.status, 400);
    assert_eq!(
        no_reason.json["fields"]["reason"],
        "Rejection reason is required."
    );
    let rejected = a
        .post(
            &format!("{BASE}/approvals/{other_approval_id}/reject"),
            json!({"reason": "Not agreed"}),
        )
        .await;
    assert_eq!(rejected.status, 200, "{}", rejected.json);
    assert_eq!(rejected.json["approval"]["status"], "rejected");
    assert_eq!(rejected.json["approval"]["rejection_reason"], "Not agreed");
    let pending = a.get(&format!("{BASE}/approvals")).await;
    assert_eq!(pending.json["pending_count"], 0);
    assert_eq!(pending.json["approvals"].as_array().unwrap().len(), 0);
    let done = a.get(&format!("{BASE}/approvals?status=rejected")).await;
    assert_eq!(done.json["approvals"].as_array().unwrap().len(), 1);
    // The notification of the request went to the client.
    let notes = a.get(&format!("{BASE}/notifications")).await;
    let kinds: Vec<String> = notes.json["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["type"].as_str().unwrap().to_owned())
        .collect();
    assert!(kinds.contains(&"time_entry_approval".to_owned()));
}

#[tokio::test]
async fn messages_are_seen_and_marked_read_per_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let a = portal_user(&app, acme).await;
    let b = portal_user(&app, bolt).await;
    let admin = app.admin().await;
    let sent = admin
        .post(
            &format!("/api/v1/clients/{acme}/messages"),
            json!({"body": "Hello from the team"}),
        )
        .await;
    assert_eq!(sent.status, 201, "{}", sent.json);
    let list = a.get(&format!("{BASE}/messages")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["messages"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["messages"][0]["sender_type"], "team");
    assert_eq!(list.json["messages"][0]["body"], "Hello from the team");
    assert!(list.json["messages"][0]["read_at"].is_string());
    assert_eq!(list.json["unread_count"], 0);
    let first_id = list.json["messages"][0]["id"].as_i64().unwrap();
    assert_eq!(
        b.get(&format!("{BASE}/messages")).await.json["messages"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let empty = a
        .post(&format!("{BASE}/messages"), json!({"body": "   "}))
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert_eq!(empty.json["fields"]["body"], "Message cannot be empty.");
    let sent = a
        .post(
            &format!("{BASE}/messages"),
            json!({"body": "Hi back", "attachments": [{"name": "file.txt", "url": "/x"}]}),
        )
        .await;
    assert_eq!(sent.status, 201, "{}", sent.json);
    assert_eq!(sent.json["message"]["sender_type"], "client");
    assert_eq!(sent.json["message"]["attachments"][0]["name"], "file.txt");
    let second_id = sent.json["message"]["id"].as_i64().unwrap();
    let poll = a
        .get(&format!("{BASE}/messages/poll?after_id={first_id}"))
        .await;
    assert_eq!(poll.status, 200, "{}", poll.json);
    assert_eq!(poll.json["messages"].as_array().unwrap().len(), 1);
    assert_eq!(poll.json["messages"][0]["id"], second_id);
    let all = a.get(&format!("{BASE}/messages")).await;
    assert_eq!(all.json["messages"].as_array().unwrap().len(), 2);
    let stream = a.get(&format!("{BASE}/messages/stream?after_id=0")).await;
    assert_eq!(stream.status, 200);
    assert!(
        stream
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .starts_with("text/event-stream")
    );
}

#[tokio::test]
async fn time_entries_and_reports_show_only_the_own_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let p_acme = make_project(&app, acme, "Site", "active").await;
    let p_old = make_project(&app, acme, "Old", "inactive").await;
    let p_bolt = make_project(&app, bolt, "Depot", "active").await;
    let a = portal_user(&app, acme).await;
    let b = portal_user(&app, bolt).await;
    let user_id = a.user_id;
    make_entry(&app, user_id, p_acme, "2026-03-02", 3600, true).await;
    make_entry(&app, user_id, p_acme, "2026-03-03", 1800, false).await;
    make_entry(&app, user_id, p_old, "2026-03-03", 900, true).await;
    make_entry(&app, b.user_id, p_bolt, "2026-03-03", 7200, true).await;
    let admin = app.admin().await;
    let invoice = make_invoice(&admin, acme, "sent").await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (?1, 'Draw', 'todo', 'medium', 1, ?2, ?2), (?1, 'Build', 'done', 'medium', 1, ?2, ?2)",
            params![p_acme, tx.now()],
        )?;
        Ok(())
    })
    .await;

    let list = a.get(&format!("{BASE}/time-entries")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total_entries"], 2);
    assert_eq!(list.json["total_hours"], json!(1.5));
    let filtered = a
        .get(&format!(
            "{BASE}/time-entries?date_from=2026-03-03&date_to=2026-03-03"
        ))
        .await;
    assert_eq!(filtered.json["total_entries"], 1);
    assert_eq!(
        filtered.json["time_entries"][0]["duration_hours"],
        json!(0.5)
    );
    let billable = a.get(&format!("{BASE}/time-entries?billable=1")).await;
    assert_eq!(billable.json["total_entries"], 1);
    let by_project = a
        .get(&format!("{BASE}/time-entries?project_id={p_acme}"))
        .await;
    assert_eq!(by_project.json["time_entries"].as_array().unwrap().len(), 2);

    let report = a.get(&format!("{BASE}/reports?days=30")).await;
    assert_eq!(report.status, 200, "{}", report.json);
    assert_eq!(report.json["total_hours"], json!(1.5));
    assert_eq!(report.json["invoice_summary"]["total"], json!(100));
    assert_eq!(report.json["invoice_summary"]["unpaid"], json!(100));
    assert_eq!(report.json["invoice_summary"]["currency"], "EUR");
    assert_eq!(report.json["project_hours"].as_array().unwrap().len(), 1);
    assert_eq!(report.json["project_hours"][0]["project"]["name"], "Site");
    assert_eq!(report.json["project_hours"][0]["hours"], json!(1.5));
    assert_eq!(report.json["project_hours"][0]["billable_hours"], json!(1));
    assert_eq!(report.json["task_summary"]["total"], 2);
    assert_eq!(report.json["task_summary"]["by_status"]["todo"], 1);
    assert_eq!(report.json["task_summary"]["by_status"]["done"], 1);
    assert_eq!(report.json["time_by_date"].as_array().unwrap().len(), 2);
    assert_eq!(report.json["date_range_days"], 30);
    let clamp = a.get(&format!("{BASE}/reports?days=0")).await;
    assert_eq!(clamp.json["date_range_days"], 1);

    let csv = a.get(&format!("{BASE}/reports?days=30&format=csv")).await;
    assert_eq!(csv.status, 200);
    assert!(
        csv.headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("text/csv")
    );
    assert!(
        csv.headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("client-report-2026-03-04.csv")
    );
    let text = csv.text();
    assert!(text.contains("Acme"));
    assert!(text.contains("Total Hours,1.50"));
    assert!(!text.contains("Bolt"));
    assert!(!text.contains("Depot"));

    let other = b.get(&format!("{BASE}/reports?days=30")).await;
    assert_eq!(other.json["total_hours"], json!(2));
    assert_eq!(other.json["project_hours"].as_array().unwrap().len(), 1);
    assert_eq!(other.json["project_hours"][0]["project"]["name"], "Depot");
    let other_csv = b
        .get(&format!("{BASE}/reports?days=30&format=csv"))
        .await
        .text();
    assert!(!other_csv.contains("Acme"));
    let _ = invoice;
}

fn multipart(field: &str, filename: &str, content_type: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbportaltest";
    let mut body: Vec<u8> = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn documents_comments_issues_and_activity_follow_the_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let p_acme = make_project(&app, acme, "Site", "active").await;
    let p_bolt = make_project(&app, bolt, "Depot", "active").await;
    let a = portal_user(&app, acme).await;
    let b = portal_user(&app, bolt).await;
    let admin = app.admin().await;

    // Files: only visible files of the own client.
    let stored = app
        .app
        .files()
        .save(
            "client_attachments",
            "proof.txt",
            b"hello portal",
            twb_core::files::Rules::DOCUMENTS,
        )
        .await
        .unwrap();
    let hidden = app
        .app
        .files()
        .save(
            "client_attachments",
            "secret.txt",
            b"secret",
            twb_core::files::Rules::DOCUMENTS,
        )
        .await
        .unwrap();
    let project_file = app
        .app
        .files()
        .save(
            "project_attachments",
            "plan.txt",
            b"plan",
            twb_core::files::Rules::DOCUMENTS,
        )
        .await
        .unwrap();
    let (visible_id, hidden_id, project_file_id, project_bolt_file) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO client_attachments (client_id, filename, original_filename, file_path, file_size,
                     mime_type, is_visible_to_client, uploaded_by, uploaded_at)
                 VALUES (?1, ?2, ?3, ?4, 15, 'text/plain', 1, 1, ?5)",
                params![acme, stored.name, stored.name, stored.path, now],
            )?;
            let visible_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO client_attachments (client_id, filename, original_filename, file_path, file_size,
                     mime_type, is_visible_to_client, uploaded_by, uploaded_at)
                 VALUES (?1, ?2, ?3, ?4, 6, 'text/plain', 0, 1, ?5)",
                params![acme, hidden.name, hidden.name, hidden.path, now],
            )?;
            let hidden_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO project_attachments (project_id, filename, original_filename, file_path, file_size,
                     mime_type, is_visible_to_client, uploaded_by, uploaded_at)
                 VALUES (?1, ?2, ?3, ?4, 4, 'text/plain', 1, 1, ?5)",
                params![p_acme, project_file.name, project_file.name, project_file.path, now],
            )?;
            let project_file_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO project_attachments (project_id, filename, original_filename, file_path, file_size,
                     mime_type, is_visible_to_client, uploaded_by, uploaded_at)
                 VALUES (?1, 'bolt.txt', 'bolt.txt', ?2, 4, 'text/plain', 1, 1, ?3)",
                params![p_bolt, project_file.path, now],
            )?;
            let project_bolt_file = tx.last_insert_rowid();
            Ok((visible_id, hidden_id, project_file_id, project_bolt_file))
        })
        .await;
    let docs = a.get(&format!("{BASE}/documents")).await;
    assert_eq!(docs.status, 200, "{}", docs.json);
    let list = docs.json["documents"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert!(
        list.iter()
            .any(|d| d["type"] == "client" && d["id"] == visible_id)
    );
    assert!(
        list.iter()
            .any(|d| d["type"] == "project" && d["id"] == project_file_id)
    );
    assert!(!list.iter().any(|d| d["id"] == hidden_id));
    let download = a
        .get(&format!(
            "{BASE}/documents/{visible_id}/download?type=client"
        ))
        .await;
    assert_eq!(download.status, 200);
    assert_eq!(download.body, b"hello portal".to_vec());
    assert_eq!(
        a.get(&format!(
            "{BASE}/documents/{hidden_id}/download?type=client"
        ))
        .await
        .status,
        404
    );
    assert_eq!(
        a.get(&format!(
            "{BASE}/documents/{project_bolt_file}/download?type=project"
        ))
        .await
        .status,
        404
    );
    assert_eq!(
        b.get(&format!("{BASE}/documents")).await.json["documents"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        a.get(&format!("{BASE}/documents/{visible_id}/download?type=nope"))
            .await
            .status,
        400
    );

    // Comments: the client posts, reads the visible ones, never the internal ones.
    let posted = a
        .post(
            &format!("{BASE}/projects/{p_acme}/comments"),
            json!({"comment": "Looks good"}),
        )
        .await;
    assert_eq!(posted.status, 201, "{}", posted.json);
    assert_eq!(posted.json["comment"]["is_client_comment"], true);
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO comments (content, project_id, user_id, is_internal, is_client_comment, created_at, updated_at)
             VALUES ('Internal note', ?1, 1, 1, 0, ?2, ?2), ('Public note', ?1, 1, 0, 0, ?2, ?2)",
            params![p_acme, now],
        )?;
        Ok(())
    })
    .await;
    let comments = a.get(&format!("{BASE}/projects/{p_acme}/comments")).await;
    assert_eq!(comments.status, 200, "{}", comments.json);
    assert_eq!(comments.json["project"]["name"], "Site");
    let rows = comments.json["comments"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|c| c["content"] == "Looks good"));
    assert!(rows.iter().any(|c| c["content"] == "Public note"));
    assert!(!rows.iter().any(|c| c["content"] == "Internal note"));
    assert_eq!(
        b.get(&format!("{BASE}/projects/{p_acme}/comments"))
            .await
            .status,
        404
    );
    let empty = a
        .post(
            &format!("{BASE}/projects/{p_acme}/comments"),
            json!({"comment": " "}),
        )
        .await;
    assert_eq!(empty.status, 400);

    // Issues of the client.
    let created = a
        .post(
            &format!("{BASE}/issues"),
            json!({"title": "Broken page", "description": "Steps", "project_id": p_acme, "priority": "high",
                   "submitter_name": "Pat", "submitter_email": "pat@acme.test"}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert_eq!(created.json["issue"]["status"], "open");
    assert_eq!(created.json["issue"]["priority"], "high");
    assert_eq!(created.json["issue"]["submitted_by_client"], true);
    assert_eq!(created.json["issue"]["project_name"], "Site");
    let issue_id = created.json["issue"]["id"].as_i64().unwrap();
    assert_eq!(
        a.post(&format!("{BASE}/issues"), json!({"title": " "}))
            .await
            .status,
        400
    );
    let bad_project = a
        .post(
            &format!("{BASE}/issues"),
            json!({"title": "Bad", "project_id": p_bolt}),
        )
        .await;
    assert_eq!(bad_project.status, 400);
    assert_eq!(
        bad_project.json["fields"]["project_id"],
        "Invalid project selected."
    );
    let bad_priority = a
        .post(
            &format!("{BASE}/issues"),
            json!({"title": "Bad", "priority": "asap"}),
        )
        .await;
    assert_eq!(bad_priority.status, 400);
    let issues = a.get(&format!("{BASE}/issues")).await;
    assert_eq!(issues.status, 200, "{}", issues.json);
    assert_eq!(issues.json["issues"].as_array().unwrap().len(), 1);
    assert_eq!(
        a.get(&format!("{BASE}/issues?status=open")).await.json["issues"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        a.get(&format!("{BASE}/issues?status=closed")).await.json["issues"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let one = a.get(&format!("{BASE}/issues/{issue_id}")).await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(one.json["issue"]["title"], "Broken page");
    assert_eq!(
        b.get(&format!("{BASE}/issues/{issue_id}")).await.status,
        404
    );
    assert_eq!(
        b.get(&format!("{BASE}/issues")).await.json["issues"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_issues_enabled = 0 WHERE id = ?1",
            [acme],
        )?;
        Ok(())
    })
    .await;
    let closed = a.get(&format!("{BASE}/issues")).await;
    assert_eq!(closed.status, 403);
    assert_eq!(closed.json["code"], "issues_disabled");
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_issues_enabled = 1 WHERE id = ?1",
            [acme],
        )?;
        Ok(())
    })
    .await;

    // Activity feed: own projects only.
    let entry = make_entry(&app, a.user_id, p_acme, "2026-03-02", 3600, true).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO activities (user_id, action, entity_type, entity_id, description, created_at)
             VALUES (1, 'updated', 'project', ?1, 'Changed the site plan', ?2),
                    (1, 'started', 'time_entry', ?3, 'Started work', ?2),
                    (1, 'updated', 'project', ?4, 'Other client project', ?2)",
            params![p_acme, now, entry, p_bolt],
        )?;
        Ok(())
    })
    .await;
    let activity = a.get(&format!("{BASE}/activity?limit=50")).await;
    assert_eq!(activity.status, 200, "{}", activity.json);
    let items = activity.json["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|i| i["description"] == "Changed the site plan")
    );
    assert!(items.iter().any(|i| i["entity_type"] == "time_entry"));
    assert!(items.iter().any(|i| i["feed_type"] == "comment"));
    assert!(!activity.json.to_string().contains("Other client project"));
    let other_activity = b.get(&format!("{BASE}/activity")).await;
    let other_items = other_activity.json["items"].as_array().unwrap();
    assert_eq!(other_items.len(), 1);
    assert_eq!(other_items[0]["description"], "Other client project");
    let _ = admin;
}

#[tokio::test]
async fn the_admin_customizes_a_portal_and_a_custom_domain_brands_it() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    let member = app.member().await;

    assert_eq!(
        member
            .get(&format!("/api/v1/clients/{acme}/portal-customization"))
            .await
            .status,
        403
    );
    let got = admin
        .get(&format!("/api/v1/clients/{acme}/portal-customization"))
        .await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert_eq!(got.json["client"]["name"], "Acme");
    assert_eq!(got.json["customization"]["show_quotes"], true);
    let saved = admin
        .put(
            &format!("/api/v1/clients/{acme}/portal-customization"),
            json!({
                "primary_color": "#112233",
                "portal_title": "Acme Portal",
                "welcome_message": "Welcome aboard",
                "show_quotes": false,
                "show_projects": true
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["customization"]["primary_color"], "#112233");
    assert_eq!(saved.json["customization"]["show_quotes"], false);
    assert_eq!(saved.json["customization"]["portal_title"], "Acme Portal");
    let cleared = admin
        .put(
            &format!("/api/v1/clients/{acme}/portal-customization"),
            json!({"welcome_message": null}),
        )
        .await;
    assert_eq!(
        cleared.json["customization"]["welcome_message"],
        Value::Null
    );
    assert_eq!(cleared.json["customization"]["portal_title"], "Acme Portal");

    let (ctype, body) = multipart("logo", "logo.png", "image/png", b"\x89PNG\r\n\x1a\nrest");
    let uploaded = admin
        .send(
            twb_core::axum::http::Method::POST,
            &format!("/api/v1/clients/{acme}/portal-customization/logo"),
            &ctype,
            body,
        )
        .await;
    assert_eq!(uploaded.status, 200, "{}", uploaded.json);
    let path = uploaded.json["customization"]["logo_upload_path"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(path.starts_with("/uploads/portal_customization/"));
    let file = app.anonymous().get(&path).await;
    assert_eq!(file.status, 200);
    assert_eq!(file.body, b"\x89PNG\r\n\x1a\nrest".to_vec());
    let (ctype, body) = multipart("logo", "evil.exe", "application/octet-stream", b"MZ");
    let bad = admin
        .send(
            twb_core::axum::http::Method::POST,
            &format!("/api/v1/clients/{acme}/portal-customization/logo"),
            &ctype,
            body,
        )
        .await;
    assert_eq!(bad.status, 400);
    assert_eq!(
        bad.json["fields"]["logo"],
        "This kind of file is not allowed. Allowed: png, jpg, jpeg, gif, svg, webp."
    );

    // The client sees the customization and its CSS variables.
    let profile = a.get(&format!("{BASE}/profile")).await;
    assert_eq!(profile.json["customization"]["portal_title"], "Acme Portal");
    assert_eq!(
        profile.json["css_variables"],
        "--portal-primary-color: #112233;"
    );

    // Custom domain branding and restricted sign-in.
    app.write(|tx| tx.set_setting("portal_allowed_custom_domains", "true"))
        .await;
    let hash = twb_core::auth::hash_password("password123").unwrap();
    let hash2 = twb_core::auth::hash_password("password123").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET custom_domain = 'portal.acme.test', portal_enabled = 1,
                 portal_username = 'acme-portal', portal_password_hash = ?1 WHERE id = ?2",
            params![hash, acme],
        )?;
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'bolt-portal',
                 portal_password_hash = ?1 WHERE id = ?2",
            params![hash2, bolt],
        )?;
        Ok(())
    })
    .await;
    let branded = app
        .anonymous()
        .with_header("host", "portal.acme.test")
        .get(&format!("{BASE}/login-info"))
        .await;
    assert_eq!(branded.status, 200, "{}", branded.json);
    assert_eq!(branded.json["portal_client"]["name"], "Acme");
    assert_eq!(
        branded.json["portal_client"]["portal_username"],
        "acme-portal"
    );
    assert_eq!(branded.json["customization"]["primary_color"], "#112233");
    let plain = app.anonymous().get(&format!("{BASE}/login-info")).await;
    assert_eq!(plain.json["portal_client"], Value::Null);
    let wrong_portal = app
        .anonymous()
        .with_header("host", "portal.acme.test")
        .post(
            &format!("{BASE}/login"),
            json!({"username": "bolt-portal", "password": "password123"}),
        )
        .await;
    assert_eq!(wrong_portal.status, 400, "{}", wrong_portal.json);
    assert_eq!(
        wrong_portal.json["error"],
        "This portal is reserved for Acme."
    );
    let good_login = app
        .anonymous()
        .with_header("host", "portal.acme.test")
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "password123"}),
        )
        .await;
    assert_eq!(good_login.status, 200, "{}", good_login.json);
    let _ = &admin;
}

#[tokio::test]
async fn the_admin_surveys_page_shows_the_nps() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let admin = app.admin().await;
    let member = app.member().await;
    app.write(move |tx| {
        let now = tx.now();
        for (score, comment) in [
            (Some(10), Some("Great")),
            (Some(9), None),
            (Some(5), Some("Slow")),
            (None, None),
        ] {
            tx.execute(
                "INSERT INTO client_surveys (client_id, trigger, token, nps_score, comment, sent_at,
                     responded_at, expires_at, created_at, updated_at)
                 VALUES (?1, 'invoice_paid', ?2, ?3, ?4, ?5, ?6, ?7, ?5, ?5)",
                params![
                    acme,
                    format!("token-{}", score.unwrap_or(0)),
                    score,
                    comment,
                    now,
                    score.map(|_| now),
                    now.add_seconds(86_400)
                ],
            )?;
        }
        Ok(())
    })
    .await;
    assert_eq!(admin.get("/api/v1/admin/client-surveys").await.status, 200);
    assert_eq!(member.get("/api/v1/admin/client-surveys").await.status, 403);
    let reply = admin.get("/api/v1/admin/client-surveys").await;
    assert_eq!(reply.json["stats"]["responses"], 3);
    assert_eq!(reply.json["stats"]["avg_score"], json!(8));
    assert_eq!(reply.json["stats"]["nps"], 33);
    assert_eq!(reply.json["surveys"].as_array().unwrap().len(), 4);
    assert_eq!(reply.json["surveys"][0]["client_name"], "Acme");
}

async fn portal_token(
    app: &TestApp,
    owner: i64,
    client_id: Option<i64>,
    scopes: &[&str],
) -> String {
    let scopes: Vec<String> = scopes.iter().map(|s| (*s).to_owned()).collect();
    let (id, plain) = app
        .write(move |tx| {
            let refs: Vec<&str> = scopes.iter().map(String::as_str).collect();
            twb_core::auth::create_api_token(tx, owner, "portal key", &refs, None)
        })
        .await;
    if let Some(client_id) = client_id {
        app.write(move |tx| {
            tx.execute(
                "UPDATE api_tokens SET client_id = ?1 WHERE id = ?2",
                params![client_id, id],
            )?;
            Ok(())
        })
        .await;
    }
    plain
}

#[tokio::test]
async fn the_old_portal_api_uses_a_token_bound_to_its_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let p_acme = make_project(&app, acme, "Site", "active").await;
    let _p_bolt = make_project(&app, bolt, "Depot", "active").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'acme-api',
                 portal_password_hash = 'x' WHERE id = ?1",
            [acme],
        )?;
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'bolt-api',
                 portal_password_hash = 'x' WHERE id = ?1",
            [bolt],
        )?;
        Ok(())
    })
    .await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    let inv_acme = make_invoice(&admin, acme, "sent").await;
    let inv_bolt = make_invoice(&admin, bolt, "sent").await;
    make_entry(&app, a.user_id, p_acme, "2026-03-02", 3600, true).await;
    make_entry(&app, a.user_id, p_acme, "2026-03-03", 1800, false).await;
    let entry = make_entry(&app, a.user_id, p_acme, "2026-03-03", 1800, true).await;
    let admin_id = admin.user_id;
    let approval_id = app
        .write(move |tx| twb_portal::store::request_approval(tx, entry, admin_id, None))
        .await
        .id;
    let entry2 = make_entry(&app, a.user_id, p_acme, "2026-03-03", 1800, true).await;
    let approval2 = app
        .write(move |tx| twb_portal::store::request_approval(tx, entry2, admin_id, None))
        .await
        .id;

    let read = portal_token(&app, admin_id, Some(acme), &["portal:read"]).await;
    let get = |path: &str, token: &str| {
        let client = app.anonymous().with_header("authorization", bearer(token));
        let path = path.to_owned();
        async move { client.get(&path).await }
    };
    let projects = get("/api/v1/portal/projects", &read).await;
    assert_eq!(projects.status, 200, "{}", projects.json);
    assert_eq!(projects.json["projects"].as_array().unwrap().len(), 1);
    assert_eq!(projects.json["projects"][0]["name"], "Site");
    let invoices = get("/api/v1/portal/invoices", &read).await;
    assert_eq!(invoices.status, 200, "{}", invoices.json);
    assert_eq!(invoices.json["invoices"].as_array().unwrap().len(), 1);
    assert_eq!(invoices.json["invoices"][0]["id"], inv_acme);
    assert_eq!(invoices.json["invoices"][0]["total_amount"], json!(100));
    let one = get(&format!("/api/v1/portal/invoices/{inv_acme}"), &read).await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(
        one.json["invoice"]["display_number"],
        one.json["invoice"]["invoice_number"]
    );
    assert_eq!(one.json["invoice"]["items"][0]["unit_price"], json!(100));
    assert_eq!(
        one.json["invoice"]["tax_lines"].as_array().unwrap().len(),
        1
    );
    let other_invoice = get(&format!("/api/v1/portal/invoices/{inv_bolt}"), &read).await;
    assert_eq!(other_invoice.status, 403);
    assert_eq!(
        other_invoice.json["error"],
        "Invoice does not belong to this client"
    );
    let entries = get("/api/v1/portal/time-entries", &read).await;
    assert_eq!(entries.status, 200, "{}", entries.json);
    assert_eq!(entries.json["time_entries"].as_array().unwrap().len(), 4);
    let billable = get("/api/v1/portal/time-entries?billable=yes", &read).await;
    assert_eq!(billable.json["time_entries"].as_array().unwrap().len(), 3);
    assert_eq!(
        billable.json["time_entries"][0]["duration_hours"],
        json!(0.5)
    );
    let messages = get("/api/v1/portal/messages", &read).await;
    assert_eq!(messages.status, 200, "{}", messages.json);
    let docs = get("/api/v1/portal/documents", &read).await;
    assert_eq!(docs.status, 200, "{}", docs.json);
    let denied_write = app
        .anonymous()
        .with_header("authorization", bearer(&read))
        .post("/api/v1/portal/messages", json!({"body": "not allowed"}))
        .await;
    assert_eq!(denied_write.status, 403);
    let denied_scope = portal_token(&app, admin_id, Some(acme), &["write:projects"]).await;
    assert_eq!(
        get("/api/v1/portal/projects", &denied_scope).await.status,
        403
    );
    assert_eq!(
        app.anonymous().get("/api/v1/portal/projects").await.status,
        401
    );
    let wrong_key = app
        .anonymous()
        .with_header("authorization", bearer("tt_madeup"))
        .get("/api/v1/portal/projects")
        .await;
    assert_eq!(wrong_key.status, 401);
    // A token that is bound to no client needs admin:all and a client_id.
    let unbound = portal_token(&app, admin_id, None, &["portal:read"]).await;
    assert_eq!(get("/api/v1/portal/projects", &unbound).await.status, 403);
    let admin_token = portal_token(&app, admin_id, None, &["admin:all"]).await;
    let by_param = get(
        &format!("/api/v1/portal/projects?client_id={bolt}"),
        &admin_token,
    )
    .await;
    assert_eq!(by_param.status, 200, "{}", by_param.json);
    assert_eq!(by_param.json["projects"][0]["name"], "Depot");

    // Write doors need portal:write.
    let write = portal_token(&app, admin_id, Some(acme), &["portal:write"]).await;
    let sent = app
        .anonymous()
        .with_header("authorization", bearer(&write))
        .post("/api/v1/portal/messages", json!({"body": "API hello"}))
        .await;
    assert_eq!(sent.status, 201, "{}", sent.json);
    assert_eq!(sent.json["message"]["sender_type"], "client");
    assert_eq!(sent.json["message"]["body"], "API hello");
    let missing = app
        .anonymous()
        .with_header("authorization", bearer(&write))
        .post("/api/v1/portal/messages", json!({}))
        .await;
    assert_eq!(missing.status, 400);
    let approved = app
        .anonymous()
        .with_header("authorization", bearer(&write))
        .post(
            &format!("/api/v1/portal/approvals/{approval_id}/approve"),
            json!({"comment": "ok"}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(approved.json["status"], "approved");
    let rejected = app
        .anonymous()
        .with_header("authorization", bearer(&write))
        .post(
            &format!("/api/v1/portal/approvals/{approval2}/reject"),
            json!({}),
        )
        .await;
    assert_eq!(rejected.status, 200, "{}", rejected.json);
    assert_eq!(rejected.json["status"], "rejected");
    assert_eq!(
        rejected.json["result"]["approval"]["rejection_reason"],
        "Rejected via API"
    );
    let twice = app
        .anonymous()
        .with_header("authorization", bearer(&write))
        .post(
            &format!("/api/v1/portal/approvals/{approval_id}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(twice.status, 400, "{}", twice.json);
}

#[tokio::test]
async fn set_password_and_the_survey_work_without_a_session() {
    let app = app().await;
    let _admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    let hash = twb_core::auth::hash_password("firstpass1").unwrap();
    let (token, _) = app
        .write(move |tx| {
            tx.execute(
                "UPDATE clients SET portal_enabled = 1, portal_username = 'acme-portal',
                     portal_password_hash = ?1 WHERE id = ?2",
                params![hash, acme],
            )?;
            twb_clients::helpers::generate_password_setup_token(tx, acme)
                .map(|token| (token, twb_core::Instant::now()))
        })
        .await;
    let info = app
        .anonymous()
        .get(&format!("{BASE}/set-password/{token}"))
        .await;
    assert_eq!(info.status, 200, "{}", info.json);
    assert_eq!(info.json["client_name"], "Acme");
    assert_eq!(info.json["portal_username"], "acme-portal");
    let bad = app
        .anonymous()
        .post(
            &format!("{BASE}/set-password"),
            json!({"token": "nope", "password": "password123", "password_confirm": "password123"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    let mismatch = app
        .anonymous()
        .post(
            &format!("{BASE}/set-password"),
            json!({"token": token, "password": "password123", "password_confirm": "password124"}),
        )
        .await;
    assert_eq!(mismatch.status, 400);
    assert_eq!(
        mismatch.json["fields"]["password_confirm"],
        "Passwords do not match."
    );
    let short = app
        .anonymous()
        .post(
            &format!("{BASE}/set-password"),
            json!({"token": token, "password": "short", "password_confirm": "short"}),
        )
        .await;
    assert_eq!(short.status, 400);
    assert_eq!(
        short.json["fields"]["password"],
        "Password must be at least 8 characters long."
    );
    let ok = app
        .anonymous()
        .post(
            &format!("{BASE}/set-password"),
            json!({"token": token, "password": "newpassword", "password_confirm": "newpassword"}),
        )
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    let reused = app
        .anonymous()
        .get(&format!("{BASE}/set-password/{token}"))
        .await;
    assert_eq!(reused.status, 400);
    let login = app
        .anonymous()
        .post(
            &format!("{BASE}/login"),
            json!({"username": "acme-portal", "password": "newpassword"}),
        )
        .await;
    assert_eq!(login.status, 200, "{}", login.json);

    // The public survey by token.
    let survey_token = "survey-token-1";
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO client_surveys (client_id, trigger, token, sent_at, expires_at, created_at, updated_at)
             VALUES (?1, 'invoice_paid', ?2, ?3, ?4, ?3, ?3)",
            params![acme, survey_token, now, now.add_seconds(86_400)],
        )?;
        Ok(())
    })
    .await;
    let form = app
        .anonymous()
        .get(&format!("{BASE}/survey/{survey_token}"))
        .await;
    assert_eq!(form.status, 200, "{}", form.json);
    assert_eq!(form.json["client_name"], "Acme");
    assert_eq!(form.json["survey"]["is_completed"], false);
    assert_eq!(
        app.anonymous()
            .get(&format!("{BASE}/survey/nope"))
            .await
            .status,
        404
    );
    let wrong = app
        .anonymous()
        .post(
            &format!("{BASE}/survey/{survey_token}"),
            json!({"nps_score": 11}),
        )
        .await;
    assert_eq!(wrong.status, 400);
    let submitted = app
        .anonymous()
        .post(
            &format!("{BASE}/survey/{survey_token}"),
            json!({"nps_score": "9", "comment": "  Great work  "}),
        )
        .await;
    assert_eq!(submitted.status, 200, "{}", submitted.json);
    assert_eq!(submitted.json["survey"]["nps_score"], 9);
    assert_eq!(submitted.json["survey"]["comment"], "Great work");
    assert_eq!(submitted.json["survey"]["is_completed"], true);
    let again = app
        .anonymous()
        .post(
            &format!("{BASE}/survey/{survey_token}"),
            json!({"nps_score": 1}),
        )
        .await;
    assert_eq!(again.status, 409, "{}", again.json);
    assert_eq!(again.json["code"], "survey_completed");
    let stored: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT nps_score FROM client_surveys WHERE token = ?1",
                [survey_token],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored, Some(9));
    let expired_token = "survey-token-2";
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO client_surveys (client_id, trigger, token, sent_at, expires_at, created_at, updated_at)
             VALUES (?1, 'project_close', ?2, ?3, ?4, ?3, ?3)",
            params![acme, expired_token, now, now.add_seconds(-86_400)],
        )?;
        Ok(())
    })
    .await;
    let expired = app
        .anonymous()
        .get(&format!("{BASE}/survey/{expired_token}"))
        .await;
    assert_eq!(expired.json["survey"]["is_expired"], true);
    let late = app
        .anonymous()
        .post(
            &format!("{BASE}/survey/{expired_token}"),
            json!({"nps_score": 10}),
        )
        .await;
    assert_eq!(late.status, 409, "{}", late.json);
    assert_eq!(late.json["code"], "survey_expired");
    let late_score: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT nps_score FROM client_surveys WHERE token = ?1",
                [expired_token],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(late_score, None);
}

#[tokio::test]
async fn payment_return_writes_the_ledger_and_pay_reports_the_gateway() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let a = portal_user(&app, acme).await;
    let b = portal_user(&app, bolt).await;
    let admin = app.admin().await;
    app.write(|tx| tx.set_setting("app_base_url", "http://office.test"))
        .await;
    let invoice = make_invoice(&admin, acme, "sent").await;
    let second = make_invoice(&admin, acme, "sent").await;

    let pay = a.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay.status, 200, "{}", pay.json);
    assert_eq!(pay.json["payable"], false);
    assert_eq!(
        pay.json["message"],
        "Online payment is not currently available. Please contact us for payment instructions."
    );
    let no_gateway = a
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(no_gateway.status, 200, "{}", no_gateway.json);
    assert_eq!(no_gateway.json["success"], false);
    assert_eq!(no_gateway.json["message"], "No payment gateway configured");
    let gateway = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO payment_gateways (name, provider, config, is_active, is_test_mode, created_at, updated_at)
                 VALUES ('Main', 'stripe', '{}', 1, 0, ?1, ?1)",
                [now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let pay = a.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay.json["payable"], true);
    assert_eq!(pay.json["provider"], "stripe");
    let checkout = a
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(checkout.status, 200, "{}", checkout.json);
    assert_eq!(checkout.json["success"], false);
    assert_eq!(checkout.json["message"], "Stripe API key not configured");
    assert_eq!(
        b.get(&format!("{BASE}/invoices/{invoice}/pay"))
            .await
            .status,
        404
    );

    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO payment_transactions (invoice_id, gateway_id, transaction_id, amount, currency,
                 status, payment_method, created_at, updated_at)
             VALUES (?1, ?2, 'trx_1', 1000000, 'EUR', 'completed', 'stripe', ?3, ?3)",
            params![invoice, gateway, now],
        )?;
        Ok(())
    })
    .await;
    let done = a
        .get(&format!(
            "{BASE}/payment/success?invoice_id={invoice}&token=trx_1"
        ))
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    assert_eq!(done.json["ledger_written"], true);
    assert_eq!(done.json["is_paid"], true);
    assert_eq!(
        done.json["message"],
        "Thank you! Your payment has been received."
    );
    let payments: (i64, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*), coalesce(max(gateway_transaction_id), '') FROM payments WHERE invoice_id = ?1",
                [invoice],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(payments, (1, "trx_1".to_owned()));
    let status: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT payment_status FROM invoices WHERE id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(status, "fully_paid");
    // Running the return again keeps one payment and one survey.
    let again = a
        .get(&format!(
            "{BASE}/payment/success?invoice_id={invoice}&token=trx_1"
        ))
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
    let surveys: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM client_surveys WHERE invoice_id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(surveys, 1);
    assert_eq!(
        b.get(&format!(
            "{BASE}/payment/success?invoice_id={invoice}&token=trx_1"
        ))
        .await
        .status,
        404
    );
    assert_eq!(
        a.get(&format!("{BASE}/payment/success?invoice_id=nope"))
            .await
            .status,
        400
    );
    // Without a token the bill stays open and the page says it is being processed.
    let pending = a
        .get(&format!("{BASE}/payment/success?invoice_id={second}"))
        .await;
    assert_eq!(pending.status, 200, "{}", pending.json);
    assert_eq!(pending.json["ledger_written"], false);
    assert_eq!(pending.json["is_paid"], false);
    assert_eq!(
        pending.json["message"],
        "Your payment is being processed. We will confirm once it is complete."
    );
    let paid_pay = a.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(paid_pay.json["payable"], false);
    assert_eq!(paid_pay.json["message"], "This invoice is already paid.");
    let paid_checkout = a
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(paid_checkout.status, 409);
}

async fn native_portal_client(app: &TestApp, client_id: i64, username: &str) -> Client {
    let hash = twb_core::auth::hash_password("clientpass1").unwrap();
    let uname = username.to_owned();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = ?1, portal_password_hash = ?2 WHERE id = ?3",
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
    let cookie = session_cookie(&login);
    app.anonymous()
        .with_header("cookie", format!("twb_session={cookie}"))
}

struct ClientRows {
    client_id: i64,
    project: i64,
    invoice: i64,
    approval: i64,
    notification: i64,
    document: i64,
    quote: i64,
}

async fn cross_client_refusals(app: &TestApp, attacker: &Client, owner: &ClientRows, issue: i64) {
    let before = app.mails().await.len();
    // Projects: comments of another client are not found.
    assert_eq!(
        attacker
            .get(&format!("{BASE}/projects/{}/comments", owner.project))
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .post(
                &format!("{BASE}/projects/{}/comments", owner.project),
                json!({"comment": "Peeking"}),
            )
            .await
            .status,
        404
    );
    // Invoices and their files.
    assert_eq!(
        attacker
            .get(&format!("{BASE}/invoices/{}", owner.invoice))
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .get(&format!("{BASE}/invoices/{}/pdf", owner.invoice))
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .get(&format!("{BASE}/invoices/{}/pay", owner.invoice))
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .post(
                &format!("{BASE}/invoices/{}/checkout", owner.invoice),
                json!({}),
            )
            .await
            .status,
        404
    );
    // Approvals.
    assert_eq!(
        attacker
            .get(&format!("{BASE}/approvals/{}", owner.approval))
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .post(
                &format!("{BASE}/approvals/{}/approve", owner.approval),
                json!({}),
            )
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .post(
                &format!("{BASE}/approvals/{}/reject", owner.approval),
                json!({"reason": "No"}),
            )
            .await
            .status,
        404
    );
    // Notifications.
    assert_eq!(
        attacker
            .post(
                &format!("{BASE}/notifications/{}/read", owner.notification),
                json!({}),
            )
            .await
            .status,
        404
    );
    // Documents.
    assert_eq!(
        attacker
            .get(&format!("{BASE}/documents/{}/download", owner.document))
            .await
            .status,
        404
    );
    // Issues.
    assert_eq!(
        attacker.get(&format!("{BASE}/issues/{issue}")).await.status,
        404
    );
    // Quotes (client doors in the quotes area).
    assert_eq!(
        attacker
            .get(&format!("/api/v1/client-portal/quotes/{}", owner.quote))
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .post(
                &format!("/api/v1/client-portal/quotes/{}/accept", owner.quote),
                json!({}),
            )
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .post(
                &format!("/api/v1/client-portal/quotes/{}/sign", owner.quote),
                json!({"signature_data": "data:image/png;base64,AAAA", "signed_by_name": "Pat"}),
            )
            .await
            .status,
        404
    );
    assert_eq!(
        attacker
            .post(
                &format!("/api/v1/client-portal/quotes/{}/reject", owner.quote),
                json!({"reason": "No"}),
            )
            .await
            .status,
        404
    );
    // Nothing was changed by the refused calls.
    let kept: (i64, i64, i64) = app
        .read({
            let owner = owner.client_id;
            move |r| {
                Ok(r.query_row(
                    "SELECT (SELECT count(*) FROM client_notifications WHERE client_id = ?1 AND is_read = 1),
                            (SELECT count(*) FROM quotes WHERE client_id = ?1 AND status <> 'draft' AND status <> 'sent'),
                            (SELECT count(*) FROM issues WHERE client_id = ?1 AND status <> 'open')",
                    [owner],
                    |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
                )?)
            }
        })
        .await;
    assert_eq!(kept, (0, 0, 0));
    let _ = before;
}

#[tokio::test]
async fn two_clients_never_reach_each_others_client_doors() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let mut rows = Vec::new();
    for (client_id, name) in [(acme, "Acme"), (bolt, "Bolt")] {
        let project = make_project(&app, client_id, &format!("{name} project"), "active").await;
        let invoice = make_invoice(&admin, client_id, "sent").await;
        let entry = make_entry(&app, admin_id, project, "2026-03-02", 3600, true).await;
        let approval = app
            .write(move |tx| twb_portal::store::request_approval(tx, entry, admin_id, None))
            .await
            .id;
        let notification = app
            .write(move |tx| {
                twb_portal::store::notify(
                    tx,
                    twb_portal::store::NewNotification {
                        client_id,
                        kind: "general".to_owned(),
                        title: "Hello".to_owned(),
                        message: "A notice".to_owned(),
                        link_url: None,
                        link_text: None,
                        metadata: json!({}),
                        send_email: false,
                    },
                )
            })
            .await
            .id;
        let document = app
            .write(move |tx| {
                tx.execute(
                    "INSERT INTO client_attachments (client_id, filename, original_filename, file_path, file_size,
                         mime_type, is_visible_to_client, uploaded_by, uploaded_at)
                     VALUES (?1, 'f.txt', 'f.txt', 'missing/file.txt', 1, 'text/plain', 1, ?2, ?3)",
                    params![client_id, admin_id, tx.now()],
                )?;
                Ok(tx.last_insert_rowid())
            })
            .await;
        let quote = admin
            .post(
                "/api/v1/quotes",
                json!({"client_id": client_id, "title": format!("{name} quote"),
                       "items": [{"description": "Work", "quantity": 1, "unit_price": 100}]}),
            )
            .await;
        assert_eq!(quote.status, 201, "{}", quote.json);
        let quote_id = quote.json["quote"]["id"].as_i64().unwrap();
        let shown = admin
            .put(
                &format!("/api/v1/quotes/{quote_id}"),
                json!({"visible_to_client": true}),
            )
            .await;
        assert_eq!(shown.status, 200, "{}", shown.json);
        rows.push(ClientRows {
            client_id,
            project,
            invoice,
            approval,
            notification,
            document,
            quote: quote_id,
        });
    }
    let a = native_portal_client(&app, acme, "acme-portal").await;
    let b = native_portal_client(&app, bolt, "bolt-portal").await;
    let issue_a = a
        .post(&format!("{BASE}/issues"), json!({"title": "Acme issue"}))
        .await;
    assert_eq!(issue_a.status, 201, "{}", issue_a.json);
    let issue_a = issue_a.json["issue"]["id"].as_i64().unwrap();
    let issue_b = b
        .post(&format!("{BASE}/issues"), json!({"title": "Bolt issue"}))
        .await;
    assert_eq!(issue_b.status, 201, "{}", issue_b.json);
    let issue_b = issue_b.json["issue"]["id"].as_i64().unwrap();

    // Each client reaches its own doors first.
    assert_eq!(
        a.get(&format!("{BASE}/invoices/{}", rows[0].invoice))
            .await
            .status,
        200
    );
    assert_eq!(
        b.get(&format!("{BASE}/invoices/{}", rows[1].invoice))
            .await
            .status,
        200
    );
    assert_eq!(
        a.get(&format!("/api/v1/client-portal/quotes/{}", rows[0].quote))
            .await
            .status,
        200
    );
    assert_eq!(
        b.get(&format!("/api/v1/client-portal/quotes/{}", rows[1].quote))
            .await
            .status,
        200
    );

    // Then each client tries every client door with the other client's ids.
    cross_client_refusals(&app, &a, &rows[1], issue_b).await;
    cross_client_refusals(&app, &b, &rows[0], issue_a).await;
}

// ---------------------------------------------------------------------------
// Paying online through the client page: one capture test for each provider
// ---------------------------------------------------------------------------

async fn pay_ready(app: &TestApp, provider: &str, config: Value) -> (Client, Client, i64) {
    let admin = app.admin().await;
    let acme = make_client(app, &format!("Pay {provider}")).await;
    let client = native_portal_client(app, acme, &format!("{provider}-portal")).await;
    app.write(|tx| tx.set_setting("app_base_url", "http://office.test"))
        .await;
    let gateway = admin
        .post(
            "/api/v1/payment-gateways",
            json!({
                "name": format!("{provider} gateway"),
                "provider": provider,
                "is_test_mode": true,
                "api_key": config.get("api_key").cloned().unwrap_or(Value::Null),
                "publishable_key": "pk_test_example",
                "webhook_secret": config.get("webhook_secret").cloned().unwrap_or(Value::Null),
                "client_id": config.get("client_id").cloned().unwrap_or(Value::Null),
                "client_secret": config.get("client_secret").cloned().unwrap_or(Value::Null),
                "webhook_id": config.get("webhook_id").cloned().unwrap_or(Value::Null),
            }),
        )
        .await;
    assert_eq!(gateway.status, 201, "{}", gateway.json);
    let invoice = make_invoice(&admin, acme, "sent").await;
    (admin, client, invoice)
}

async fn bill_is_paid(app: &TestApp, invoice: i64) -> (String, i64) {
    let status: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT coalesce(payment_status, '') FROM invoices WHERE id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    let payments: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM payments WHERE invoice_id = ?1 AND status = 'completed'",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    (status, payments)
}

#[tokio::test]
async fn a_client_pays_a_bill_online_with_stripe_from_the_client_page() {
    use twb_core::axum::Router;
    use twb_core::axum::http::Method;
    use twb_core::axum::routing::post;

    let app = app().await;
    let (_admin, client, invoice) = pay_ready(
        &app,
        "stripe",
        json!({"api_key": "sk_test_example", "webhook_secret": "whsec_example"}),
    )
    .await;
    let stand_in = Router::new().route(
        "/v1/checkout/sessions",
        post(|| async {
            twb_core::axum::Json(json!({
                "id": "cs_test_1",
                "url": "https://checkout.stripe.com/c/pay/cs_test_1",
                "status": "open"
            }))
        }),
    );
    app.stand_in(stand_in).await;

    let pay = client.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay.status, 200, "{}", pay.json);
    assert_eq!(pay.json["payable"], true);
    assert_eq!(pay.json["provider"], "stripe");
    let started = client
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true);
    assert_eq!(
        started.json["url"],
        "https://checkout.stripe.com/c/pay/cs_test_1"
    );
    assert_eq!(started.json["session_id"], "cs_test_1");

    // Stripe confirms the payment by webhook; the bill is paid once.
    let payload = json!({
        "id": "evt_1",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_test_1",
            "payment_intent": "pi_1",
            "currency": "eur",
            "amount_total": 10000,
            "metadata": {"invoice_id": invoice.to_string()}
        }}
    })
    .to_string();
    let now = app.read(|r| Ok(r.now().unix())).await;
    let signature = twb_onlinepay::stripe::sign_for_test("whsec_example", now, payload.as_bytes());
    let webhook = app
        .anonymous()
        .with_header("stripe-signature", format!("t={now},v1={signature}"))
        .send(
            Method::POST,
            "/api/v1/payment-gateways/stripe/webhook",
            "application/json",
            payload.into_bytes(),
        )
        .await;
    assert_eq!(webhook.status, 200, "{}", webhook.json);
    assert_eq!(
        bill_is_paid(&app, invoice).await,
        ("fully_paid".to_owned(), 1)
    );
    let pay = client.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay.json["payable"], false);
    assert_eq!(pay.json["message"], "This invoice is already paid.");
}

fn paypal_capture_stand_in(invoice: i64) -> twb_core::axum::Router {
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
            post(move |AxumPath(id): AxumPath<String>, headers: HeaderMap| async move {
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
                            "payments": {"captures": [{
                                "id": "CAP1",
                                "custom_id": invoice.to_string(),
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
            get(move |AxumPath(id): AxumPath<String>| async move {
                if id != "ORDER1" {
                    return (StatusCode::NOT_FOUND, Json(json!({"name": "RESOURCE_NOT_FOUND"})))
                        .into_response();
                }
                (StatusCode::OK, Json(json!({"id": "ORDER1", "status": "APPROVED", "purchase_units": [{"reference_id": invoice.to_string()}]}))).into_response()
            }),
        )
}

#[tokio::test]
async fn a_client_pays_a_bill_online_with_paypal_from_the_client_page() {
    let app = app().await;
    let (_admin, client, invoice) = pay_ready(
        &app,
        "paypal",
        json!({"client_id": "client_example", "client_secret": "secret_example", "webhook_id": "WH_example"}),
    )
    .await;
    app.stand_in(paypal_capture_stand_in(invoice)).await;

    let pay = client.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay.status, 200, "{}", pay.json);
    assert_eq!(pay.json["payable"], true);
    assert_eq!(pay.json["provider"], "paypal");
    let started = client
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true);
    assert_eq!(
        started.json["url"],
        "https://www.sandbox.paypal.com/checkoutnow?token=ORDER1"
    );
    assert_eq!(started.json["session_id"], "ORDER1");

    // The payer comes back to the client page; the client page captures the order.
    let done = client
        .get(&format!(
            "{BASE}/payment/success?invoice_id={invoice}&token=ORDER1"
        ))
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    assert_eq!(done.json["is_paid"], true);
    assert_eq!(done.json["ledger_written"], true);
    assert_eq!(
        done.json["message"],
        "Thank you! Your payment has been received."
    );
    assert_eq!(
        bill_is_paid(&app, invoice).await,
        ("fully_paid".to_owned(), 1)
    );
}

fn mollie_capture_stand_in() -> twb_core::axum::Router {
    use std::sync::{Arc, Mutex};
    use twb_core::axum::extract::Path as AxumPath;
    use twb_core::axum::http::{HeaderMap, StatusCode};
    use twb_core::axum::response::IntoResponse;
    use twb_core::axum::routing::{get, post};
    use twb_core::axum::{Json, Router};

    let created: Arc<Mutex<Value>> = Arc::new(Mutex::new(Value::Null));
    Router::new()
        .route(
            "/v2/payments",
            post({
                let created = created.clone();
                move |headers: HeaderMap, body: String| {
                    let created = created.clone();
                    async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        if auth != "Bearer test_mollie_key" {
                            return (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"title": "Invalid API key"})),
                            )
                                .into_response();
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({"title": "Body is not JSON"})),
                            )
                                .into_response();
                        };
                        *created.lock().unwrap() = payload.clone();
                        (
                            StatusCode::CREATED,
                            Json(json!({
                                "id": "tr_test1",
                                "resource": "payment",
                                "status": "open",
                                "amount": payload["amount"],
                                "description": payload["description"],
                                "metadata": payload["metadata"],
                                "_links": {
                                    "checkout": {"href": "https://www.mollie.com/checkout/tr_test1", "type": "text/html"},
                                    "self": {"href": "https://api.mollie.com/v2/payments/tr_test1", "type": "application/hal+json"}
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
            get({
                move |AxumPath(id): AxumPath<String>, headers: HeaderMap| {
                    let created = created.clone();
                    async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        if auth != "Bearer test_mollie_key" {
                            return (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"title": "Invalid API key"})),
                            )
                                .into_response();
                        }
                        if id != "tr_test1" {
                            return (
                                StatusCode::NOT_FOUND,
                                Json(json!({"title": "Payment not found"})),
                            )
                                .into_response();
                        }
                        let stored = created.lock().unwrap().clone();
                        (
                            StatusCode::OK,
                            Json(json!({
                                "id": "tr_test1",
                                "resource": "payment",
                                "status": "paid",
                                "amount": stored["amount"],
                                "description": stored["description"],
                                "metadata": stored["metadata"],
                                "_links": {
                                    "self": {"href": "https://api.mollie.com/v2/payments/tr_test1", "type": "application/hal+json"}
                                }
                            })),
                        )
                            .into_response()
                    }
                }
            }),
        )
}

#[tokio::test]
async fn a_client_pays_a_bill_online_with_mollie_from_the_client_page() {
    let app = app().await;
    let (_admin, client, invoice) =
        pay_ready(&app, "mollie", json!({"api_key": "test_mollie_key"})).await;
    app.stand_in(mollie_capture_stand_in()).await;

    let pay = client.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay.status, 200, "{}", pay.json);
    assert_eq!(pay.json["payable"], true);
    assert_eq!(pay.json["provider"], "mollie");
    let started = client
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true);
    assert_eq!(
        started.json["url"],
        "https://www.mollie.com/checkout/tr_test1"
    );
    assert_eq!(started.json["session_id"], "tr_test1");

    // Mollie confirms the payment by webhook; the bill is paid once.
    let webhook = app
        .anonymous()
        .send(
            twb_core::axum::http::Method::POST,
            "/api/v1/payment-gateways/mollie/webhook",
            "application/x-www-form-urlencoded",
            b"id=tr_test1".to_vec(),
        )
        .await;
    assert_eq!(webhook.status, 200, "{}", webhook.json);
    assert_eq!(webhook.json, json!({"status": "success"}));
    assert_eq!(
        bill_is_paid(&app, invoice).await,
        ("fully_paid".to_owned(), 1)
    );
}

#[tokio::test]
async fn a_client_api_key_is_closed_out_of_office_doors_and_open_on_its_portal_api() {
    let app = app().await;
    let admin = app.admin().await;
    let acme = make_client(&app, "Acme").await;
    // A portal-only account with an app token.
    let hash = twb_core::auth::hash_password("password123").unwrap();
    let (portal_only_id, portal_token) = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, created_at, is_active) VALUES ('portalonly', ?1, 'user', ?2, 1, 1, ?3, 1)",
                params![hash, acme, tx.now()],
            )?;
            let id = tx.last_insert_rowid();
            let (_, token) = twb_core::auth::create_api_token(tx, id, "App login", &["read:invoices"], None)?;
            Ok((id, token))
        })
        .await;
    assert!(portal_only_id > 0);
    let portal_key = app
        .anonymous()
        .with_header("authorization", format!("Bearer {portal_token}"));
    assert_eq!(portal_key.get("/api/v1/invoices").await.status, 403);
    assert_eq!(portal_key.get("/api/v1/me").await.status, 403);
    assert_eq!(portal_key.get("/api/v1/push/config").await.status, 403);

    // A key bound to the client: refused on office doors, accepted by the portal API doors.
    let portal_hash = twb_core::auth::hash_password("clientpass1").unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'acme-api',
                 portal_password_hash = ?1 WHERE id = ?2",
            params![portal_hash, acme],
        )?;
        Ok(())
    })
    .await;
    let admin_id = admin.user_id;
    let bound_token = app
        .write(move |tx| {
            let (_, token) = twb_core::auth::create_api_token(
                tx,
                admin_id,
                "Portal API",
                &["portal:read", "read:invoices"],
                None,
            )?;
            tx.execute(
                "UPDATE api_tokens SET client_id = ?1 WHERE id = (SELECT max(id) FROM api_tokens)",
                [acme],
            )?;
            Ok(token)
        })
        .await;
    let bound = app
        .anonymous()
        .with_header("authorization", format!("Bearer {bound_token}"));
    assert_eq!(bound.get("/api/v1/invoices").await.status, 403);
    let invoices = bound.get("/api/v1/portal/invoices").await;
    assert_eq!(invoices.status, 200, "{}", invoices.json);
}

// ------------------------------------------------------------------- repair tests (review 8)

async fn set_setting(app: &TestApp, key: &'static str, value: &'static str) {
    app.write(move |tx| tx.set_setting(key, value)).await;
}

async fn active_gateway(app: &TestApp, provider: &str, config: &str) {
    let provider = provider.to_owned();
    let config = config.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO payment_gateways (name, provider, config, is_active, is_test_mode, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, 0, ?4, ?4)",
            params![provider, provider, config, now],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn a_cancelled_or_written_off_invoice_is_not_offered_for_online_payment() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    active_gateway(&app, "stripe", "{}").await;
    let invoice = make_invoice(&admin, acme, "sent").await;
    let cancelled = admin
        .post(
            &format!("/api/v1/invoices/{invoice}/status"),
            json!({"new_status": "cancelled"}),
        )
        .await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.json);
    let pay_info = a.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay_info.status, 200, "{}", pay_info.json);
    assert_eq!(pay_info.json["payable"], false);
    let checkout = a
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(checkout.status, 409, "{}", checkout.json);

    let written = make_invoice(&admin, acme, "sent").await;
    let off = admin
        .post(
            &format!("/api/v1/invoices/{written}/write-off"),
            json!({"reason": "Uncollectable", "date": "2026-03-04"}),
        )
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    let pay_written = a.get(&format!("{BASE}/invoices/{written}/pay")).await;
    assert_eq!(pay_written.json["payable"], false);
    let checkout_written = a
        .post(&format!("{BASE}/invoices/{written}/checkout"), json!({}))
        .await;
    assert_eq!(checkout_written.status, 409, "{}", checkout_written.json);
}

#[tokio::test]
async fn an_overpaid_invoice_is_paid_in_the_portal_dashboard_tab_and_pay_info() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    active_gateway(&app, "stripe", "{}").await;
    let invoice = make_invoice(&admin, acme, "sent").await;
    let pay = admin
        .post(
            "/api/v1/payments",
            json!({"invoice_id": invoice, "amount": "120", "payment_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(pay.status, 201, "{}", pay.json);
    let status: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT payment_status FROM invoices WHERE id = ?1",
                [invoice],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(status, "overpaid");
    let dash = a.get(&format!("{BASE}/dashboard")).await;
    assert_eq!(dash.json["paid_invoice_amount"], json!(100));
    assert_eq!(dash.json["unpaid_invoice_amount"], json!(0));
    let paid_tab = a.get(&format!("{BASE}/invoices?status=paid")).await;
    assert_eq!(paid_tab.json["invoices"].as_array().unwrap().len(), 1);
    let pay_info = a.get(&format!("{BASE}/invoices/{invoice}/pay")).await;
    assert_eq!(pay_info.json["payable"], false);
    let checkout = a
        .post(&format!("{BASE}/invoices/{invoice}/checkout"), json!({}))
        .await;
    assert_eq!(checkout.status, 409, "{}", checkout.json);
}

#[tokio::test]
async fn a_tax_line_amount_is_visible_to_a_portal_client() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    let inv = admin
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": acme,
                "tax_rate": "21",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(inv.status, 201, "{}", inv.json);
    let id = inv.json["invoice"]["id"].as_i64().unwrap();
    let detail = a.get(&format!("{BASE}/invoices/{id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    let line = &detail.json["invoice"]["tax_lines"][0];
    assert_eq!(line["amount"], json!(21));
    assert_eq!(detail.json["invoice"]["tax_amount"], json!(21));
}

fn totp_code(secret: &str) -> String {
    let bytes = twb_users::totp::base32_decode(secret).unwrap();
    let now = twb_core::Instant::parse("2026-03-04T10:00:00Z")
        .unwrap()
        .unix();
    twb_users::totp::code_at(&bytes, (now / 30) as u64).unwrap()
}

#[tokio::test]
async fn a_portal_login_follows_second_step_company_sign_in_and_blocked_rules() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let secret = "JBSWY3DPEHPK3PXP";
    let hash = twb_core::auth::hash_password("password123").unwrap();
    let (user_id, inactive_id, oidc_id) = app
        .write(move |tx| {
            let now = tx.now();
            let sealed = tx.seal(secret)?;
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, two_factor_enabled, two_factor_secret, two_factor_confirmed_at,
                     created_at, is_active)
                 VALUES ('secureuser', ?1, 'user', ?2, 1, 0, 1, ?3, ?4, ?4, 1)",
                params![hash, acme, sealed, now],
            )?;
            let secure = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, created_at, is_active)
                 VALUES ('blockeduser', ?1, 'user', ?2, 1, 0, ?3, 0)",
                params![hash, acme, now],
            )?;
            let inactive = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO users (username, password_hash, role, client_id, client_portal_enabled,
                     portal_only, auth_provider, created_at, is_active)
                 VALUES ('outsideuser', ?1, 'user', ?2, 1, 0, 'saml', ?3, 1)",
                params![hash, acme, now],
            )?;
            let outside = tx.last_insert_rowid();
            Ok((secure, inactive, outside))
        })
        .await;
    let nobody = app.anonymous();

    // Password alone is never a session for a person with two-step sign-in.
    let asked = nobody
        .post(
            &format!("{BASE}/login"),
            json!({"username": "secureuser", "password": "password123"}),
        )
        .await;
    assert_eq!(asked.status, 200, "{}", asked.json);
    assert_eq!(asked.json, json!({"second_step": true}));
    assert!(!asked.headers.contains_key("set-cookie"));
    let wrong = nobody
        .post(
            &format!("{BASE}/login"),
            json!({"username": "secureuser", "password": "password123", "code": "000000"}),
        )
        .await;
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.json["code"], "wrong_code");
    let code = totp_code(secret);
    let good = nobody
        .post(
            &format!("{BASE}/login"),
            json!({"username": "secureuser", "password": "password123", "code": code}),
        )
        .await;
    assert_eq!(good.status, 200, "{}", good.json);
    assert_eq!(good.json["user_id"], user_id);
    let cookie = session_cookie(&good);
    let me = app
        .anonymous()
        .with_header("cookie", format!("twb_session={cookie}"))
        .get("/api/v1/me")
        .await;
    assert_eq!(me.status, 200, "{}", me.json);

    // A blocked account and an account from outside never sign in with a local password.
    let blocked = nobody
        .post(
            &format!("{BASE}/login"),
            json!({"username": "blockeduser", "password": "password123"}),
        )
        .await;
    assert_eq!(blocked.status, 401);
    let outside = nobody
        .post(
            &format!("{BASE}/login"),
            json!({"username": "outsideuser", "password": "password123"}),
        )
        .await;
    assert_eq!(outside.status, 401);
    let _ = inactive_id;
    let _ = oidc_id;

    // Company sign-in only refuses the local password on the client page too.
    let local = app.member().await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1, portal_only = 0 WHERE id = ?2",
            params![acme, local.user_id],
        )?;
        Ok(())
    })
    .await;
    // The member has no password hash; set one.
    let hash = twb_core::auth::hash_password("password123").unwrap();
    let uid = local.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![hash, uid],
        )?;
        Ok(())
    })
    .await;
    set_setting(&app, "auth_method", "oidc").await;
    let refused = nobody
        .post(
            &format!("{BASE}/login"),
            json!({"username": local.username, "password": "password123"}),
        )
        .await;
    assert_eq!(refused.status, 401, "{}", refused.json);
    set_setting(&app, "auth_method", "local").await;
    let allowed = nobody
        .post(
            &format!("{BASE}/login"),
            json!({"username": local.username, "password": "password123"}),
        )
        .await;
    assert_eq!(allowed.status, 200, "{}", allowed.json);
}

#[tokio::test]
async fn a_survey_that_is_done_or_expired_refuses_a_second_answer() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let admin = app.admin().await;
    let (done, expired, fresh) = app
        .write(move |tx| {
            let now = tx.now();
            let insert = |token: &str, responded: Option<twb_core::Instant>, expires: Option<twb_core::Instant>| -> twb_core::Result<i64> {
                tx.execute(
                    "INSERT INTO client_surveys (client_id, trigger, token, nps_score, comment, sent_at,
                         responded_at, expires_at, created_at, updated_at)
                     VALUES (?1, 'invoice_paid', ?2, NULL, NULL, ?3, ?4, ?5, ?3, ?3)",
                    params![acme, token, now, responded, expires],
                )?;
                Ok(tx.last_insert_rowid())
            };
            let done = insert("done-token", Some(now), Some(now.add_seconds(86_400)))?;
            let expired = insert("expired-token", None, Some(now.add_seconds(-60)))?;
            let fresh = insert("fresh-token", None, Some(now.add_seconds(86_400)))?;
            Ok((done, expired, fresh))
        })
        .await;
    let reply = admin
        .post(
            &format!("{BASE}/survey/done-token"),
            json!({"nps_score": 9}),
        )
        .await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert_eq!(reply.json["code"], "survey_completed");
    let reply = admin
        .post(
            &format!("{BASE}/survey/expired-token"),
            json!({"nps_score": 9}),
        )
        .await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert_eq!(reply.json["code"], "survey_expired");
    let reply = admin
        .post(
            &format!("{BASE}/survey/fresh-token"),
            json!({"nps_score": 8, "comment": "Good"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Thank you for your feedback!");
    let scores: Vec<(i64, Option<i64>)> = app
        .read(move |r| {
            let mut q = r.prepare("SELECT id, nps_score FROM client_surveys ORDER BY id")?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    let done_score = scores.iter().find(|(id, _)| *id == done).unwrap().1;
    let expired_score = scores.iter().find(|(id, _)| *id == expired).unwrap().1;
    let fresh_score = scores.iter().find(|(id, _)| *id == fresh).unwrap().1;
    assert_eq!(
        (done_score, expired_score, fresh_score),
        (None, None, Some(8))
    );
}

#[tokio::test]
async fn an_approval_change_logs_before_and_after() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let project = make_project(&app, acme, "Site", "active").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    let entry = make_entry(&app, a.user_id, project, "2026-03-02", 3600, true).await;
    let admin_id = admin.user_id;
    let approval_id = app
        .write(move |tx| twb_portal::store::request_approval(tx, entry, admin_id, None))
        .await
        .id;
    let approved = a
        .post(
            &format!("{BASE}/approvals/{approval_id}/approve"),
            json!({"comment": "Looks right"}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    let (old, new): (Option<String>, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT full_old_state, full_new_state FROM audit_logs
                 WHERE entity_type = 'client_time_approval' AND entity_id = ?1 AND action = 'updated'
                 ORDER BY id DESC LIMIT 1",
                [approval_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    let old: Value = serde_json::from_str(old.as_deref().unwrap()).unwrap();
    let new: Value = serde_json::from_str(new.as_deref().unwrap()).unwrap();
    assert_eq!(old["status"], "pending");
    assert_eq!(new["status"], "approved");
}

#[tokio::test]
async fn a_visible_quote_sends_one_mail_per_contact() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let admin = app.admin().await;
    add_prefs_and_contact(&app, acme, "pat@acme.test").await;
    let quote = admin
        .post(
            "/api/v1/quotes",
            json!({"client_id": acme, "title": "One mail", "items": [{"description": "Work", "quantity": 1, "unit_price": 100}]}),
        )
        .await;
    assert_eq!(quote.status, 201, "{}", quote.json);
    let qid = quote.json["quote"]["id"].as_i64().unwrap();
    let before = app.mails().await.len();
    let upd = admin
        .put(
            &format!("/api/v1/quotes/{qid}"),
            json!({"visible_to_client": true}),
        )
        .await;
    assert_eq!(upd.status, 200, "{}", upd.json);
    let mails = app.mails().await.split_off(before);
    let to_pat = mails
        .iter()
        .filter(|m| m.to == vec!["pat@acme.test".to_owned()])
        .count();
    assert_eq!(to_pat, 1, "one mail per contact, got {mails:#?}");
}

#[tokio::test]
async fn the_portal_api_checks_the_token_address_rate_limit_and_usage() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    make_project(&app, acme, "Site", "active").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET portal_enabled = 1, portal_username = 'acme-api',
                 portal_password_hash = 'x' WHERE id = ?1",
            [acme],
        )?;
        Ok(())
    })
    .await;
    let admin = app.admin().await;
    let token = portal_token(&app, admin.user_id, Some(acme), &["portal:read"]).await;
    let id: i64 = app
        .read(|r| Ok(r.query_row("SELECT max(id) FROM api_tokens", [], |x| x.get(0))?))
        .await;
    let key = app.anonymous().with_header("authorization", bearer(&token));
    // Wrong address is refused.
    app.write(move |tx| {
        tx.execute(
            "UPDATE api_tokens SET ip_whitelist = '192.0.2.9' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(key.get("/api/v1/portal/projects").await.status, 401);
    // Right address passes, counts a use, and holds the per-minute limit.
    app.write(move |tx| {
        tx.execute(
            "UPDATE api_tokens SET ip_whitelist = '127.0.0.1' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(key.get("/api/v1/portal/projects").await.status, 200);
    let (uses, used_at): (i64, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT usage_count, last_used_at FROM api_tokens WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(uses, 1);
    assert!(used_at.is_some(), "usage date is recorded");
    for _ in 0..99 {
        assert_eq!(key.get("/api/v1/portal/projects").await.status, 200);
    }
    let limited = key.get("/api/v1/portal/projects").await;
    assert_eq!(limited.status, 429, "{}", limited.json);
}

mod paypal_stand_in {
    use std::sync::Arc;
    use twb_core::axum::Router;
    use twb_core::axum::extract::State;
    use twb_core::axum::http::StatusCode;
    use twb_core::axum::response::{IntoResponse, Response};
    use twb_core::axum::routing::post;
    use twb_core::serde_json::{Value, json};

    async fn token() -> Response {
        (
            StatusCode::OK,
            twb_core::axum::Json(json!({
                "access_token": "STUB_TOKEN",
                "token_type": "Bearer",
                "expires_in": 3600
            })),
        )
            .into_response()
    }

    async fn capture(State(amount): State<Arc<String>>) -> Response {
        (
            StatusCode::CREATED,
            twb_core::axum::Json(json!({
                "id": "ORDER1",
                "status": "COMPLETED",
                "purchase_units": [{
                    "reference_id": "1",
                    "custom_id": "1",
                    "payments": {"captures": [{
                        "id": "CAP-STUB",
                        "status": "COMPLETED",
                        "amount": {"currency_code": "EUR", "value": amount.as_str()}
                    }]}
                }]
            })),
        )
            .into_response()
    }

    pub async fn start(app: &twb_core::testing::TestApp, amount: &str) {
        let router = Router::new()
            .route("/v1/oauth2/token", post(token))
            .route("/v2/checkout/orders/{id}/capture", post(capture))
            .with_state(Arc::new(amount.to_owned()));
        let _ = app.stand_in(router).await;
    }

    #[allow(dead_code)]
    fn _shape(_: Value) {}
}

#[tokio::test]
async fn a_paypal_return_for_another_clients_invoice_refuses_before_capture() {
    let app = app().await;
    let acme = make_client(&app, "Acme").await;
    let bolt = make_client(&app, "Bolt").await;
    let a = portal_user(&app, acme).await;
    let admin = app.admin().await;
    let _own = make_invoice(&admin, acme, "sent").await;
    let victim = make_invoice(&admin, bolt, "sent").await;
    active_gateway(
        &app,
        "paypal",
        r#"{"client_id":"cid","client_secret":"csec"}"#,
    )
    .await;
    paypal_stand_in::start(&app, "100.00").await;
    let reply = a
        .get(&format!(
            "{BASE}/payment/success?invoice_id={victim}&token=ORDER1"
        ))
        .await;
    assert_eq!(reply.status, 404, "{}", reply.json);
    let (payments, status): (i64, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT (SELECT count(*) FROM payments WHERE invoice_id = ?1),
                        (SELECT payment_status FROM invoices WHERE id = ?1)",
                [victim],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(payments, 0);
    assert_eq!(status, "unpaid");
}
