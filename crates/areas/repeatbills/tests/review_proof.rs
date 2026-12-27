//! Tests from review 7 that stay: the faults they once showed must not come back.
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
             VALUES (1, 'Acme', 'pay@acme.test', '1 Main Street', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, hourly_rate, created_at, updated_at)
             VALUES (1, 'Web', 1, 1000000, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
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

async fn count(app: &TestApp, sql: &'static str) -> i64 {
    app.read(move |r| Ok(r.query_row(sql, [], |x| x.get(0))?))
        .await
}

#[tokio::test]
async fn a_failed_auto_send_leaves_the_bill_issued_not_sent() {
    let app = app().await;
    let admin = app.admin().await;
    make(
        &admin,
        json!({
            "auto_send": true,
            "client_email": "not an address",
        }),
    )
    .await;
    let outcome = twb_core::jobs::run_job(&app.app, "generate_recurring_invoices").await;
    assert!(outcome.is_err(), "a failed mail must fail the job");
    let (status, _invoice_id): (String, i64) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT status, id FROM invoices ORDER BY id LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(
        status, "issued",
        "the bill must not be sent without its mail"
    );
    let mails = count(&app, "SELECT count(*) FROM invoice_emails").await;
    assert_eq!(mails, 0);
    assert!(app.mails().await.is_empty());
}

#[tokio::test]
async fn a_repeating_bill_runs_when_its_creators_scope_is_reduced() {
    let app = app().await;
    let ann = app
        .with_permissions(&["create_invoices", "view_clients", "view_projects"])
        .await;
    let ann_id = ann.user_id;
    let id = make(&ann, json!({})).await["id"].as_i64().unwrap();
    // The office takes the client and project rights away from Ann.
    app.write(move |tx| {
        tx.execute(
            "DELETE FROM role_permissions WHERE role_id IN
               (SELECT role_id FROM user_roles WHERE user_id = ?1)
               AND permission_id IN (SELECT id FROM permissions WHERE name IN ('view_clients', 'view_projects'))",
            params![ann_id],
        )?;
        Ok(())
    })
    .await;
    let admin = app.admin().await;
    let reply = admin
        .post(&format!("{BASE}/{id}/generate"), json!({"force": true}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let invoice_id = reply.json["invoice_id"].as_i64().unwrap();
    let created_by: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT created_by FROM invoices WHERE id = ?1",
                [invoice_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(created_by, ann_id);
}

#[tokio::test]
async fn the_interval_and_due_days_are_range_checked() {
    let app = app().await;
    let admin = app.admin().await;
    for (body, field) in [
        (json!({"interval": 1e30}), "interval"),
        (json!({"interval": 0}), "interval"),
        (json!({"interval": 1001}), "interval"),
        (json!({"due_date_days": 100000}), "due_date_days"),
        (json!({"due_date_days": -1}), "due_date_days"),
    ] {
        let reply = admin.post(BASE, template(body.clone())).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert!(
            reply.json["fields"][field].is_string(),
            "{body}: {}",
            reply.json
        );
    }
    let id = make(&admin, json!({})).await["id"].as_i64().unwrap();
    let bad = admin
        .put(&format!("{BASE}/{id}"), json!({"interval": 1001}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    let bad = admin
        .put(&format!("{BASE}/{id}"), json!({"due_date_days": 99999}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
}

#[tokio::test]
async fn template_events_reach_only_their_creator() {
    let app = app().await;
    let ann = app.manager().await;
    let id = make(&ann, json!({})).await["id"].as_i64().unwrap();
    ann.put(&format!("{BASE}/{id}"), json!({"name": "Renamed"}))
        .await;
    let rows: Vec<(String, Option<String>)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT name, audience FROM core_events WHERE name LIKE 'recurring_invoice.%' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert!(!rows.is_empty());
    for (name, audience) in rows {
        let text = audience.unwrap_or_default();
        assert!(
            !text.contains("view_all_invoices"),
            "{name} must not go to every viewer: {text}"
        );
        assert!(
            text.contains("user_id"),
            "{name} must name its creator: {text}"
        );
    }
}
