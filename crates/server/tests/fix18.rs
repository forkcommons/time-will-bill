//! fix18: files and mails follow the price rule. A person who may not see prices or costs gets no
//! file and no office mail with amounts; mails to clients stay as they are.

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(twb_server::areas()).await
}

async fn sql(app: &TestApp, text: String) {
    app.write(move |tx| {
        tx.execute(&text, [])?;
        Ok(())
    })
    .await;
}

async fn make_client(app: &TestApp) -> i64 {
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (name, email, status, created_at, updated_at)
             VALUES ('Acme', 'client@example.test', 'active', ?1, ?1)",
            params![tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

/// A member (no `see_prices`, no `see_costs`) with an address for mails.
async fn plain_member(app: &TestApp, name: &str) -> Client {
    let member = app.member().await;
    sql(
        app,
        format!(
            "UPDATE users SET email = '{name}@example.test', email_notifications = 1 WHERE id = {}",
            member.user_id
        ),
    )
    .await;
    member
}

async fn make_bill(admin: &Client, client: i64) -> i64 {
    let reply = admin
        .post(
            "/api/v1/invoices",
            json!({
                "client_id": client,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "4321"}]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["invoice"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn a_person_without_see_prices_sends_a_bill_and_gets_no_file_and_no_amounts() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app).await;
    let bill = make_bill(&admin, client).await;
    let member = plain_member(&app, "sender").await;
    sql(
        &app,
        format!(
            "UPDATE invoices SET created_by = {} WHERE id = {bill}",
            member.user_id
        ),
    )
    .await;

    let sent = member
        .post(&format!("/api/v1/invoices/{bill}/send-email"), json!({}))
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert!(!sent.json.to_string().contains("4321"), "{}", sent.json);
    let mails = app.mails().await;
    let mail = mails.last().unwrap();
    assert_eq!(mail.to, vec!["client@example.test".to_owned()]);
    assert!(mail.text.contains("4321"), "the client sees the total");
    assert!(mail.attachments[0].bytes.starts_with(b"%PDF"));
    let history = member.get(&format!("/api/v1/invoices/{bill}")).await;
    assert_eq!(history.status, 200, "{}", history.json);
    assert!(
        !history.json.to_string().contains("4321"),
        "{}",
        history.json
    );

    let copy: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM invoice_sent_copies WHERE invoice_id = ?1",
                [bill],
                |x| x.get(0),
            )?)
        })
        .await;
    for path in [
        format!("/api/v1/invoices/{bill}/pdf"),
        format!("/api/v1/invoices/{bill}/sent-copies/{copy}"),
    ] {
        let refused = member.get(&path).await;
        assert_eq!(refused.status, 403, "{path}");
        assert!(refused.json.to_string().contains("You may not see prices"));
        assert_eq!(admin.get(&path).await.status, 200, "{path}");
    }
}

