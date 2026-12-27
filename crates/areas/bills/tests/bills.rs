//! Bills through the real doors. The clock is 2026-03-04 10:00 UTC, the money EUR.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/invoices";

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
        twb_stock::area(),
        twb_bills::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at, custom_fields)
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL),
                    (2, 'Bolt', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, hourly_rate, created_at, updated_at)
             VALUES (1, 'Web', 1, 1000000, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'App', 1, 800000, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (3, 'Other', 2, 500000, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

/// A finished, billable hour entry on a project.
async fn entry(app: &TestApp, user: i64, project: i64, day: &str, seconds: i64) -> i64 {
    let day = day.to_owned();
    app.write(move |tx| {
        let start = format!("{day}T08:00:00Z");
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
               duration_seconds, billable, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 'work', ?4, ?4)",
            params![
                user,
                project,
                day,
                start,
                format!("{day}T18:00:00Z"),
                seconds
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn count(app: &TestApp, sql: &'static str) -> i64 {
    app.read(move |r| Ok(r.query_row(sql, [], |x| x.get(0))?))
        .await
}

async fn make(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["invoice"].clone()
}

fn two_lines() -> Value {
    json!({
        "client_id": 1,
        "tax_rate": "19",
        "lines": [
            { "description": "Design", "quantity": "2", "unit_price": "100" },
            { "description": "Hosting", "quantity": "1", "unit_price": "10.01" },
        ],
    })
}

fn id(v: &Value) -> i64 {
    v["id"].as_i64().expect("id")
}

fn money(v: &Value) -> f64 {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| v.as_f64())
        .unwrap_or_else(|| panic!("no number: {v}"))
}

async fn status(who: &Client, invoice: i64, new: &str) -> (u16, Value) {
    let reply = who
        .post(
            &format!("{BASE}/{invoice}/status"),
            json!({ "new_status": new }),
        )
        .await;
    (reply.status, reply.json)
}

#[tokio::test]
async fn a_new_bill_has_its_number_sums_and_due_date() {
    let app = app().await;
    let admin = app.admin().await;
    let inv = make(&admin, two_lines()).await;
    assert_eq!(inv["status"], "draft");
    assert_eq!(money(&inv["subtotal"]), 210.01);
    assert_eq!(money(&inv["tax_amount"]), 39.90);
    assert_eq!(money(&inv["total_amount"]), 249.91);
    assert_eq!(inv["client_name"], "Acme");
    assert_eq!(inv["items"].as_array().map(Vec::len), Some(2));
    let second = make(&admin, two_lines()).await;
    assert_ne!(inv["invoice_number"], second["invoice_number"]);

    let list = admin.get(BASE).await;
    assert_eq!(list.json["pagination"]["total"], 2);
    assert_eq!(money(&list.json["summary"][0]["total_amount"]), 499.82);
}

#[tokio::test]
async fn wrong_input_is_refused_with_the_field() {
    let app = app().await;
    let admin = app.admin().await;
    for (body, field) in [
        (json!({}), "client_id"),
        (json!({ "client_id": 9 }), "client_id"),
        (json!({ "client_id": 1, "project_id": 3 }), "project_id"),
        (json!({ "client_id": 1, "tax_rate": "-1" }), "tax_rate"),
        (
            json!({ "client_id": 1, "currency_code": "XXQ" }),
            "currency_code",
        ),
        (
            json!({ "client_id": 1, "issue_date": "2026-03-04", "due_date": "2026-03-01" }),
            "due_date",
        ),
        (
            json!({ "client_id": 1, "lines": [{ "description": " " }] }),
            "description",
        ),
    ] {
        let reply = admin.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert!(
            reply.json.to_string().contains(field),
            "{body}: {}",
            reply.json
        );
    }
    assert_eq!(count(&app, "SELECT count(*) FROM invoices").await, 0);
    // A line typed on the draft page is never below 0 (a whole bill sent in may carry such lines).
    let draft = id(&make(&admin, two_lines()).await);
    let reply = admin
        .post(
            &format!("{BASE}/{draft}/lines"),
            json!({ "description": "x", "quantity": "-1" }),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert!(
        reply.json.to_string().contains("quantity"),
        "{}",
        reply.json
    );
}

#[tokio::test]
async fn two_people_at_the_same_time_get_two_numbers() {
    let app = app().await;
    let a = app.admin().await;
    let b = app.manager().await;
    let body = json!({ "client_id": 1 });
    let (one, two, three, four) = tokio::join!(
        a.post(BASE, body.clone()),
        b.post(BASE, body.clone()),
        a.post(BASE, body.clone()),
        b.post(BASE, body.clone()),
    );
    for reply in [one, two, three, four] {
        assert_eq!(reply.status, 201, "{}", reply.json);
    }
    assert_eq!(
        count(&app, "SELECT count(DISTINCT invoice_number) FROM invoices").await,
        4
    );
    let same = a
        .post(BASE, json!({ "client_id": 1, "invoice_number": "A-7" }))
        .await;
    assert_eq!(same.status, 201, "{}", same.json);
    let again = a
        .post(BASE, json!({ "client_id": 1, "invoice_number": "A-7" }))
        .await;
    assert_ne!(again.status, 201, "{}", again.json);
}

#[tokio::test]
async fn another_persons_bill_is_not_found_and_prices_are_hidden() {
    let app = app().await;
    let admin = app.admin().await;
    // Sees clients and projects, but no prices and no bills of others.
    let member = app
        .with_permissions(&["view_clients", "view_projects"])
        .await;
    let inv = id(&make(&admin, two_lines()).await);
    // The PDF is a file with prices: without `see_prices` it is refused for every bill alike, with
    // the right it is as unseen as the bill.
    let pdf = format!("{BASE}/{inv}/pdf");
    assert_eq!(member.get(&pdf).await.status, 403);
    let sees = app.with_permissions(&["view_clients", "see_prices"]).await;
    assert_eq!(sees.get(&pdf).await.status, 404);
    for path in ["", "/addable", "/email-history", "/export/csv"] {
        let reply = member.get(&format!("{BASE}/{inv}{path}")).await;
        assert_eq!(reply.status, 404, "{path}: {}", reply.json);
    }
    // The private link doors need see_prices first (the link opens a page with amounts).
    assert_eq!(member.get(&format!("{BASE}/{inv}/link")).await.status, 403);
    assert_eq!(
        sees.get(&format!("{BASE}/{inv}/link")).await.status,
        404,
        "with the right another person's bill stays unseen"
    );
    for path in ["status", "duplicate", "send-email", "write-off", "lines"] {
        let reply = member
            .post(
                &format!("{BASE}/{inv}/{path}"),
                json!({ "new_status": "sent", "description": "x", "reason": "r" }),
            )
            .await;
        assert_eq!(reply.status, 404, "{path}: {}", reply.json);
    }
    assert_eq!(
        member
            .post(&format!("{BASE}/{inv}/link"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(
        sees.post(&format!("{BASE}/{inv}/link"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(member.delete(&format!("{BASE}/{inv}")).await.status, 404);
    assert_eq!(member.get(BASE).await.json["pagination"]["total"], 0);
    let bulk = member
        .post(
            &format!("{BASE}/bulk-delete"),
            json!({ "invoice_ids": [inv] }),
        )
        .await;
    assert_eq!(bulk.json["done"], 0, "{}", bulk.json);
    assert_eq!(bulk.json["skipped"].as_array().map(Vec::len), Some(0));
    assert_eq!(app.anonymous().get(BASE).await.status, 401);

    let own = make(&member, two_lines()).await;
    assert!(own["total_amount"].is_null(), "{own}");
    assert!(own["subtotal"].is_null(), "{own}");
    assert!(own["items"][0]["unit_price"].is_null(), "{own}");
}

#[tokio::test]
async fn hours_become_lines_and_are_free_again_when_the_draft_goes() {
    let app = app().await;
    let admin = app.admin().await;
    let user = admin.user_id;
    entry(&app, user, 1, "2026-02-10", 5400).await;
    entry(&app, user, 2, "2026-02-11", 3600).await;

    let options = admin.get(&format!("{BASE}/work-options?client_id=1")).await;
    assert_eq!(options.status, 200, "{}", options.json);
    assert_eq!(options.json["entries"].as_array().map(Vec::len), Some(2));

    let reply = admin
        .post(
            &format!("{BASE}/from-work"),
            json!({ "client_id": 1, "hours_layout": "project", "tax_rate": "0" }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let inv = reply.json["invoice"].clone();
    assert_eq!(inv["items"].as_array().map(Vec::len), Some(2), "{inv}");
    assert_eq!(money(&inv["subtotal"]), 230.0, "{inv}");

    // Billed hours are not offered again and cannot be billed twice.
    let again = admin.get(&format!("{BASE}/work-options?client_id=1")).await;
    assert_eq!(again.json["entries"].as_array().map(Vec::len), Some(0));
    let other = id(&make(&admin, json!({ "client_id": 1, "project_id": 1 })).await);
    let taken = inv["items"][0]["entries"][0]["id"].as_i64().expect("entry");
    let refused = admin
        .post(
            &format!("{BASE}/{other}/add"),
            json!({ "time_entry_ids": [taken] }),
        )
        .await;
    assert_eq!(refused.status, 409, "{}", refused.json);

    let gone = admin
        .post(&format!("{BASE}/{}/delete", id(&inv)), json!({}))
        .await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    let free = admin.get(&format!("{BASE}/work-options?client_id=1")).await;
    assert_eq!(free.json["entries"].as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn issuing_marks_the_hours_and_cancelling_frees_them() {
    let app = app().await;
    let admin = app.admin().await;
    let time = entry(&app, admin.user_id, 1, "2026-02-10", 3600).await;
    let reply = admin
        .post(
            &format!("{BASE}/from-time-entries"),
            json!({ "project_id": 1, "time_entry_ids": [time] }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let inv = id(&reply.json["invoice"]);
    let (code, body) = status(&admin, inv, "sent").await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(
        count(&app, "SELECT count(*) FROM time_entries WHERE paid = 1").await,
        1
    );
    let (code, _) = status(&admin, inv, "draft").await;
    assert_eq!(code, 409);
    let gone = admin.post(&format!("{BASE}/{inv}/delete"), json!({})).await;
    assert_eq!(gone.status, 409, "{}", gone.json);

    let cancelled = admin
        .post(
            &format!("{BASE}/{inv}/cancel"),
            json!({ "reason": "wrong rate" }),
        )
        .await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.json);
    assert_eq!(cancelled.json["invoice"]["cancel_reason"], "wrong rate");
    assert_eq!(
        count(&app, "SELECT count(*) FROM time_entries WHERE paid = 1").await,
        0
    );
}

#[tokio::test]
async fn a_bill_that_went_out_does_not_change_silently() {
    let app = app().await;
    let admin = app.admin().await;
    let inv = id(&make(&admin, two_lines()).await);
    let path = format!("{BASE}/{inv}");
    status(&admin, inv, "sent").await;

    let money_change = admin
        .put(
            &path,
            json!({ "discount_percent": "10", "confirm_change": true }),
        )
        .await;
    assert_eq!(money_change.status, 409, "{}", money_change.json);
    let line = admin
        .post(&format!("{path}/lines"), json!({ "description": "more" }))
        .await;
    assert_eq!(line.status, 409, "{}", line.json);
    let silent = admin.put(&path, json!({ "notes": "new" })).await;
    assert_eq!(silent.status, 409, "{}", silent.json);
    let said = admin
        .put(&path, json!({ "notes": "new", "confirm_change": true }))
        .await;
    assert_eq!(said.status, 200, "{}", said.json);
    assert_eq!(
        said.json["invoice"]["sent_copies"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(money(&said.json["invoice"]["total_amount"]), 249.91);

    let copy = said.json["invoice"]["sent_copies"][0]["id"]
        .as_i64()
        .expect("copy");
    let pdf = admin.get(&format!("{path}/sent-copies/{copy}")).await;
    assert_eq!(pdf.status, 200);
}

#[tokio::test]
async fn a_bill_waiting_for_approval_cannot_be_sent() {
    let app = app().await;
    let admin = app.admin().await;
    let boss = app.manager().await;
    let inv = id(&make(&admin, two_lines()).await);
    let asked = admin
        .post(
            &format!("{BASE}/{inv}/request-approval"),
            json!({ "approver_ids": [boss.user_id] }),
        )
        .await;
    assert_eq!(asked.status, 201, "{}", asked.json);
    let approval = asked.json["approval"]["id"].as_i64().expect("approval");

    let (code, body) = status(&admin, inv, "sent").await;
    assert_eq!(code, 409, "{body}");
    let mail = admin
        .post(&format!("{BASE}/{inv}/send-email"), json!({}))
        .await;
    assert_eq!(mail.status, 409, "{}", mail.json);
    let bulk = admin
        .post(
            &format!("{BASE}/bulk-status"),
            json!({ "invoice_ids": [inv], "status": "sent" }),
        )
        .await;
    assert_eq!(bulk.json["done"], 0, "{}", bulk.json);
    assert!(app.mails().await.is_empty());

    let wrong = admin
        .post(
            &format!("/api/v1/invoice-approvals/{approval}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(wrong.status, 403, "{}", wrong.json);
    let done = boss
        .post(
            &format!("/api/v1/invoice-approvals/{approval}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    assert_eq!(done.json["approval"]["status"], "approved");
    let now = admin.get(&format!("{BASE}/{inv}")).await;
    assert_eq!(now.json["invoice"]["status"], "sent", "{}", now.json);
}

#[tokio::test]
async fn an_email_goes_out_with_the_pdf_and_the_bill_is_sent() {
    let app = app().await;
    let admin = app.admin().await;
    let inv = id(&make(&admin, two_lines()).await);
    let sent = admin
        .post(
            &format!("{BASE}/{inv}/send-email"),
            json!({ "custom_message": "Thanks" }),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["pay@acme.test".to_owned()]);
    assert!(mails[0].attachments[0].bytes.starts_with(b"%PDF"));
    let now = admin.get(&format!("{BASE}/{inv}")).await;
    assert_eq!(now.json["invoice"]["status"], "sent");
    assert_eq!(
        now.json["invoice"]["emails"].as_array().map(Vec::len),
        Some(1)
    );

    let no_address = id(&make(&admin, json!({ "client_id": 2 })).await);
    let refused = admin
        .post(&format!("{BASE}/{no_address}/send-email"), json!({}))
        .await;
    assert_eq!(refused.status, 400, "{}", refused.json);
}

#[tokio::test]
async fn a_written_off_bill_is_not_owed_and_can_come_back() {
    let app = app().await;
    let admin = app.admin().await;
    let inv = id(&make(&admin, two_lines()).await);
    let path = format!("{BASE}/{inv}/write-off");
    let draft = admin.post(&path, json!({ "reason": "gone" })).await;
    assert_eq!(draft.status, 409, "{}", draft.json);
    status(&admin, inv, "sent").await;
    let empty = admin.post(&path, json!({ "reason": " " })).await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    let off = admin
        .post(&path, json!({ "reason": "client is gone" }))
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    assert_eq!(off.json["invoice"]["status"], "written_off");
    assert_eq!(off.json["invoice"]["written_off_date"], "2026-03-04");
    assert_eq!(money(&off.json["invoice"]["outstanding"]), 0.0);
    let sums = admin.get(BASE).await;
    assert_eq!(money(&sums.json["summary"][0]["outstanding_amount"]), 0.0);
    let back = admin.delete(&path).await;
    assert_eq!(back.status, 200, "{}", back.json);
    assert_eq!(back.json["invoice"]["status"], "sent");
    assert_eq!(money(&back.json["invoice"]["outstanding"]), 249.91);
}

#[tokio::test]
async fn a_private_link_shows_the_bill_until_it_is_switched_off() {
    let app = app().await;
    let admin = app.admin().await;
    let nobody = app.anonymous();
    let inv = id(&make(&admin, two_lines()).await);
    let link = format!("{BASE}/{inv}/link");
    assert_eq!(admin.post(&link, json!({})).await.status, 409);
    status(&admin, inv, "sent").await;
    let made = admin.post(&link, json!({})).await;
    assert_eq!(made.status, 200, "{}", made.json);
    let token = made.json["link"]["token"]
        .as_str()
        .expect("token")
        .to_owned();
    assert!(token.len() >= 40);
    let public = format!("/api/v1/public/bills/{token}");
    let seen = nobody.get(&public).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(
        money(&seen.json["invoice"]["total_amount"]),
        249.91,
        "{}",
        seen.json
    );
    assert!(!seen.json.to_string().contains("created_by"));
    assert_eq!(nobody.get(&format!("{public}/pdf")).await.status, 200);
    assert_eq!(nobody.get("/api/v1/public/bills/nothing").await.status, 404);
    let page = nobody.get(&format!("/public/bills/{token}")).await;
    assert_eq!(page.status, 200);
    assert!(page.text().contains("Download PDF"), "{}", page.text());
    assert_eq!(nobody.get("/public/bills/nothing").await.status, 404);
    assert_eq!(admin.delete(&link).await.status, 200);
    assert_eq!(nobody.get(&public).await.status, 404);
}

#[tokio::test]
async fn a_reissue_takes_the_work_to_a_new_draft() {
    let app = app().await;
    let admin = app.admin().await;
    let time = entry(&app, admin.user_id, 1, "2026-02-10", 3600).await;
    let reply = admin
        .post(
            &format!("{BASE}/from-time-entries"),
            json!({ "project_id": 1, "time_entry_ids": [time] }),
        )
        .await;
    let old = id(&reply.json["invoice"]);
    status(&admin, old, "sent").await;
    let new = admin
        .post(
            &format!("{BASE}/{old}/reissue"),
            json!({ "reason": "typo" }),
        )
        .await;
    assert_eq!(new.status, 201, "{}", new.json);
    let inv = &new.json["invoice"];
    assert_eq!(inv["status"], "draft");
    assert_eq!(inv["reissue_of_id"], old);
    assert_eq!(
        money(&inv["total_amount"]),
        money(&reply.json["invoice"]["total_amount"])
    );
    assert_eq!(inv["items"][0]["entries"][0]["id"], time);
    let before = admin.get(&format!("{BASE}/{old}")).await;
    assert_eq!(before.json["invoice"]["status"], "cancelled");
    assert_eq!(before.json["invoice"]["reissued_as_id"], inv["id"]);
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM invoice_time_links WHERE released_at IS NULL"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn money_received_blocks_cancelling_and_overdue_is_marked_daily() {
    let app = app().await;
    let admin = app.admin().await;
    let inv = id(&make(&admin, two_lines()).await);
    status(&admin, inv, "sent").await;
    app.set_now("2026-06-01T00:00:00Z");
    app.run_job("bills.mark_overdue").await;
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM invoices WHERE status = 'overdue'"
        )
        .await,
        1
    );
    let admin = app.admin().await;
    let (code, body) = status(&admin, inv, "paid").await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(body["invoice"]["payment_status"], "fully_paid");
    let cancel = admin.delete(&format!("{BASE}/{inv}")).await;
    assert_eq!(cancel.status, 409, "{}", cancel.json);
}

#[tokio::test]
async fn the_list_exports_as_csv() {
    let app = app().await;
    let admin = app.admin().await;
    make(&admin, two_lines()).await;
    let csv = admin.get(&format!("{BASE}/export")).await;
    assert_eq!(csv.status, 200);
    assert!(csv.text().contains("Acme"), "{}", csv.text());
    assert!(csv.text().contains("249.91"), "{}", csv.text());
}

#[tokio::test]
async fn a_reissue_keeps_prepaid_hours_and_costs_on_the_new_draft() {
    let app = app().await;
    let admin = app.admin().await;
    let user = admin.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET prepaid_hours_monthly = 10000 WHERE id = 1",
            [],
        )?;
        tx.execute(
            "INSERT INTO project_costs (project_id, user_id, description, category, amount,
               currency_code, billable, invoiced, cost_date, created_at, updated_at)
             VALUES (1, ?1, 'Licence', 'software', 500000, 'EUR', 1, 0, '2026-02-12',
               '2026-02-12T00:00:00Z', '2026-02-12T00:00:00Z')",
            [user],
        )?;
        Ok(())
    })
    .await;
    entry(&app, user, 1, "2026-02-10", 7200).await;
    let reply = admin
        .post(
            &format!("{BASE}/from-work"),
            json!({ "client_id": 1, "tax_rate": "0" }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let old = id(&reply.json["invoice"]);
    // One hour prepaid, one billed at 100, and the cost of 50.
    assert_eq!(
        money(&reply.json["invoice"]["total_amount"]),
        150.0,
        "{}",
        reply.json
    );
    status(&admin, old, "sent").await;
    let new = admin
        .post(
            &format!("{BASE}/{old}/reissue"),
            json!({ "reason": "typo" }),
        )
        .await;
    assert_eq!(new.status, 201, "{}", new.json);
    assert_eq!(
        money(&new.json["invoice"]["total_amount"]),
        150.0,
        "{}",
        new.json
    );
    let draft = id(&new.json["invoice"]);
    let moved: (i64, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT (SELECT count(*) FROM client_prepaid_consumptions WHERE invoice_id = ?1),
                        (SELECT count(*) FROM project_costs WHERE invoice_id = ?1 AND invoiced = 1)",
                [draft],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(moved, (1, 1));
}

#[tokio::test]
async fn a_series_numbers_at_issue_without_gap_and_a_reissue_gets_a_suffix() {
    let app = app().await;
    let admin = app.admin().await;
    let entity = admin
        .post(
            "/api/v1/legal-entities",
            json!({ "short_name": "Acme Ltd", "legal_name": "Acme Ltd" }),
        )
        .await;
    assert_eq!(entity.status, 201, "{}", entity.json);
    let entity = entity.json["billing_entity"]["id"]
        .as_i64()
        .or_else(|| entity.json["id"].as_i64())
        .expect("entity");
    let set = admin
        .put(
            &format!("/api/v1/legal-entities/{entity}"),
            json!({ "short_name": "Acme Ltd", "legal_name": "Acme Ltd", "numbering": {
                "posted": true, "number_format": "ACME-{SEQ}", "printed_format": "{SEQ}",
                "reset_yearly": false, "next_seqs": { "0": "20" } } }),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.json);
    let body = json!({ "client_id": 1, "billing_entity_id": entity,
        "lines": [{ "description": "x", "unit_price": "10" }] });
    let one = make(&admin, body.clone()).await;
    let two = make(&admin, body.clone()).await;
    let three = make(&admin, body.clone()).await;
    assert!(
        one["invoice_number"]
            .as_str()
            .is_some_and(|n| n.starts_with("DRAFT-")),
        "{one}"
    );
    let (a, b) = tokio::join!(
        status(&admin, id(&one), "sent"),
        status(&admin, id(&two), "sent")
    );
    assert_eq!((a.0, b.0), (200, 200), "{} {}", a.1, b.1);
    let mut numbers = vec![
        a.1["invoice"]["invoice_number"].to_string(),
        b.1["invoice"]["invoice_number"].to_string(),
    ];
    numbers.sort();
    assert_eq!(numbers, ["\"ACME-20\"", "\"ACME-21\""]);

    // A refused issue leaves the counter where it was.
    let refused = admin
        .put(
            &format!("{BASE}/{}", id(&three)),
            json!({ "printed_number": "20" }),
        )
        .await;
    assert_eq!(refused.status, 200, "{}", refused.json);
    let (code, problem) = status(&admin, id(&three), "sent").await;
    assert_eq!(code, 409, "{problem}");
    let four = make(&admin, body).await;
    let (_, issued) = status(&admin, id(&four), "sent").await;
    assert_eq!(issued["invoice"]["invoice_number"], "ACME-22", "{issued}");

    let again = admin
        .post(
            &format!("{BASE}/{}/reissue", id(&four)),
            json!({ "reason": "typo" }),
        )
        .await;
    assert_eq!(again.status, 201, "{}", again.json);
    assert_eq!(
        again.json["invoice"]["invoice_number"], "ACME-22-2",
        "{}",
        again.json
    );
}

#[tokio::test]
async fn the_client_page_bills_all_unbilled_hours() {
    let app = app().await;
    let admin = app.admin().await;
    let door = "/api/v1/clients/1/invoice-unbilled";
    let none = admin.post(door, json!({})).await;
    assert_eq!(none.status, 400, "{}", none.json);
    assert_eq!(none.json["code"], "no_unbilled_entries");
    entry(&app, admin.user_id, 1, "2026-02-10", 7200).await;
    let made = admin.post(door, json!({})).await;
    assert_eq!(made.status, 200, "{}", made.json);
    assert_eq!(money(&made.json["total"]), 200.0, "{}", made.json);
    assert_eq!(made.json["item_count"], 1);
    let nobody = app.with_permissions(&["view_clients"]).await;
    assert_eq!(nobody.post(door, json!({})).await.status, 403);
}

#[tokio::test]
async fn many_bills_are_changed_and_deleted_at_once() {
    let app = app().await;
    let admin = app.admin().await;
    let one = id(&make(&admin, two_lines()).await);
    let two = id(&make(&admin, two_lines()).await);
    let sent = admin
        .post(
            &format!("{BASE}/bulk-status"),
            json!({ "invoice_ids": [one], "status": "sent" }),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(sent.json["done"], 1);
    let gone = admin
        .post(
            &format!("{BASE}/bulk-delete"),
            json!({ "invoice_ids": [one, two] }),
        )
        .await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    // The issued one stays.
    assert_eq!(gone.json["done"], 1, "{}", gone.json);
    assert_eq!(admin.get(&format!("{BASE}/{one}")).await.status, 200);
    assert_eq!(admin.get(&format!("{BASE}/{two}")).await.status, 404);
}

#[tokio::test]
async fn one_bill_takes_several_projects_or_only_the_direct_hours() {
    let app = app().await;
    let admin = app.admin().await;
    let user = admin.user_id;
    entry(&app, user, 1, "2026-02-10", 3600).await;
    entry(&app, user, 2, "2026-02-11", 7200).await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, client_id, work_date, start_time, end_time,
               duration_seconds, billable, created_at, updated_at)
             VALUES (?1, 1, '2026-02-12', '2026-02-12T09:00:00Z', '2026-02-12T10:00:00Z', 3600, 1,
               '2026-02-12T10:00:00Z', '2026-02-12T10:00:00Z')",
            [user],
        )?;
        Ok(())
    })
    .await;
    let direct = admin
        .post(
            &format!("{BASE}/work-options").replace("work-options", "from-work"),
            json!({ "client_id": 1, "no_project": true }),
        )
        .await;
    assert_eq!(direct.status, 201, "{}", direct.json);
    assert_eq!(
        direct.json["invoice"]["project_id"],
        json!(null),
        "{}",
        direct.json
    );
    assert_eq!(
        direct.json["invoice"]["items"].as_array().map(Vec::len),
        Some(1)
    );
    entry(&app, user, 2, "2026-02-13", 3600).await;
    // The second project was last billed line by line.
    app.write(|tx| {
        tx.execute(
            "UPDATE projects SET last_hours_layout = 'detailed' WHERE id = 2",
            [],
        )?;
        Ok(())
    })
    .await;
    let both = admin
        .post("/api/v1/clients/1/invoice-unbilled", json!({}))
        .await;
    assert_eq!(both.status, 200, "{}", both.json);
    assert_eq!(both.json["item_count"], 3, "{}", both.json);
    let made = admin
        .get(&format!("{BASE}/{}", both.json["invoice_id"]))
        .await;
    // The project with the most hours names the bill.
    assert_eq!(made.json["invoice"]["project_id"], 2, "{}", made.json);
}

/// The bills of the old program's money scenarios, typed in through the door, to the cent.
#[tokio::test]
async fn typed_in_bills_come_to_the_old_totals() {
    macro_rules! scenario {
        ($name:literal) => {
            (
                $name,
                include_str!(concat!(
                    "../../../../tools/compare/scenarios/",
                    $name,
                    ".json"
                )),
                include_str!(concat!(
                    "../../../../tools/compare/results/old/",
                    $name,
                    ".json"
                )),
            )
        };
    }
    // Meant differences (MONEY.md 2, 4 and 5), the same as in math.rs and the taxes tests.
    let changed = [
        ("discount_invoice_percent", "b1", 592.67),
        ("currency_decimals", "b_jpy", 1101.0),
        ("currency_decimals", "b_bhd", 11.611),
        ("currency_decimals", "b_eur", 12.78),
        ("currency_decimals", "b_client_cur", 551.0),
    ];
    let app = app().await;
    let admin = app.admin().await;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (name, input, old) in [
        scenario!("discount_invoice_percent"),
        scenario!("discount_line"),
        scenario!("discount_100_percent"),
        scenario!("minus_lines"),
        scenario!("currency_decimals"),
    ] {
        let input: Value = twb_core::serde_json::from_str(input).expect("scenario");
        let old: Value = twb_core::serde_json::from_str(old).expect("old results");
        for (bill, was) in input["bills"]
            .as_array()
            .expect("bills")
            .iter()
            .zip(old["bills"].as_array().expect("old bills"))
        {
            assert_eq!(bill["key"], was["key"]);
            let key = bill["key"].as_str().expect("key");
            let mut body = json!({ "client_id": 1 });
            for field in ["tax_rate", "discount_percent", "discount_amount", "lines"] {
                if !bill[field].is_null() {
                    body[field] = bill[field].clone();
                }
            }
            body["currency_code"] = was["currency"].clone();
            let reply = admin.post(BASE, body).await;
            if reply.status != 201 {
                wrong.push(format!("{name} {key}: {}", reply.json));
                continue;
            }
            let expected = changed
                .iter()
                .find(|(n, k, _)| *n == name && *k == key)
                .map_or_else(
                    || {
                        was["total_amount"]
                            .as_str()
                            .and_then(|t| t.parse().ok())
                            .expect("total")
                    },
                    |c| c.2,
                );
            let total = money(&reply.json["invoice"]["total_amount"]);
            if (total - expected).abs() > 1e-9 {
                wrong.push(format!("{name} {key}: {total}, old {expected}"));
            }
            // Where the total is as before, so are the sum before tax and the tax.
            if !changed.iter().any(|(n, k, _)| *n == name && *k == key) {
                for (new, old) in [("subtotal", "subtotal"), ("tax_amount", "tax_amount")] {
                    let now = money(&reply.json["invoice"][new]);
                    let then: f64 = was[old].as_str().and_then(|t| t.parse().ok()).expect(old);
                    if (now - then).abs() > 1e-9 {
                        wrong.push(format!("{name} {key} {new}: {now}, old {then}"));
                    }
                }
            }
            checked += 1;
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(checked, 17);
}

#[tokio::test]
async fn a_draft_sent_by_mail_under_a_series_goes_out_with_its_final_number() {
    let app = app().await;
    let admin = app.admin().await;
    let entity = admin
        .post(
            "/api/v1/legal-entities",
            json!({ "short_name": "Acme Ltd", "legal_name": "Acme Ltd" }),
        )
        .await;
    assert_eq!(entity.status, 201, "{}", entity.json);
    let entity = entity.json["billing_entity"]["id"]
        .as_i64()
        .or_else(|| entity.json["id"].as_i64())
        .expect("entity");
    let set = admin
        .put(
            &format!("/api/v1/legal-entities/{entity}"),
            json!({ "short_name": "Acme Ltd", "legal_name": "Acme Ltd", "numbering": {
                "posted": true, "number_format": "ACME-{SEQ}", "printed_format": "{SEQ}",
                "reset_yearly": false, "next_seqs": { "0": "7" } } }),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.json);
    let draft = id(&make(
        &admin,
        json!({ "client_id": 1, "billing_entity_id": entity,
            "lines": [{ "description": "x", "unit_price": "10" }] }),
    )
    .await);
    let sent = admin
        .post(
            &format!("{BASE}/{draft}/send-email"),
            json!({ "recipient_email": "pay@acme.test" }),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let bill = admin.get(&format!("{BASE}/{draft}")).await;
    assert_eq!(
        bill.json["invoice"]["invoice_number"], "ACME-7",
        "{}",
        bill.json
    );
    let copies = bill.json["invoice"]["sent_copies"]
        .as_array()
        .expect("copies");
    assert!(!copies.is_empty(), "{}", bill.json);
    for copy in copies {
        // What a person reads is the printed number of the series.
        assert_eq!(copy["number"], "7", "{copy}");
    }
    let subject = bill.json["invoice"]["emails"][0]["subject"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(!subject.contains("DRAFT"), "{subject}");
    let mails = app.mails().await;
    let text = format!("{mails:?}");
    assert!(!text.contains("DRAFT-"), "a draft number went out");
}

#[tokio::test]
async fn cost_lines_are_grouped_again_without_losing_money() {
    let app = app().await;
    let admin = app.admin().await;
    let user = admin.user_id;
    app.write(move |tx| {
        for amount in [500_000, 250_000] {
            tx.execute(
                "INSERT INTO project_costs (project_id, user_id, description, category, amount,
                   currency_code, billable, invoiced, cost_date, created_at, updated_at)
                 VALUES (1, ?1, 'Licence', 'software', ?2, 'EUR', 1, 0, '2026-02-12',
                   '2026-02-12T00:00:00Z', '2026-02-12T00:00:00Z')",
                params![user, amount],
            )?;
        }
        Ok(())
    })
    .await;
    let draft = id(&make(&admin, json!({ "client_id": 1, "project_id": 1 })).await);
    let added = admin
        .post(
            &format!("{BASE}/{draft}/add"),
            json!({ "cost_ids": [1, 2], "time_entry_ids": [],
            "fee_ids": [], "expense_ids": [], "good_ids": [] }),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    assert_eq!(
        added.json["invoice"]["items"].as_array().map(Vec::len),
        Some(2)
    );
    let one = admin
        .post(
            &format!("{BASE}/{draft}/regroup-costs"),
            json!({ "costs_layout": "one_line" }),
        )
        .await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(
        one.json["invoice"]["items"].as_array().map(Vec::len),
        Some(1)
    );
    assert!(
        (money(&one.json["invoice"]["subtotal"]) - 75.0).abs() < 1e-9,
        "{}",
        one.json
    );
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM project_costs WHERE invoiced = 1"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn a_cost_and_an_expense_are_logged_and_approved_on_the_draft() {
    let app = app().await;
    let admin = app.admin().await;
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0" }),
    )
    .await;
    let inv = id(&bill);
    let cost = admin
        .post(
            &format!("{BASE}/{inv}/costs"),
            json!({ "project_id": 1, "description": "Hosting fee", "category": "Software", "amount": "25", "cost_date": "2026-03-02" }),
        )
        .await;
    assert_eq!(cost.status, 200, "{}", cost.json);
    assert_eq!(
        cost.json["invoice"]["costs"].as_array().map(|a| a.len()),
        Some(1)
    );
    assert!(
        cost.json["invoice"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "cost")
    );
    let expense = admin
        .post(
            &format!("{BASE}/{inv}/expenses"),
            json!({ "title": "Taxi", "category": "Travel", "amount": "15", "expense_date": "2026-03-02" }),
        )
        .await;
    assert_eq!(expense.status, 200, "{}", expense.json);
    let expenses = expense.json["invoice"]["expenses"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(expenses.len(), 1);
    let eid = expenses[0]["id"].as_i64().unwrap();
    // The person who may approve logs it: it is approved at once.
    assert_eq!(expenses[0]["status"], "approved");
    assert_eq!(money(&expense.json["invoice"]["total_amount"]), 40.0);
    let other = app.member().await;
    let refused = other
        .post(
            &format!("/api/v1/invoices/expenses/{eid}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    // A pending one waits until an approver says yes.
    app.write(move |tx| {
        tx.execute(
            "UPDATE expenses SET status = 'pending', approved_by = NULL, approved_at = NULL WHERE id = ?1",
            [eid],
        )?;
        Ok(())
    })
    .await;
    let approved = admin
        .post(
            &format!("/api/v1/invoices/expenses/{eid}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(
        approved.json["invoice"]["expenses"][0]["status"],
        "approved"
    );
}

#[tokio::test]
async fn receipts_go_into_the_pdf() {
    let app = app().await;
    let admin = app.admin().await;
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0" }),
    )
    .await;
    let inv = id(&bill);
    let base = admin.get(&format!("{BASE}/{inv}/pdf")).await;
    assert_eq!(base.status, 200);
    let stored = app
        .app
        .files()
        .save(
            "receipts",
            "receipt.pdf",
            &base.body,
            twb_core::files::Rules::DOCUMENTS,
        )
        .await
        .expect("store the receipt");
    let expense = admin
        .post(
            &format!("{BASE}/{inv}/expenses"),
            json!({ "title": "Taxi", "category": "Travel", "amount": "15", "expense_date": "2026-03-02" }),
        )
        .await;
    assert_eq!(expense.status, 200, "{}", expense.json);
    let eid = expense.json["invoice"]["expenses"][0]["id"]
        .as_i64()
        .unwrap();
    let path = stored.path.clone();
    app.write(move |tx| {
        tx.execute(
            "UPDATE expenses SET receipt_path = ?1 WHERE id = ?2",
            params![path, eid],
        )?;
        Ok(())
    })
    .await;
    let patched = admin
        .patch(&format!("{BASE}/{inv}"), json!({ "attach_receipts": true }))
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    let with_receipt = admin.get(&format!("{BASE}/{inv}/pdf")).await;
    assert_eq!(with_receipt.status, 200);
    assert!(with_receipt.body.starts_with(b"%PDF"));
    assert!(
        with_receipt.body.len() > base.body.len() + 200,
        "the receipt pages are added to the bill PDF"
    );
}

#[tokio::test]
async fn stock_is_reserved_on_a_draft_line_and_reduced_when_sent() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.set_setting("inventory_auto_reserve_on_invoice", "true")?;
        tx.execute(
            "INSERT INTO stock_items (id, sku, name, unit, is_active, is_trackable, currency_code, created_at, updated_at, created_by)
             VALUES (1, 'CHAIR-1', 'Chair', 'pcs', 1, 1, 'EUR', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
            [],
        )?;
        tx.execute(
            "INSERT INTO warehouses (id, name, code, is_active, created_at, updated_at, created_by)
             VALUES (1, 'Main', 'MAIN', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
            [],
        )?;
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved, created_at, updated_at)
             VALUES (1, 1, 100000, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0", "lines": [
            { "description": "Chair", "quantity": "2", "unit_price": "50" }
        ] }),
    )
    .await;
    let inv = id(&bill);
    let line = bill["items"][0]["id"].as_i64().unwrap();
    let put = admin
        .put(
            &format!("{BASE}/{inv}/lines/{line}"),
            json!({ "stock_item_id": 1, "warehouse_id": 1, "quantity": "2" }),
        )
        .await;
    assert_eq!(put.status, 200, "{}", put.json);
    assert_eq!(put.json["invoice"]["items"][0]["stock_left"], 8.0);
    let reserved = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT coalesce(sum(quantity), 0) FROM stock_reservations WHERE reservation_type = 'invoice'
                 AND reservation_id = ?1 AND status = 'reserved'",
                [inv],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(reserved, 20000, "two pieces reserved");
    let put3 = admin
        .put(
            &format!("{BASE}/{inv}/lines/{line}"),
            json!({ "quantity": "3" }),
        )
        .await;
    assert_eq!(put3.status, 200, "{}", put3.json);
    let reserved3 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT coalesce(sum(quantity), 0) FROM stock_reservations WHERE reservation_type = 'invoice'
                 AND reservation_id = ?1 AND status = 'reserved'",
                [inv],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(reserved3, 30000, "three pieces reserved");
    let (code, body) = status(&admin, inv, "sent").await;
    assert_eq!(code, 200, "{body}");
    let on_hand = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT quantity_on_hand FROM warehouse_stock WHERE warehouse_id = 1 AND stock_item_id = 1",
                [],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(on_hand, 70000, "three pieces left the warehouse");
    let fulfilled = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM stock_reservations WHERE reservation_type = 'invoice'
                 AND reservation_id = ?1 AND status = 'fulfilled'",
                [inv],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(fulfilled, 1);
}

#[tokio::test]
async fn a_draft_goes_back_to_step_one_and_hours_are_collected_again() {
    let app = app().await;
    let admin = app.admin().await;
    let first = entry(&app, admin.user_id, 1, "2026-02-10", 3600).await;
    let second = entry(&app, admin.user_id, 1, "2026-02-20", 3600).await;
    let made = admin
        .post(
            &format!("{BASE}/from-work"),
            json!({ "client_id": 1, "project_ids": [1], "from": "2026-02-01", "to": "2026-02-28",
                    "time_entry_ids": [first, second], "tax_rate": "0" }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let inv = id(&made.json["invoice"]);
    let view = admin.get(&format!("{BASE}/{inv}/step-1")).await;
    assert_eq!(view.status, 200, "{}", view.json);
    assert_eq!(view.json["project_ids"], json!([1]));
    assert_eq!(view.json["from"], "2026-02-01");
    assert_eq!(view.json["to"], "2026-02-28");
    let saved = admin
        .post(
            &format!("{BASE}/{inv}/step-1"),
            json!({ "project_ids": [1], "from": "2026-02-15", "to": "2026-02-28",
                    "hours_layout": "task", "issue_date": "2026-03-04", "due_date": "2026-04-03", "tax_rate": "0" }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let lines = saved.json["invoice"]["items"].as_array().unwrap();
    let entries: Vec<i64> = lines
        .iter()
        .flat_map(|l| l["entries"].as_array().cloned().unwrap_or_default())
        .map(|e| e["id"].as_i64().unwrap())
        .collect();
    assert!(entries.contains(&second));
    assert!(
        !entries.contains(&first),
        "the hour before the new period goes back to unbilled"
    );
}

#[tokio::test]
async fn an_email_sent_with_a_template_carries_its_html() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO invoice_templates (id, name, html, css, is_default, created_at, updated_at)
             VALUES (1, 'Friendly', '<p>Hello {{ invoice.client_name }}, {{ custom_message }}</p>', 'p { color: red; }', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0" }),
    )
    .await;
    let inv = id(&bill);
    let sent = admin
        .post(
            &format!("{BASE}/{inv}/send-email"),
            json!({ "recipient_email": "client@example.test", "email_template_id": 1, "custom_message": "See you soon" }),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    let html = mails[0].html.clone().unwrap_or_default();
    assert!(html.contains("Hello Acme, See you soon"), "{html}");
    assert!(html.contains("color: red"));
}

#[tokio::test]
async fn a_good_on_the_draft_is_edited() {
    let app = app().await;
    let admin = app.admin().await;
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0" }),
    )
    .await;
    let inv = id(&bill);
    let added = admin
        .post(
            &format!("{BASE}/{inv}/goods"),
            json!({ "name": "Printer", "quantity": "1", "unit_price": "100", "category": "product" }),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    let good = added.json["invoice"]["goods"][0]["id"].as_i64().unwrap();
    let saved = admin
        .post(
            &format!("{BASE}/{inv}/goods/{good}"),
            json!({ "name": "Printer XL", "quantity": "2", "unit_price": "120", "category": "product" }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["invoice"]["goods"][0]["name"], "Printer XL");
    assert_eq!(money(&saved.json["invoice"]["total_amount"]), 240.0);
}

#[tokio::test]
async fn a_line_taken_off_the_draft_frees_its_stock_reservation() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.set_setting("inventory_auto_reserve_on_invoice", "true")?;
        tx.execute(
            "INSERT INTO stock_items (id, sku, name, unit, is_active, is_trackable, currency_code, created_at, updated_at, created_by)
             VALUES (1, 'DESK-1', 'Desk', 'pcs', 1, 1, 'EUR', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
            [],
        )?;
        tx.execute(
            "INSERT INTO warehouses (id, name, code, is_active, created_at, updated_at, created_by)
             VALUES (1, 'Main', 'MAIN', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
            [],
        )?;
        Ok(())
    })
    .await;
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0", "lines": [
            { "description": "Desk", "quantity": "1", "unit_price": "200" }
        ] }),
    )
    .await;
    let inv = id(&bill);
    let line = bill["items"][0]["id"].as_i64().unwrap();
    let put = admin
        .put(
            &format!("{BASE}/{inv}/lines/{line}"),
            json!({ "stock_item_id": 1, "warehouse_id": 1 }),
        )
        .await;
    assert_eq!(put.status, 200, "{}", put.json);
    let gone = admin.delete(&format!("{BASE}/{inv}/lines/{line}")).await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    let reserved = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM stock_reservations WHERE reservation_type = 'invoice'
                 AND reservation_id = ?1 AND status = 'reserved'",
                [inv],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(reserved, 0, "no reservation stays after the line is gone");
}

/// A line template over 255 characters is taken and cut to 255 (compare item 3).
#[tokio::test]
async fn a_long_line_template_is_cut_to_255_characters() {
    let app = app().await;
    let admin = app.admin().await;
    entry(&app, admin.user_id, 1, "2026-02-10", 3600).await;
    let long = "{project} - {task} - {person} - {date} - {note} - ".repeat(10);
    assert!(long.chars().count() > 255);
    let reply = admin
        .post(
            &format!("{BASE}/from-work"),
            json!({
                "client_id": 1,
                "project_ids": [1],
                "hours_layout": "task",
                "line_template": long,
                "tax_rate": "0"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let inv = &reply.json["invoice"];
    let saved = inv["line_template"].as_str().expect("line_template");
    assert_eq!(saved.chars().count(), 255);
    let description = inv["items"][0]["description"]
        .as_str()
        .expect("description");
    assert!(
        description.starts_with("Web - admin1 - 2026-02-10 - work"),
        "{description}"
    );
}

/// Entries too short for a line get the old warning words (compare item 13).
#[tokio::test]
async fn too_short_entries_give_the_old_warning_text() {
    let app = app().await;
    let admin = app.admin().await;
    entry(&app, admin.user_id, 1, "2026-02-10", 10).await;
    entry(&app, admin.user_id, 1, "2026-02-11", 10).await;
    let reply = admin
        .post(
            &format!("{BASE}/from-work"),
            json!({
                "client_id": 1,
                "project_ids": [1],
                "hours_layout": "detailed",
                "tax_rate": "0"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let warnings = reply.json["warnings"].as_array().expect("warnings");
    assert_eq!(
        warnings[0], "2 very short entries (under a minute) were left out: they stay unbilled",
        "{warnings:?}"
    );
}

/// A mileage or daily allowance expense is billable and goes on a bill (compare item 4).
#[tokio::test]
async fn a_billable_mileage_expense_goes_on_a_bill() {
    let app = app().await;
    let admin = app.admin().await;
    let made = admin
        .post(
            "/api/v1/expenses",
            json!({
                "user_id": admin.user_id,
                "title": "Mileage: Office to Site",
                "category": "travel",
                "amount": "6.30",
                "expense_date": "2026-03-02",
                "project_id": 1,
                "billable": true
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let eid = made.json["expense"]["id"].as_i64().expect("expense");
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0" }),
    )
    .await;
    let inv = id(&bill);
    let added = admin
        .post(
            &format!("{BASE}/{inv}/add"),
            json!({ "expense_ids": [eid] }),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    assert_eq!(money(&added.json["invoice"]["subtotal"]), 6.3);
    assert_eq!(
        added.json["invoice"]["expenses"][0]["title"],
        "Mileage: Office to Site"
    );
}

/// A cancelled bill owes nothing, shows none of the hours it gave back and prints tax rows that
/// add up to its stored tax (compare item 8, DECISION-COMPARE 2).
#[tokio::test]
async fn a_cancelled_bill_owes_nothing_and_its_tax_rows_match_its_total() {
    let app = app().await;
    let admin = app.admin().await;
    let time = entry(&app, admin.user_id, 1, "2026-02-10", 7200).await;
    let bill = make(
        &admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "21" }),
    )
    .await;
    let inv = id(&bill);
    let made = admin
        .post(
            "/api/v1/expenses",
            json!({
                "user_id": admin.user_id,
                "title": "Hotel",
                "category": "travel",
                "amount": "130",
                "expense_date": "2026-02-10",
                "project_id": 1,
                "billable": true
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let eid = made.json["expense"]["id"].as_i64().expect("expense");
    let added = admin
        .post(
            &format!("{BASE}/{inv}/add"),
            json!({ "time_entry_ids": [time], "expense_ids": [eid] }),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    assert_eq!(money(&added.json["invoice"]["total_amount"]), 399.3);
    let sent = status(&admin, inv, "sent").await;
    assert_eq!(sent.0, 200, "{}", sent.1);
    let cancelled = admin
        .post(
            &format!("{BASE}/{inv}/cancel"),
            json!({ "reason": "wrong" }),
        )
        .await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.json);
    let showed = &cancelled.json["invoice"];
    assert_eq!(money(&showed["outstanding"]), 0.0, "{showed}");
    assert_eq!(money(&showed["total_amount"]), 399.3);
    assert_eq!(money(&showed["subtotal"]), 330.0);
    assert_eq!(money(&showed["tax_amount"]), 69.3);
    assert_eq!(
        money(&showed["tax_lines"][0]["tax_amount"]),
        69.3,
        "{showed}"
    );
    assert_eq!(
        showed["items"][0]["entries"].as_array().map(Vec::len),
        Some(0),
        "{showed}"
    );
}

/// "Use next free": a typed number another bill has is refused with the taken bill and the next
/// free number (F06249).
#[tokio::test]
async fn a_taken_number_offers_the_next_free_one() {
    let app = app().await;
    let admin = app.admin().await;
    let first = make(&admin, json!({ "client_id": 1, "invoice_number": "WEB-1" })).await;
    assert_eq!(first["invoice_number"], "WEB-1");
    let reply = admin
        .post(BASE, json!({ "client_id": 1, "invoice_number": "WEB-1" }))
        .await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert_eq!(reply.json["code"], "number_taken");
    assert_eq!(reply.json["taken"]["number"], "WEB-1");
    assert_eq!(reply.json["next_free"], "WEB-1-2");
    let second = admin
        .post(
            BASE,
            json!({ "client_id": 1, "invoice_number": reply.json["next_free"] }),
        )
        .await;
    assert_eq!(second.status, 201, "{}", second.json);
    assert_eq!(second.json["invoice"]["invoice_number"], "WEB-1-2");
}

/// New entries of the draft's period join the matching line ("Add to matching lines"). The draft's
/// own layout is used when the add door gets no layout (F06103, F06141, F06560).
#[tokio::test]
async fn new_entries_of_the_period_join_the_matching_line() {
    let app = app().await;
    let admin = app.admin().await;
    entry(&app, admin.user_id, 1, "2026-02-10", 3600).await;
    let reply = admin
        .post(
            &format!("{BASE}/from-work"),
            json!({
                "client_id": 1,
                "project_ids": [1],
                "hours_layout": "task",
                "from": "2026-02-01",
                "to": "2026-02-28",
                "tax_rate": "0"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let inv = id(&reply.json["invoice"]);
    let later = entry(&app, admin.user_id, 1, "2026-02-12", 7200).await;
    // Logged after the draft was made.
    app.write(move |tx| {
        tx.execute(
            "UPDATE time_entries SET created_at = '2026-03-05T09:00:00Z' WHERE id = ?1",
            [later],
        )?;
        Ok(())
    })
    .await;
    let addable = admin.get(&format!("{BASE}/{inv}/addable")).await;
    assert_eq!(addable.status, 200, "{}", addable.json);
    assert_eq!(addable.json["new_entry_ids"], json!([later]));
    let added = admin
        .post(
            &format!("{BASE}/{inv}/add"),
            json!({ "time_entry_ids": [later] }),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    let items = added.json["invoice"]["items"].as_array().expect("items");
    assert_eq!(
        items.len(),
        1,
        "the new hours joined the line: {}",
        added.json
    );
    assert_eq!(money(&items[0]["quantity"]), 3.0);
    assert_eq!(
        items[0]["entries"].as_array().map(Vec::len),
        Some(2),
        "{}",
        added.json
    );
}

/// One bill as an Excel file (F06596, core::table).
#[tokio::test]
async fn one_bill_exports_as_an_excel_file() {
    let app = app().await;
    let admin = app.admin().await;
    let inv = id(&make(&admin, two_lines()).await);
    let xlsx = admin
        .get(&format!("{BASE}/{inv}/export/csv?format=xlsx"))
        .await;
    assert_eq!(xlsx.status, 200);
    assert!(xlsx.body.starts_with(b"PK"), "an xlsx file is a zip");
    let kind = xlsx
        .headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(kind.contains("spreadsheetml"), "{kind}");
}

#[tokio::test]
async fn a_bill_refuses_a_tax_rate_above_100_percent() {
    let app = app().await;
    let admin = app.admin().await;
    for body in [
        json!({
            "client_id": 1,
            "tax_rate": "500",
            "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}],
        }),
        json!({"client_id": 1, "tax2_rate": "500"}),
        json!({
            "client_id": 1,
            "lines": [{"description": "Work", "quantity": "1", "unit_price": "100", "tax_rate": "500"}],
        }),
    ] {
        let reply = admin.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert!(
            reply.json.to_string().contains("rate"),
            "{body}: {}",
            reply.json
        );
    }
    assert_eq!(count(&app, "SELECT count(*) FROM invoices").await, 0);
    // 100 is allowed; the draft header and a line refuse more than 100 as well.
    let inv = make(
        &admin,
        json!({
            "client_id": 1,
            "tax_rate": "100",
            "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}],
        }),
    )
    .await;
    let inv_id = id(&inv);
    let line_id = id(&inv["items"][0]);
    let header = admin
        .patch(&format!("{BASE}/{inv_id}"), json!({"tax_rate": "100.0001"}))
        .await;
    assert_eq!(header.status, 400, "{}", header.json);
    let new_line = admin
        .post(
            &format!("{BASE}/{inv_id}/lines"),
            json!({"description": "Extra", "unit_price": "1", "tax_rate": "500"}),
        )
        .await;
    assert_eq!(new_line.status, 400, "{}", new_line.json);
    let changed_line = admin
        .put(
            &format!("{BASE}/{inv_id}/lines/{line_id}"),
            json!({"tax_rate": "500"}),
        )
        .await;
    assert_eq!(changed_line.status, 400, "{}", changed_line.json);
    let stored: (i64, Option<i64>) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT tax_rate FROM invoices WHERE id = ?1",
                    [inv_id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT tax_rate FROM invoice_items WHERE id = ?1",
                    [line_id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(
        stored,
        (1_000_000, None),
        "the bill keeps its valid 100 % rate"
    );
}

#[tokio::test]
async fn removing_a_fee_line_in_step_one_frees_the_fee() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute("UPDATE projects SET is_fixed_fee = 1 WHERE id = 1", [])?;
        Ok(())
    })
    .await;
    let fee = admin
        .post(
            "/api/v1/projects/1/fees",
            json!({"name": "Setup", "fee_date": "2026-03-01", "amount": "100"}),
        )
        .await;
    assert_eq!(fee.status, 201, "{}", fee.json);
    let fee_id = id(&fee.json["fee"]);
    let made = admin
        .post(
            BASE,
            json!({
                "client_id": 1,
                "project_id": 1,
                "period_start": "2026-03-01",
                "period_end": "2026-03-31",
                "tax_rate": "0",
                "lines": []
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let inv = id(&made.json["invoice"]);
    let added = admin
        .post(&format!("{BASE}/{inv}/add"), json!({"fee_ids": [fee_id]}))
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    let line_id = id(&added.json["invoice"]["items"][0]);
    let removed = admin
        .post(
            &format!("{BASE}/{inv}/step-1"),
            json!({"remove_line_ids": [line_id]}),
        )
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    let lines: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM invoice_items WHERE id = ?1",
                [line_id],
                |x| x.get(0),
            )?)
        })
        .await;
    let (invoice_id, invoice_item_id): (Option<i64>, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT invoice_id, invoice_item_id FROM project_fees WHERE id = ?1",
                [fee_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(lines, 0, "the line was deleted");
    assert_eq!(
        (invoice_id, invoice_item_id),
        (None, None),
        "the fee is free again, not left pointing at the draft"
    );
}

async fn reserved_quantity(app: &TestApp, inv: i64) -> i64 {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT coalesce(sum(quantity), 0) FROM stock_reservations WHERE reservation_type = 'invoice'
             AND reservation_id = ?1 AND status = 'reserved'",
            [inv],
            |x| x.get::<_, i64>(0),
        )?)
    })
    .await
}

async fn stock_on_hand(app: &TestApp) -> i64 {
    app.read(|r| {
        Ok(r.query_row(
            "SELECT quantity_on_hand FROM warehouse_stock WHERE warehouse_id = 1 AND stock_item_id = 1",
            [],
            |x| x.get::<_, i64>(0),
        )?)
    })
    .await
}

async fn make_chair_bill(admin: &Client) -> (i64, i64) {
    let bill = make(
        admin,
        json!({ "client_id": 1, "project_id": 1, "tax_rate": "0", "lines": [
            { "description": "Chair", "quantity": "2", "unit_price": "50" }
        ] }),
    )
    .await;
    let inv = id(&bill);
    let line = bill["items"][0]["id"].as_i64().unwrap();
    let put = admin
        .put(
            &format!("{BASE}/{inv}/lines/{line}"),
            json!({ "stock_item_id": 1, "warehouse_id": 1, "quantity": "2" }),
        )
        .await;
    assert_eq!(put.status, 200, "{}", put.json);
    (inv, line)
}

#[tokio::test]
async fn stock_is_reserved_and_taken_once_across_changes_cancel_delete_and_repeat_send() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.set_setting("inventory_auto_reserve_on_invoice", "true")?;
        tx.set_setting("inventory_reduce_on_invoice_sent", "true")?;
        tx.set_setting("inventory_reduce_on_invoice_paid", "true")?;
        tx.execute(
            "INSERT INTO stock_items (id, sku, name, unit, is_active, is_trackable, currency_code, created_at, updated_at, created_by)
             VALUES (1, 'CHAIR-1', 'Chair', 'pcs', 1, 1, 'EUR', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
            [],
        )?;
        tx.execute(
            "INSERT INTO warehouses (id, name, code, is_active, created_at, updated_at, created_by)
             VALUES (1, 'Main', 'MAIN', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
            [],
        )?;
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved, created_at, updated_at)
             VALUES (1, 1, 100000, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;

    // Changing the line changes the one hold, never adds a second one.
    let (first, line) = make_chair_bill(&admin).await;
    assert_eq!(reserved_quantity(&app, first).await, 20000);
    let more = admin
        .put(
            &format!("{BASE}/{first}/lines/{line}"),
            json!({ "quantity": "3" }),
        )
        .await;
    assert_eq!(more.status, 200, "{}", more.json);
    assert_eq!(reserved_quantity(&app, first).await, 30000);
    // Cancelling the draft frees the hold.
    let (code, body) = status(&admin, first, "cancelled").await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(reserved_quantity(&app, first).await, 0);
    assert_eq!(stock_on_hand(&app).await, 100000);

    // Deleting a draft frees its hold too.
    let (second, _) = make_chair_bill(&admin).await;
    assert_eq!(reserved_quantity(&app, second).await, 20000);
    let deleted = admin
        .post(&format!("{BASE}/{second}/delete"), json!({}))
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    let left = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM stock_reservations WHERE reservation_type = 'invoice' AND reservation_id = ?1 AND status = 'reserved'",
                [second],
                |x| x.get::<_, i64>(0),
            )?)
        })
        .await;
    assert_eq!(left, 0);
    assert_eq!(stock_on_hand(&app).await, 100000);

    // Sending takes the stock once; paying and sending again do not take it a second time.
    let (third, _) = make_chair_bill(&admin).await;
    let (code, body) = status(&admin, third, "sent").await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(stock_on_hand(&app).await, 80000);
    let (code, body) = status(&admin, third, "paid").await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(
        stock_on_hand(&app).await,
        80000,
        "paid after sent takes stock once"
    );
    let again = status(&admin, third, "sent").await;
    assert_ne!(again.0, 200);
    assert_eq!(stock_on_hand(&app).await, 80000);
    let (sales, fulfilled): (i64, i64) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT count(*) FROM stock_movements WHERE movement_type = 'sale' AND reference_type = 'invoice'
                     AND reference_id = ?1",
                    [third],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT count(*) FROM stock_reservations WHERE reservation_type = 'invoice'
                     AND reservation_id = ?1 AND status = 'fulfilled'",
                    [third],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert_eq!(sales, 1, "one sale movement for the bill");
    assert_eq!(fulfilled, 1);
}

#[tokio::test]
async fn from_pay_to_and_bill_to_are_offered_on_the_bill_form_and_frozen_when_sent() {
    let app = app().await;
    let admin = app.admin().await;
    let entity = admin
        .post(
            "/api/v1/legal-entities",
            json!({"short_name": "Acme Ltd", "legal_name": "Acme Ltd", "address": "1 Road", "vat_number": "GB1"}),
        )
        .await;
    assert_eq!(entity.status, 201, "{}", entity.json);
    let entity_id = entity.json["billing_entity"]["id"].as_i64().unwrap();
    let account = admin
        .post(
            &format!("/api/v1/legal-entities/{entity_id}/accounts"),
            json!({"currency": "EUR", "iban": "GB82WEST12345698765432", "bank_name": "Bank", "details_text": "IBAN: {IBAN}"}),
        )
        .await;
    assert_eq!(account.status, 201, "{}", account.json);
    let account_id = account.json["payment_account"]["id"].as_i64().unwrap();
    let bill_to = admin
        .post(
            "/api/v1/clients/1/legal-entities",
            json!({"legal_name": "Acme GmbH", "vat_number": "DE9", "country": "DE"}),
        )
        .await;
    assert_eq!(bill_to.status, 201, "{}", bill_to.json);
    let bill_to_id = bill_to.json["client_entity"]["id"].as_i64().unwrap();

    // The form offers our legal entity and its account (From / Pay to) and the client's entity (Bill to).
    let context = admin.get("/api/v1/invoices/form-context?client_id=1").await;
    assert_eq!(context.status, 200, "{}", context.json);
    assert_eq!(context.json["seller"]["billing_enabled"], true);
    assert!(
        context.json["seller"]["billing_entities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == entity_id),
        "{}",
        context.json
    );
    assert_eq!(
        context.json["seller"]["billing_entity_data"][entity_id.to_string()]["accounts"][0]["id"],
        account_id,
        "{}",
        context.json
    );
    assert_eq!(context.json["bill_to"]["client_entities_enabled"], true);
    assert_eq!(
        context.json["bill_to"]["client_entity_data"]["byClient"]["1"][0]["legal_name"],
        "Acme GmbH",
        "{}",
        context.json
    );

    // A new draft keeps the chosen From, Pay to and Bill to with their snapshots.
    let bill = make(
        &admin,
        json!({
            "client_id": 1,
            "project_id": 1,
            "tax_rate": "0",
            "billing_entity_id": entity_id,
            "payment_account_id": account_id,
            "client_entity_id": bill_to_id,
            "lines": [{ "description": "Work", "quantity": "1", "unit_price": "100" }],
        }),
    )
    .await;
    let inv = id(&bill);
    assert_eq!(bill["billing_entity_id"], entity_id);
    assert_eq!(bill["payment_account_id"], account_id);
    assert_eq!(bill["client_entity_id"], bill_to_id);
    assert_eq!(bill["payment_details_text"], "IBAN: GB82WEST12345698765432");
    let (seller, buyer): (Option<String>, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT seller_snapshot, buyer_snapshot FROM invoices WHERE id = ?1",
                [inv],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert!(seller.unwrap_or_default().contains("Acme Ltd"));
    assert!(buyer.unwrap_or_default().contains("Acme GmbH"));

    // A sent bill keeps its sender.
    let (code, body) = status(&admin, inv, "sent").await;
    assert_eq!(code, 200, "{body}");
    let change = admin
        .put(
            &format!("{BASE}/{inv}"),
            json!({ "billing_entity_id": entity_id, "confirm_change": true }),
        )
        .await;
    assert_eq!(change.status, 409, "{}", change.json);
}

#[tokio::test]
async fn a_rate_keeps_its_decimals_until_hours_times_rate() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        tx.execute("UPDATE projects SET hourly_rate = 333333 WHERE id = 1", [])?;
        Ok(())
    })
    .await;
    entry(&app, admin.user_id, 1, "2026-02-10", 10800).await;
    let reply = admin
        .post(
            &format!("{BASE}/from-work"),
            json!({ "client_id": 1, "hours_layout": "project", "tax_rate": "0" }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let inv = reply.json["invoice"].clone();
    // 3 hours x 33.3333 = 99.9999, rounded once: 100.00 (33.33 first would give 99.99).
    assert_eq!(money(&inv["subtotal"]), 100.0, "{inv}");
    assert_eq!(money(&inv["items"][0]["unit_price"]), 33.3333, "{inv}");
}
