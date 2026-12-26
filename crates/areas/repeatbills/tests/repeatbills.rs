//! Repeating bills through the real doors. The clock is 2026-03-04 10:00 UTC, the money EUR.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/recurring-invoices";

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
        twb_repeatbills::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, address, created_at, updated_at)
             VALUES (1, 'Acme', 'pay@acme.test', '1 Main Street', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Bolt', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, hourly_rate, created_at, updated_at)
             VALUES (1, 'Web', 1, 1000000, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Other', 2, 500000, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

fn template(over: Value) -> Value {
    let mut body = json!({
        "name": "Monthly retainer",
        "project_id": 1,
        "client_id": 1,
        "client_name": "Acme",
        "client_email": "pay@acme.test",
        "client_address": "1 Main Street",
        "frequency": "monthly",
        "interval": 1,
        "next_run_date": "2026-03-04",
        "due_date_days": 30,
        "tax_rate": "19",
        "auto_include_time_entries": false,
    });
    for (key, value) in over.as_object().unwrap() {
        body[key] = value.clone();
    }
    body
}

async fn make(who: &Client, over: Value) -> Value {
    let reply = who.post(BASE, template(over)).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["recurring_invoice"].clone()
}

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

#[tokio::test]
async fn a_template_makes_a_bill_and_moves_to_its_next_date() {
    let app = app().await;
    let admin = app.admin().await;
    let made = make(&admin, json!({"next_run_date": "2026-03-05"})).await;
    let id = made["id"].as_i64().unwrap();
    assert_eq!(made["frequency"], "monthly");
    assert_eq!(made["start_date"], "2026-03-05");
    assert_eq!(made["client_address"], "1 Main Street");
    assert_eq!(made["project_name"], "Web");
    assert_eq!(made["is_active"], true);

    let list = admin.get(BASE).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["recurring_invoices"], list.json["items"]);
    assert_eq!(list.json["pagination"]["total"], 1);

    // Not due and not forced: no bill.
    let early = admin
        .post(&format!("{BASE}/{id}/generate"), json!({}))
        .await;
    assert_eq!(early.status, 200, "{}", early.json);
    assert_eq!(
        early.json["message"],
        "No invoice generated (not due yet or inactive)"
    );

    // Generate Now (force) makes a draft bill with the template's settings.
    let reply = admin
        .post(&format!("{BASE}/{id}/generate"), json!({"force": true}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let invoice = &reply.json["invoice"];
    let invoice_id = invoice["id"].as_i64().unwrap();
    assert_eq!(invoice["recurring_invoice_id"], id);
    assert_eq!(invoice["client_name"], "Acme");
    assert_eq!(invoice["client_email"], "pay@acme.test");
    assert_eq!(invoice["status"], "draft");
    assert_eq!(invoice["issue_date"], "2026-03-04");
    assert_eq!(invoice["due_date"], "2026-04-03");
    assert_eq!(invoice["tax_rate"], 19);
    assert_eq!(reply.json["invoice_id"], invoice_id);

    let after = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(
        after.json["recurring_invoice"]["next_run_date"],
        "2026-04-05"
    );
    assert!(after.json["recurring_invoice"]["last_generated_at"].is_string());
    let bill = admin.get(&format!("/api/v1/invoices/{invoice_id}")).await;
    assert_eq!(bill.status, 200, "{}", bill.json);
    assert_eq!(bill.json["invoice"]["recurring_invoice_id"], id);

    // On the next date the template is due.
    app.set_now("2026-04-05T10:00:00Z");
    let due = admin
        .post(&format!("{BASE}/{id}/generate"), json!({}))
        .await;
    assert_eq!(due.status, 201, "{}", due.json);
    let moved = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(
        moved.json["recurring_invoice"]["next_run_date"],
        "2026-05-05"
    );
}

#[tokio::test]
async fn the_job_makes_due_bills_once_with_their_hours_and_sends_them() {
    let app = app().await;
    let admin = app.admin().await;
    let id = make(
        &admin,
        json!({"auto_send": true, "auto_include_time_entries": true}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let person = admin.user_id;
    let on_project = entry(&app, person, 1, "2026-03-02", 7200).await;
    let elsewhere = entry(&app, person, 2, "2026-03-02", 3600).await;

    app.run_job("generate_recurring_invoices").await;

    let template = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(
        template.json["recurring_invoice"]["next_run_date"],
        "2026-04-04"
    );
    let invoice_id: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM invoices WHERE recurring_invoice_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    let bill = admin.get(&format!("/api/v1/invoices/{invoice_id}")).await;
    assert_eq!(bill.json["invoice"]["status"], "sent");
    assert_eq!(bill.json["invoice"]["subtotal"], 200);
    assert_eq!(bill.json["invoice"]["tax_amount"], 38);
    assert_eq!(bill.json["invoice"]["total_amount"], 238);
    // Only the hours of the template's project are on the bill.
    let linked: Vec<i64> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT time_entry_id FROM invoice_time_links WHERE invoice_id = ?1 AND released_at IS NULL ORDER BY time_entry_id",
            )?;
            let rows = q.query_map([invoice_id], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(linked, [on_project]);
    assert_ne!(on_project, elsewhere);
    // The mail with the PDF went to the client and is in the history.
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].to, ["pay@acme.test"]);
    assert!(
        mails[0].subject.contains(
            &bill.json["invoice"]["invoice_number"]
                .as_str()
                .unwrap()
                .to_owned()
        )
    );
    assert_eq!(mails[0].attachments.len(), 1);
    assert_eq!(mails[0].attachments[0].mime, "application/pdf");
    assert!(mails[0].attachments[0].filename.ends_with(".pdf"));
    assert_eq!(count(&app, "SELECT count(*) FROM invoice_emails").await, 1);

    // Safe to run twice: no second bill and no second mail.
    app.run_job("generate_recurring_invoices").await;
    assert_eq!(count(&app, "SELECT count(*) FROM invoices").await, 1);
    assert_eq!(count(&app, "SELECT count(*) FROM invoice_emails").await, 1);
}

#[tokio::test]
async fn a_template_without_auto_send_and_hours_makes_a_plain_draft() {
    let app = app().await;
    let admin = app.admin().await;
    let id = make(
        &admin,
        json!({"auto_send": false, "auto_include_time_entries": false}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let person = admin.user_id;
    entry(&app, person, 1, "2026-03-02", 7200).await;
    app.run_job("generate_recurring_invoices").await;
    let bill = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status, total_amount FROM invoices WHERE recurring_invoice_id = ?1",
                [id],
                |x| Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?)),
            )?)
        })
        .await;
    assert_eq!(bill, ("draft".to_owned(), 0));
    assert!(app.mails().await.is_empty());
}