#[tokio::test]
async fn an_order_pdf_needs_the_right_to_see_costs() {
    let app = app().await;
    let admin = app.admin().await;
    let order = app
        .write(|tx| {
            tx.execute(
                "INSERT INTO suppliers (code, name, is_active, created_by, created_at, updated_at)
                 VALUES ('S', 'Supply', 1, 1, ?1, ?1)",
                params![tx.now()],
            )?;
            let supplier = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO purchase_orders (po_number, supplier_id, status, order_date, subtotal,
                     tax_amount, shipping_cost, total_amount, currency_code, created_by, created_at, updated_at)
                 VALUES ('PO-1', ?1, 'draft', '2026-03-01', 0, 0, 0, 0, 'EUR', 1, ?2, ?2)",
                params![supplier, tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let path = format!("/api/v1/inventory/purchase-orders/{order}/pdf");
    let buyer = app
        .with_permissions(&["view_inventory", "see_prices"])
        .await;
    let refused = buyer.get(&path).await;
    assert_eq!(refused.status, 403);
    assert!(refused.json.to_string().contains("You may not see costs"));
    assert_eq!(admin.get(&path).await.status, 200);
}

async fn make_quote(admin: &Client, client: i64) -> i64 {
    let reply = admin
        .post(
            "/api/v1/quotes",
            json!({"client_id": client, "title": "Plan", "visible_to_client": true,
                   "items": [{"description": "Design", "quantity": 1, "unit_price": 4321}]}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["quote"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn a_quote_attachment_needs_see_prices_in_the_office() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app).await;
    let quote = make_quote(&admin, client).await;
    let maker = plain_member(&app, "maker").await;
    sql(
        &app,
        format!(
            "UPDATE quotes SET created_by = {} WHERE id = {quote}",
            maker.user_id
        ),
    )
    .await;
    let stored = app
        .app
        .files()
        .save(
            "quote_attachments",
            "plan.pdf",
            b"%PDF-1.4 4321",
            twb_core::files::Rules::DOCUMENTS,
        )
        .await
        .unwrap()
        .path;
    let file = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO quote_attachments (quote_id, filename, original_filename, file_path,
                     file_size, uploaded_by, is_visible_to_client, uploaded_at)
                 VALUES (?1, 'plan.pdf', 'plan.pdf', ?3, 13, 1, 1, ?2)",
                params![quote, tx.now(), stored],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let path = format!("/api/v1/quotes/attachments/{file}/download");
    assert_eq!(maker.get(&path).await.status, 403);
    assert_eq!(
        maker
            .get(&format!("/api/v1/quotes/{quote}/pdf"))
            .await
            .status,
        403
    );
    assert_eq!(admin.get(&path).await.status, 200);
}

/// The mails sent since `from` to this address, as one text (subject, text and HTML).
async fn mail_to(app: &TestApp, from: usize, address: &str) -> String {
    app.mails()
        .await
        .into_iter()
        .skip(from)
        .filter(|m| m.to.iter().any(|t| t == address))
        .map(|m| {
            format!(
                "{}\n{}\n{}\n",
                m.subject,
                m.text,
                m.html.unwrap_or_default()
            )
        })
        .collect()
}

#[tokio::test]
async fn office_quote_mails_carry_amounts_only_with_the_right() {
    let app = app().await;
    let admin = app.admin().await;
    sql(
        &app,
        format!(
            "UPDATE users SET email = 'boss@example.test', email_notifications = 1 WHERE id = {}",
            admin.user_id
        ),
    )
    .await;
    let client = make_client(&app).await;
    let quote = make_quote(&admin, client).await;
    let maker = plain_member(&app, "maker").await;
    sql(
        &app,
        format!(
            "UPDATE quotes SET created_by = {} WHERE id = {quote}",
            maker.user_id
        ),
    )
    .await;
    type Send = fn(&twb_core::db::Tx, &twb_quotes::store::Quote) -> twb_core::Result<()>;
    let to_maker: [(&str, Send); 5] = [
        ("sent", twb_quotes::email::quote_sent),
        ("accepted", twb_quotes::email::quote_accepted),
        ("rejected", twb_quotes::email::quote_rejected),
        ("expired", twb_quotes::email::quote_expired),
        ("approved", twb_quotes::email::quote_approved),
    ];
    for (name, send) in to_maker {
        let from = app.mails().await.len();
        app.write(move |tx| send(tx, &twb_quotes::store::get(tx, quote)?))
            .await;
        let seen = mail_to(&app, from, "maker@example.test").await;
        assert!(
            seen.contains("Plan") || seen.contains("approved"),
            "{name}: {seen}"
        );
        assert!(!seen.contains("4321"), "{name}: {seen}");
        assert!(!seen.contains("Total"), "{name}: {seen}");
    }
    let from = app.mails().await.len();
    let maker_id = maker.user_id;
    app.write(move |tx| {
        let q = twb_quotes::store::get(tx, quote)?;
        twb_quotes::email::quote_approval_rejected(tx, &q)?;
        twb_quotes::email::quote_expiring_to_user(tx, &q, maker_id, 3)?;
        twb_quotes::email::quote_rejected_to_user(tx, &q, maker_id)?;
        twb_quotes::email::quote_expired_to_user(tx, &q, maker_id)?;
        Ok(())
    })
    .await;
    let seen = mail_to(&app, from, "maker@example.test").await;
    assert!(!seen.is_empty() && !seen.contains("4321"), "{seen}");

    // With the right: the amount is there. Without it at the moment of sending: it is not.
    for (with_right, expected) in [(true, true), (false, false)] {
        if !with_right {
            sql(
                &app,
                "DELETE FROM role_permissions WHERE permission_id IN
                     (SELECT id FROM permissions WHERE name = 'see_prices')
                   AND role_id IN (SELECT id FROM roles WHERE name IN ('admin', 'super_admin'))"
                    .to_owned(),
            )
            .await;
        }
        let from = app.mails().await.len();
        app.write(move |tx| {
            let q = twb_quotes::store::get(tx, quote)?;
            twb_quotes::email::quote_approval_request(tx, &q)?;
            twb_quotes::email::client_accepted(tx, &q, "Acme", "Accepted")?;
            twb_quotes::email::client_rejected(tx, &q, "Acme", None)
        })
        .await;
        let seen = mail_to(&app, from, "boss@example.test").await;
        assert!(seen.contains("Plan"), "{seen}");
        assert_eq!(seen.contains("4321"), expected, "{seen}");
    }

    // The client's mail stays as it is.
    let from = app.mails().await.len();
    let sent = admin
        .post(
            &format!("/api/v1/quotes/{quote}/send-email"),
            json!({"recipient_email": "client@example.test"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert!(
        mail_to(&app, from, "client@example.test")
            .await
            .contains("4321")
    );
}

#[tokio::test]
async fn the_late_bill_mail_to_the_office_carries_the_amount_only_with_the_right() {
    let app = app().await;
    let admin = app.admin().await;
    sql(
        &app,
        format!(
            "UPDATE users SET email = 'boss@example.test', email_notifications = 1,
                 notification_overdue_invoices = 1 WHERE id = {}",
            admin.user_id
        ),
    )
    .await;
    let client = make_client(&app).await;
    let bill = make_bill(&admin, client).await;
    let maker = plain_member(&app, "maker").await;
    sql(
        &app,
        format!(
            "UPDATE users SET notification_overdue_invoices = 1 WHERE id = {}",
            maker.user_id
        ),
    )
    .await;
    sql(
        &app,
        format!(
            "UPDATE invoices SET created_by = {}, status = 'sent', due_date = '2026-01-01'
             WHERE id = {bill}",
            maker.user_id
        ),
    )
    .await;
    app.set_now("2026-03-04T10:00:00Z");
    app.run_job("check_overdue_invoices").await;
    let boss = mail_to(&app, 0, "boss@example.test").await;
    assert!(
        boss.contains("days overdue") && boss.contains("4321"),
        "{boss}"
    );
    let seen = mail_to(&app, 0, "maker@example.test").await;
    assert!(seen.contains("days overdue"), "{seen}");
    assert!(!seen.contains("4321") && !seen.contains("Amount"), "{seen}");
}

#[tokio::test]
async fn a_budget_alert_to_the_office_address_keeps_the_amounts() {
    let app = app().await;
    let _admin = app.admin().await;
    let client = make_client(&app).await;
    app.write(|tx| tx.set_setting("company_email", "office@example.test"))
        .await;
    let project = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, hourly_rate, budget_amount,
                     budget_threshold_percent, created_at, updated_at)
                 VALUES ('Web', ?1, 'active', 1, 1000000, 43210000, 80, ?2, ?2)",
                params![client, tx.now()],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                     duration_seconds, billable, billable_rate, created_at, updated_at)
                 VALUES (1, ?1, ?2, ?3, ?3, 180000, 1, 1000000, ?3, ?3)",
                params![id, tx.today()?, tx.now()],
            )?;
            Ok(id)
        })
        .await;
    app.write(move |tx| twb_budgets::store::check_budget_alerts(tx, project).map(|_| ()))
        .await;
    let office = mail_to(&app, 0, "office@example.test").await;
    assert!(office.contains("Budget alert"), "{office}");
    // The amount over budget: 5000.00 spent of 4321.00.
    assert!(office.contains("679.00"), "{office}");
}

#[tokio::test]
async fn the_entity_preview_and_another_persons_export_need_the_right() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&app).await;
    make_bill(&admin, client).await;
    let entity: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT billing_entity_id FROM invoices WHERE billing_entity_id IS NOT NULL LIMIT 1",
                [],
                |x| x.get(0),
            )
            .unwrap_or(1))
        })
        .await;
    let settings_only = app.with_permissions(&["manage_settings"]).await;
    let preview = format!("/api/v1/legal-entities/{entity}/preview-pdf");
    assert_eq!(settings_only.get(&preview).await.status, 403);

    // The owner needs the rights at the moment of the download too.
    let member = app.with_permissions(&["see_prices", "see_costs"]).await;
    let member_id = member.user_id;
    let export = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO data_exports (user_id, export_type, export_format, status, file_path,
                     created_at) VALUES (?1, 'filtered', 'json', 'completed', 'none', ?2)",
                params![member_id, tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let path = format!("/api/v1/exports/{export}/download");
    // The owner passes the rule (the file itself is not there: 404).
    assert_eq!(member.get(&path).await.status, 404);
    sql(
        &app,
        "DELETE FROM role_permissions WHERE permission_id IN
             (SELECT id FROM permissions WHERE name = 'see_costs')
           AND role_id IN (SELECT id FROM roles WHERE name IN ('admin', 'super_admin'))"
            .to_owned(),
    )
    .await;
    assert_eq!(admin.get(&path).await.status, 403);
}