#[tokio::test]
async fn the_job_switches_off_ended_templates_and_skips_inactive_ones() {
    let app = app().await;
    let admin = app.admin().await;
    let ended = make(
        &admin,
        json!({"name": "Ended", "next_run_date": "2026-03-01", "end_date": "2026-03-03"}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let inactive = make(
        &admin,
        json!({"name": "Off", "next_run_date": "2026-03-01", "is_active": false}),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    app.run_job("generate_recurring_invoices").await;
    assert_eq!(count(&app, "SELECT count(*) FROM invoices").await, 0);
    let ended_now = admin.get(&format!("{BASE}/{ended}")).await;
    assert_eq!(ended_now.json["recurring_invoice"]["is_active"], false);
    let inactive_now = admin.get(&format!("{BASE}/{inactive}")).await;
    assert_eq!(inactive_now.json["recurring_invoice"]["is_active"], false);
    assert_eq!(
        inactive_now.json["recurring_invoice"]["next_run_date"],
        "2026-03-01"
    );
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let admin = app.admin().await;
    for body in [
        json!({}),
        json!({"name": "x"}),
        template(json!({"frequency": "hourly"})),
        template(json!({"next_run_date": "tomorrow"})),
        template(json!({"tax_rate": "101"})),
        template(json!({"tax_rate": "lots"})),
        template(json!({"tax2_rate": "-1"})),
        template(json!({"tax2_compound": "maybe"})),
        template(json!({"interval": "two"})),
        template(json!({"project_id": 99})),
        template(json!({"client_id": 2})),
    ] {
        let reply = admin.post(BASE, body.clone()).await;
        assert!(
            matches!(reply.status, 400 | 404),
            "{body}: {} {}",
            reply.status,
            reply.json
        );
    }
    let missing = admin.post(BASE, json!({})).await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json["code"], "validation_error");
    assert!(missing.json["error"]
        .as_str()
        .unwrap()
        .contains("Missing required fields: name, project_id, client_id, client_name, frequency, next_run_date"));
    let bad_frequency = admin
        .post(BASE, template(json!({"frequency": "hourly"})))
        .await;
    assert_eq!(bad_frequency.json["error"], "Invalid frequency");
    let bad_tax = admin.post(BASE, template(json!({"tax_rate": "101"}))).await;
    assert_eq!(bad_tax.json["code"], "validation_error");
    assert_eq!(bad_tax.json["fields"]["tax_rate"], "Invalid tax rate");

    let id = make(&admin, json!({"end_date": "2026-12-31", "notes": "first"})).await["id"]
        .as_i64()
        .unwrap();
    for (body, field) in [
        (json!({"interval": "two"}), "interval"),
        (json!({"tax_rate": "none"}), "tax_rate"),
        (json!({"tax2_rate": "200"}), "tax2_rate"),
        (json!({"due_date_days": "many"}), "due_date_days"),
        (json!({"tax2_compound": "maybe"}), "tax2_compound"),
    ] {
        let reply = admin.put(&format!("{BASE}/{id}"), body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        assert!(reply.json["fields"][field].is_string(), "{}", reply.json);
    }
    // An unknown frequency is kept as it is, as the old API did.
    let same = admin
        .put(&format!("{BASE}/{id}"), json!({"frequency": "hourly"}))
        .await;
    assert_eq!(same.status, 200, "{}", same.json);
    assert_eq!(same.json["recurring_invoice"]["frequency"], "monthly");
    // null removes a value; a new date becomes the series anchor.
    let changed = admin
        .put(
            &format!("{BASE}/{id}"),
            json!({"end_date": null, "notes": null, "next_run_date": "2026-03-10", "tax2_rate": "5", "tax2_compound": "1"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    let made = &changed.json["recurring_invoice"];
    assert_eq!(made["end_date"], Value::Null);
    assert_eq!(made["notes"], Value::Null);
    assert_eq!(made["start_date"], "2026-03-10");
    assert_eq!(made["next_run_date"], "2026-03-10");
    assert_eq!(made["tax2_rate"], 5);
    assert_eq!(made["tax2_compound"], true);
    assert_eq!(admin.get(&format!("{BASE}/999")).await.status, 404);
    assert_eq!(
        admin
            .put(&format!("{BASE}/999"), json!({"name": "x"}))
            .await
            .status,
        404
    );
    let bad_sort = admin.get(&format!("{BASE}?sort=password")).await;
    assert_eq!(bad_sort.status, 400);
}

#[tokio::test]
async fn the_doors_are_closed_without_sign_in_key_scope_or_module() {
    let app = app().await;
    let manager = app.manager().await;
    let no_invoice_rights = app.with_permissions(&["view_projects"]).await;
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    assert_eq!(no_invoice_rights.get(BASE).await.status, 403);
    assert_eq!(
        no_invoice_rights
            .post(BASE, template(json!({})))
            .await
            .status,
        403
    );
    let reader = app.api_key(&manager, &["read:recurring_invoices"]).await;
    assert_eq!(reader.get(BASE).await.status, 200);
    assert_eq!(reader.post(BASE, template(json!({}))).await.status, 403);
    let writer = app.api_key(&manager, &["write:recurring_invoices"]).await;
    let made = writer.post(BASE, template(json!({}))).await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(writer.get(BASE).await.status, 403);
    let other_scope = app.api_key(&manager, &["read:projects"]).await;
    assert_eq!(other_scope.get(BASE).await.status, 403);
    assert_eq!(
        manager
            .clone()
            .without_header("x-twb")
            .post(BASE, template(json!({})))
            .await
            .status,
        403
    );
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["recurring_invoices"]"#))
        .await;
    let off = manager.get(BASE).await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
}

#[tokio::test]
async fn nobody_sees_or_changes_the_template_of_another_person() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let id = make(&ann, json!({})).await["id"].as_i64().unwrap();
    let path = format!("{BASE}/{id}");
    assert_eq!(bob.get(&path).await.status, 404);
    assert_eq!(bob.put(&path, json!({"name": "Mine"})).await.status, 404);
    assert_eq!(bob.delete(&path).await.status, 404);
    assert_eq!(
        bob.post(&format!("{path}/delete"), json!({})).await.status,
        404
    );
    assert_eq!(
        bob.post(&format!("{path}/generate"), json!({"force": true}))
            .await
            .status,
        404
    );
    assert_eq!(bob.get(BASE).await.json["total"], 0);
    // An admin sees and changes every template.
    let boss = app.admin().await;
    assert_eq!(boss.get(&path).await.status, 200);
    assert_eq!(
        boss.put(&path, json!({"name": "Renamed"})).await.status,
        200
    );
    // The creator may not use a client or project outside the person's scope.
    let limited = app.with_permissions(&["create_invoices"]).await;
    let denied = limited.post(BASE, template(json!({}))).await;
    assert_eq!(denied.status, 404, "{}", denied.json);
}

#[tokio::test]
async fn the_api_delete_stops_a_template_and_the_screen_delete_removes_it() {
    let app = app().await;
    let admin = app.admin().await;
    let id = make(&admin, json!({})).await["id"].as_i64().unwrap();
    let deactivated = admin.delete(&format!("{BASE}/{id}")).await;
    assert_eq!(deactivated.status, 200, "{}", deactivated.json);
    assert_eq!(
        deactivated.json["message"],
        "Recurring invoice deactivated successfully"
    );
    let stopped = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(stopped.json["recurring_invoice"]["is_active"], false);
    // A bill it made stays when the template is removed, without the link.
    let reply = admin
        .post(&format!("{BASE}/{id}/generate"), json!({"force": true}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let invoice_id = reply.json["invoice_id"].as_i64().unwrap();
    let removed = admin.post(&format!("{BASE}/{id}/delete"), json!({})).await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(admin.get(&format!("{BASE}/{id}")).await.status, 404);
    let bill = admin.get(&format!("/api/v1/invoices/{invoice_id}")).await;
    assert_eq!(bill.status, 200, "{}", bill.json);
    assert_eq!(bill.json["invoice"]["recurring_invoice_id"], Value::Null);
}

#[tokio::test]
async fn each_change_is_logged_and_announced() {
    let app = app().await;
    let admin = app.admin().await;
    let id = make(&admin, json!({})).await["id"].as_i64().unwrap();
    admin
        .put(&format!("{BASE}/{id}"), json!({"name": "New name"}))
        .await;
    admin.delete(&format!("{BASE}/{id}")).await;
    let names: Vec<String> = app
        .events()
        .await
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "recurring_invoice.created",
            "recurring_invoice.updated",
            "recurring_invoice.updated"
        ]
    );
    let actions: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'recurring_invoice' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(actions, ["created", "updated", "updated"]);
}

#[tokio::test]
async fn repeating_costs_keep_their_old_project_paths() {
    let app = app().await;
    let admin = app.admin().await;
    let made = admin
        .post(
            "/api/v1/projects/1/recurring-costs",
            json!({
                "description": "Hosting",
                "category": "hosting",
                "amount": "60",
                "frequency": "monthly",
                "next_run_date": "2026-03-05",
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let rid = made.json["recurring_cost"]["id"].as_i64().unwrap();
    let base = format!("/api/v1/projects/1/recurring-costs/{rid}");
    let one = admin.get(&base).await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(one.json["recurring_cost"]["description"], "Hosting");
    // Wrong project: not found.
    assert_eq!(
        admin
            .get(&format!("/api/v1/projects/2/recurring-costs/{rid}"))
            .await
            .status,
        404
    );
    let changed = admin.patch(&base, json!({"amount": "25"})).await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(
        changed.json["message"],
        "Recurring project cost updated successfully"
    );
    assert_eq!(changed.json["recurring_cost"]["amount"], 25);
    // Force false when not due makes nothing.
    let early = admin
        .post(&format!("{base}/generate"), json!({"force": false}))
        .await;
    assert_eq!(early.status, 200, "{}", early.json);
    assert_eq!(
        early.json["message"],
        "No cost generated (not due yet or inactive)"
    );
    // The manual old door generates at once by default and moves the date.
    let generated = admin.post(&format!("{base}/generate"), json!({})).await;
    assert_eq!(generated.status, 201, "{}", generated.json);
    assert_eq!(generated.json["cost"]["amount"], 25);
    assert_eq!(generated.json["cost"]["recurring_cost_id"], rid);
    let after = admin.get(&base).await;
    assert_eq!(after.json["recurring_cost"]["next_run_date"], "2026-04-05");
    let removed = admin.delete(&base).await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(
        removed.json["message"],
        "Recurring project cost deleted successfully"
    );
    assert_eq!(admin.get(&base).await.status, 404);
}

#[tokio::test]
async fn a_missing_cost_of_a_draft_becomes_a_monthly_repeating_cost_once() {
    let app = app().await;
    let admin = app.admin().await;
    let creator = admin.user_id;
    let draft = admin
        .post(
            "/api/v1/invoices",
            json!({"client_id": 1, "project_id": 1, "tax_rate": "0"}),
        )
        .await;
    assert_eq!(draft.status, 201, "{}", draft.json);
    let inv = draft.json["invoice"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET period_start = '2026-03-01', period_end = '2026-03-31' WHERE id = ?1",
            [inv],
        )?;
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, project_id, client_id, client_name, issue_date, due_date,
                 status, total_amount, currency_code, payment_status, period_start, period_end,
                 created_by, created_at, updated_at)
             VALUES ('INV-OLD', 1, 1, 'Acme', '2026-01-31', '2026-02-28', 'sent', 250000, 'EUR',
                 'unpaid', '2026-02-01', '2026-02-28', ?1, ?2, ?2)",
            params![creator, now],
        )?;
        let old = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO project_costs (project_id, user_id, description, category, amount, currency_code,
                 billable, invoiced, cost_date, invoice_id, created_at, updated_at)
             VALUES (1, ?1, 'Hosting fee', 'Software', 250000, 'EUR', 1, 1, '2026-02-15', ?2, ?3, ?3)",
            params![creator, old, now],
        )?;
        // An ended repeating cost with the same name does not stop a new one.
        tx.execute(
            "INSERT INTO recurring_project_costs (project_id, user_id, description, category, amount,
                 currency_code, frequency, interval, next_run_date, is_active, created_at, updated_at)
             VALUES (1, ?1, 'Hosting fee', 'Software', 250000, 'EUR', 'monthly', 1, '2026-02-01', 0, ?2, ?2)",
            params![creator, now],
        )?;
        Ok(())
    })
    .await;
    let body = json!({"project_id": 1, "description": "Hosting fee", "category": "Software", "amount": "25"});
    let first = admin
        .post(
            &format!("/api/v1/invoices/{inv}/costs/not-logged/recurring"),
            body.clone(),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    let made = admin
        .get("/api/v1/projects/1/recurring-costs?is_active=true")
        .await;
    let items = made.json["recurring_costs"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", made.json);
    assert_eq!(items[0]["frequency"], "monthly");
    assert_eq!(items[0]["next_run_date"], "2026-04-30");
    assert_eq!(items[0]["description"], "Hosting fee");
    // A second one is refused.
    let again = admin
        .post(
            &format!("/api/v1/invoices/{inv}/costs/not-logged/recurring"),
            body,
        )
        .await;
    assert_eq!(again.status, 409, "{}", again.json);
    assert_eq!(
        count(
            &app,
            "SELECT count(*) FROM recurring_project_costs WHERE is_active = 1"
        )
        .await,
        1
    );
}
