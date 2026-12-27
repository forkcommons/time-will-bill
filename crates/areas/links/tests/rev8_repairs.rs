//! Lasting tests for the repairs of review 8 in the links area.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use twb_core::axum::Router;
use twb_core::axum::body::Body;
use twb_core::axum::extract::{Request, State};
use twb_core::axum::http::{StatusCode, header};
use twb_core::axum::response::Response;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::testing::TestApp;

const INTEGRATIONS: &str = "/api/v1/integrations";

#[derive(Default)]
struct Calls {
    gusto_posts: usize,
    jira_queries: Vec<String>,
    qb_time: Vec<Value>,
    xero_invoice_keys: Vec<String>,
    xero_fail: bool,
    qb_fail: bool,
    aw_bucket: String,
    aw_events: Vec<Value>,
}

fn reply(status: u16, body: Value, extra: Option<(&str, &str)>) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::from_u16(status).expect("status"))
        .header("content-type", "application/json");
    if let Some((name, value)) = extra {
        builder = builder.header(name, value);
    }
    builder.body(Body::from(body.to_string())).expect("reply")
}

async fn mock_handler(State(state): State<Arc<Mutex<Calls>>>, request: Request) -> Response {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or("").to_owned();
    let idem = request
        .headers()
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let bytes = twb_core::axum::body::to_bytes(request.into_body(), usize::MAX)
        .await
        .unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let mut m = state.lock().expect("mock");
    // Gusto payroll push
    if method == "POST" && path.contains("/companies/") && path.ends_with("/payrolls") {
        m.gusto_posts += 1;
        return reply(
            201,
            json!({"uuid": format!("GUSTO-BATCH-{}", m.gusto_posts)}),
            None,
        );
    }
    if method == "PUT" && path.contains("/payrolls/") {
        return reply(200, json!({}), None);
    }
    // OAuth token endpoints
    if method == "POST"
        && (path.ends_with("/token") || path.ends_with("/connect/token") || path == "/oauth/token")
    {
        return reply(
            200,
            json!({
                "access_token": "ACCESS",
                "refresh_token": "REFRESH",
                "expires_in": 3600,
                "token_type": "Bearer",
                "scope": "read write offline_access"
            }),
            None,
        );
    }
    if path == "/connections" {
        return reply(
            200,
            json!([{"tenantId": "TENANT1", "tenantName": "Example"}]),
            None,
        );
    }
    // Jira
    if path.contains("/rest/api/3/search") {
        m.jira_queries.push(query);
        return reply(200, json!({"issues": []}), None);
    }
    if path.contains("/rest/api/3/issue/") && method == "GET" {
        return reply(
            200,
            json!({
                "id": "10001",
                "key": "PROJ-1",
                "fields": {
                    "summary": "Fix login",
                    "description": {"content": [{"content": [{"text": "Details"}]}]},
                    "status": {"name": "In Progress"},
                    "project": {"key": "PROJ"}
                }
            }),
            None,
        );
    }
    if path.contains("/rest/api/3/myself") {
        return reply(200, json!({"displayName": "Jira User"}), None);
    }
    // QuickBooks
    if path.ends_with("/query") {
        return reply(200, json!({"QueryResponse": {}}), None);
    }
    if path.ends_with("/invoice") && method == "POST" {
        if m.qb_fail {
            return reply(500, json!({"fault": {"error": [{"detail": "down"}]}}), None);
        }
        return reply(200, json!({"Invoice": {"Id": "QBINV1"}}), None);
    }
    if path.ends_with("/timeactivity") && method == "POST" {
        m.qb_time.push(body);
        return reply(200, json!({"TimeActivity": {"Id": "TA1"}}), None);
    }
    // ADP
    if path.contains("/hr/v2/workers") {
        return reply(401, json!({"error": "unauthorized"}), None);
    }
    // Xero
    if path.contains("/api.xro/2.0/Invoices") && method == "POST" {
        let key = idem.clone().unwrap_or_default();
        if !m.xero_invoice_keys.contains(&key) {
            m.xero_invoice_keys.push(key);
        }
        if m.xero_fail {
            return reply(500, json!({"Message": "temporary"}), None);
        }
        let index = m
            .xero_invoice_keys
            .iter()
            .position(|k| *k == idem.clone().unwrap_or_default())
            .unwrap_or(0)
            + 1;
        return reply(
            200,
            json!({"Invoices": [{"InvoiceID": format!("XINV-{index}")}]}),
            None,
        );
    }
    if path.contains("/api.xro/2.0/Users") && method == "GET" {
        return reply(200, json!({"Users": [{"UserID": "XUSER1"}]}), None);
    }
    if path.contains("/api.xro/2.0/Receipts") && method == "PUT" {
        return reply(200, json!({"Receipts": [{"ReceiptID": "XREC1"}]}), None);
    }
    if path.contains("/api.xro/2.0/ExpenseClaims") && method == "PUT" {
        return reply(
            200,
            json!({"ExpenseClaims": [{"ExpenseClaimID": "XEXP1"}]}),
            None,
        );
    }
    // ActivityWatch
    if path == "/api/0/buckets/" {
        let mut map = serde_json::Map::new();
        map.insert(m.aw_bucket.clone(), json!({}));
        return reply(200, Value::Object(map), None);
    }
    if path.starts_with("/api/0/buckets/") && path.ends_with("/events") {
        return reply(200, Value::Array(m.aw_events.clone()), None);
    }
    if path.contains("googleapis") || path.contains("oauth2") {
        return reply(400, json!({"error": "stub"}), None);
    }
    reply(404, json!({}), None)
}

async fn stand_in(app: &TestApp) -> Arc<Mutex<Calls>> {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let router = Router::new()
        .fallback(mock_handler)
        .with_state(calls.clone());
    let _ = app.stand_in(router).await;
    calls
}

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_clients::area(),
        twb_projects::area(),
        twb_tasks::area(),
        twb_time::area(),
        twb_links::area(),
    ])
    .await
}

async fn emit_invoice_sent(c: twb_core::Ctx) -> twb_core::Result<twb_core::Json<Value>> {
    c.write(|tx| {
        tx.event("invoice.sent", json!({"id": 1, "invoice_id": 1}))?;
        Ok(())
    })
    .await?;
    Ok(twb_core::Json(json!({"ok": true})))
}

fn event_area() -> twb_core::Area {
    twb_core::Area::new("event_test")
        .events(&["invoice.sent"])
        .routes(|r| {
            r.post(
                "/api/v1/test/emit-invoice-sent",
                twb_core::Need::signed_in(),
                emit_invoice_sent,
            )
        })
}

async fn app_with_events() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_clients::area(),
        twb_projects::area(),
        twb_tasks::area(),
        twb_time::area(),
        twb_links::area(),
        event_area(),
    ])
    .await
}

async fn set_setting(app: &TestApp, key: &'static str, value: &'static str) {
    app.write(move |tx| tx.set_setting(key, value)).await;
}

async fn make_client(app: &TestApp, created_by: i64, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, status, created_by, created_at, updated_at)
             VALUES (?1, 'client@example.test', 'active', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            params![name, created_by],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_project(app: &TestApp, created_by: i64, client_id: i64, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO projects (name, client_id, status, billable, created_by, created_at, updated_at)
             VALUES (?1, ?2, 'active', 1, ?3, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            params![name, client_id, created_by],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_invoice(app: &TestApp, created_by: i64, client_id: i64, number: &str) -> i64 {
    let number = number.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, subtotal,
                 tax_rate, tax_amount, total_amount, created_by, created_at, updated_at)
             VALUES (?1, 'Client One', ?2, '2026-03-01', '2026-03-31', 'sent', 1000000, 0, 0, 1000000, ?3, ?4, ?4)",
            params![number, client_id, created_by, now],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, created_at)
             VALUES (?1, 'Service', 10000, 1000000, 1000000, ?2)",
            params![id, now],
        )?;
        Ok(id)
    })
    .await
}

async fn make_time_entry(app: &TestApp, user_id: i64, project_id: i64, seconds: i64) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                 duration_seconds, billable, paid, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-02', '2026-03-02T09:00:00Z', '2026-03-02T11:00:00Z', ?3, 1, 0, ?4, ?4)",
            params![user_id, project_id, seconds, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn set_credentials(app: &TestApp, integration_id: i64, access: &str) {
    let access = access.to_owned();
    app.write(move |tx| {
        twb_links::store::save_credentials(
            tx,
            integration_id,
            twb_links::store::NewCredentials {
                access_token: Some(access),
                refresh_token: None,
                expires_at: None,
                token_type: Some("Bearer".to_owned()),
                scope: None,
                extra_data: Some(json!({})),
            },
        )
    })
    .await;
}

async fn setting(app: &TestApp, key: &'static str) -> String {
    app.read(move |r| Ok(r.setting::<String>(key).unwrap_or_default()))
        .await
}

#[tokio::test]
async fn providers_mark_gmail_global_and_activitywatch_per_user_and_member_cannot_change_gmail_credentials()
 {
    let app = app().await;
    let _calls = stand_in(&app).await;
    let member = app.member().await;
    let list = member.get(&format!("{INTEGRATIONS}/providers")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    let providers = list.json["providers"].as_array().unwrap();
    let flag = |name: &str| {
        providers.iter().find(|p| p["provider"] == name).unwrap()["is_global"]
            .as_bool()
            .unwrap()
    };
    assert!(flag("gmail"));
    assert!(flag("outlook_email"));
    assert!(!flag("activitywatch"));
    let reply = member
        .post(
            &format!("{INTEGRATIONS}/gmail/manage"),
            json!({"action": "update_credentials", "gmail_client_id": "attacker-id", "gmail_client_secret": "attacker-secret"}),
        )
        .await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    assert_eq!(setting(&app, "gmail_client_id").await, "");

    // The connect row and the callback lookup agree that gmail is global.
    let boss = app.admin().await;
    set_setting(&app, "app_base_url", "https://office.example.test").await;
    let creds = boss
        .post(
            &format!("{INTEGRATIONS}/gmail/manage"),
            json!({"action": "update_credentials", "gmail_client_id": "g-id", "gmail_client_secret": "g-secret"}),
        )
        .await;
    assert_eq!(creds.status, 200, "{}", creds.json);
    let connect = boss.get(&format!("{INTEGRATIONS}/gmail/connect")).await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    let state = connect.json["state"].as_str().unwrap_or("").to_owned();
    let is_global: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT is_global FROM integrations WHERE provider = 'gmail' ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(is_global, 1);
    let callback = boss
        .get(&format!(
            "{INTEGRATIONS}/gmail/callback?code=abc&state={state}"
        ))
        .await;
    let location = callback
        .headers
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    assert!(
        !location.contains("Integration%20not%20found"),
        "the callback must find the global integration: {location}"
    );
}

#[tokio::test]
async fn a_member_cannot_list_or_rule_foreign_projects() {
    let app = app().await;
    let calls = stand_in(&app).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Secret Client").await;
    let secret_project = make_project(&app, boss.user_id, client, "Secret Project").await;
    let member = app.member().await;
    let list = member.get(INTEGRATIONS).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["projects"].as_array().unwrap().len(), 0);
    let rules = member
        .get(&format!("{INTEGRATIONS}/activitywatch/rules"))
        .await;
    assert_eq!(rules.json["projects"].as_array().unwrap().len(), 0);
    let rule = member
        .post(
            &format!("{INTEGRATIONS}/activitywatch/rules"),
            json!({"name": "Mine", "pattern_type": "app", "pattern_value": "Code", "project_id": secret_project, "priority": 100}),
        )
        .await;
    assert_eq!(rule.status, 400, "{}", rule.json);
    set_setting(&app, "allow_private_addresses", "true").await;
    let setup = member
        .post(
            &format!("{INTEGRATIONS}/activitywatch/setup"),
            json!({"server_url": "http://127.0.0.1:5600", "default_project_id": secret_project}),
        )
        .await;
    assert_eq!(setup.status, 400, "{}", setup.json);
    // An integration configured with a foreign project does not import entries for it.
    let integration_id = app
        .write(move |tx| {
            let row = twb_links::store::ensure(tx, "activitywatch", "ActivityWatch", Some(member.user_id), false)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"server_url": "http://127.0.0.1:5600", "default_project_id": secret_project, "lookback_days": 7}),
            )?;
            Ok(row.id)
        })
        .await;
    {
        let mut state = calls.lock().expect("mock");
        state.aw_bucket = "aw-watcher-window_host".to_owned();
        state.aw_events = vec![
            json!({"timestamp": "2026-03-04T09:00:00Z", "duration": 600, "data": {"app": "VS Code", "title": "main.rs"}}),
        ];
    }
    let integration = app
        .read(move |r| twb_links::store::find_opened(r, integration_id))
        .await
        .expect("integration");
    let result = twb_links::sync::run(&app.app, &integration, "full").await;
    assert_eq!(result.imported, Some(0), "{}", result.message);
}

#[tokio::test]
async fn activitywatch_rule_input_takes_numbers_as_text() {
    let app = app().await;
    let _calls = stand_in(&app).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Internal").await;
    let project = make_project(&app, boss.user_id, client, "Coding").await;
    let reply = boss
        .post(
            &format!("{INTEGRATIONS}/activitywatch/rules"),
            json!({
                "name": "Code",
                "pattern_type": "app",
                "pattern_value": "Code",
                "project_id": project.to_string(),
                "priority": "100",
                "min_duration_seconds": "60",
                "billable": true,
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["rule"]["project_id"], json!(project));
    assert_eq!(reply.json["rule"]["priority"], json!(100));
    assert_eq!(reply.json["rule"]["min_duration_seconds"], json!(60));
}

#[tokio::test]
async fn payroll_push_asks_before_a_second_push_of_the_same_period() {
    let app = app().await;
    let calls = stand_in(&app).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Internal").await;
    let project = make_project(&app, boss.user_id, client, "P").await;
    make_time_entry(&app, boss.user_id, project, 7200).await;
    app.write(move |tx| {
        let row = twb_links::store::ensure(tx, "gusto", "Gusto", None, true)?;
        let mapping =
            json!({boss.user_id.to_string(): {"employee_uuid": "EMP1", "job_uuid": "JOB1"}});
        twb_links::store::save_config(
            tx,
            row.id,
            &json!({"company_uuid": "COMP1", "employee_mapping": mapping}),
        )?;
        twb_links::store::save_credentials(
            tx,
            row.id,
            twb_links::store::NewCredentials {
                access_token: Some("gusto-access".to_owned()),
                refresh_token: None,
                expires_at: None,
                token_type: Some("Bearer".to_owned()),
                scope: None,
                extra_data: Some(json!({})),
            },
        )?;
        Ok(row.id)
    })
    .await;
    let push = |confirm: bool| {
        let boss = &boss;
        async move {
            let mut body =
                json!({"provider": "gusto", "start_date": "2026-03-01", "end_date": "2026-03-07"});
            if confirm {
                body["confirm"] = json!(true);
            }
            boss.post("/api/v1/payroll-sync", body).await
        }
    };
    let first = push(false).await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["success"], true, "{}", first.json);
    let second = push(false).await;
    assert_eq!(second.status, 409, "{}", second.json);
    assert_eq!(second.json["code"], "payroll_already_pushed");
    assert_eq!(calls.lock().expect("mock").gusto_posts, 1);
    let third = push(true).await;
    assert_eq!(third.status, 200, "{}", third.json);
    assert_eq!(third.json["success"], true, "{}", third.json);
    assert_eq!(calls.lock().expect("mock").gusto_posts, 2);
}

#[tokio::test]
async fn github_tasks_are_linked_by_project_and_reference() {
    let app = app().await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "C").await;
    let p1 = make_project(&app, boss.user_id, client, "Repo A").await;
    let p2 = make_project(&app, boss.user_id, client, "Repo B").await;
    let (first, second, owner_second, count, again) = app
        .write(move |tx| {
            let actor = twb_core::User::load(tx, boss.user_id)?.expect("actor");
            let first = twb_links::sync::ensure_task(
                tx,
                &actor,
                p1,
                "github_connector",
                "github_issue_1",
                "Issue 1 A",
                None,
                "todo",
                json!({}),
            )?;
            let second = twb_links::sync::ensure_task(
                tx,
                &actor,
                p2,
                "github_connector",
                "github_issue_1",
                "Issue 1 B",
                None,
                "todo",
                json!({}),
            )?;
            let owner_second: i64 = tx.query_row(
                "SELECT project_id FROM tasks WHERE id = ?1",
                [second],
                |x| x.get(0),
            )?;
            let count: i64 = tx.query_row(
                "SELECT count(*) FROM tasks WHERE name LIKE 'Issue 1%'",
                [],
                |x| x.get(0),
            )?;
            let again = twb_links::sync::ensure_task(
                tx,
                &actor,
                p1,
                "github_connector",
                "github_issue_1",
                "Issue 1 A2",
                None,
                "todo",
                json!({}),
            )?;
            Ok((first, second, owner_second, count, again))
        })
        .await;
    assert_ne!(first, second);
    assert_eq!(owner_second, p2);
    assert_eq!(count, 2);
    assert_eq!(again, first);
}

#[tokio::test]
async fn jira_incremental_puts_the_date_before_order_by() {
    let app = app().await;
    let calls = stand_in(&app).await;
    let boss = app.admin().await;
    let id = app
        .write(move |tx| {
            let row = twb_links::store::ensure(tx, "jira", "Jira", Some(boss.user_id), false)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"jira_url": "https://jira.example.test", "auto_sync": true, "sync_user_id": boss.user_id}),
            )?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("jira-access".to_owned()),
                    refresh_token: None,
                    expires_at: None,
                    token_type: Some("Bearer".to_owned()),
                    scope: None,
                    extra_data: Some(json!({})),
                },
            )?;
            Ok(row.id)
        })
        .await;
    let integration = app
        .read(move |r| twb_links::store::find_opened(r, id))
        .await
        .expect("integration");
    let result = twb_links::sync::run(&app.app, &integration, "incremental").await;
    assert!(result.success, "{}", result.message);
    let queries = calls.lock().expect("mock").jira_queries.clone();
    let decoded: Vec<String> = queries
        .iter()
        .map(|q| {
            url::form_urlencoded::parse(q.as_bytes())
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("&")
        })
        .collect();
    assert!(
        decoded
            .iter()
            .any(|q| q.contains("AND updated >= -7d ORDER BY updated DESC")),
        "{decoded:?}"
    );
    assert!(
        !decoded
            .iter()
            .any(|q| q.contains("ORDER BY updated DESC AND"))
    );
}

#[tokio::test]
async fn quickbooks_time_activity_rounds_minutes_into_hours_and_uses_work_date() {
    let app = app().await;
    let calls = stand_in(&app).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "C").await;
    let project = make_project(&app, boss.user_id, client, "P").await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                 duration_seconds, billable, paid, notes, created_at, updated_at)
             VALUES (?1, ?2, (SELECT client_id FROM projects WHERE id = ?2), '2026-03-05',
                 '2026-03-04T23:30:00Z', '2026-03-05T00:29:59Z', 3599, 1, 0, 'night work', ?3, ?3)",
            params![boss.user_id, project, now],
        )?;
        Ok(())
    })
    .await;
    let mapping = json!({boss.user_id.to_string(): "E1"});
    let id = app
        .write(move |tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({
                    "realm_id": "R1",
                    "sync_invoices": false,
                    "sync_expenses": false,
                    "sync_time_entries": true,
                    "sync_items": ["time_entries"],
                    "employee_mapping": mapping,
                }),
            )?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("qb-access".to_owned()),
                    refresh_token: None,
                    expires_at: None,
                    token_type: Some("Bearer".to_owned()),
                    scope: None,
                    extra_data: Some(json!({})),
                },
            )?;
            Ok(row.id)
        })
        .await;
    let integration = app
        .read(move |r| twb_links::store::find_opened(r, id))
        .await
        .expect("integration");
    let _ = twb_links::sync::run(&app.app, &integration, "full").await;
    let payloads = calls.lock().expect("mock").qb_time.clone();
    assert_eq!(payloads.len(), 1, "{payloads:?}");
    assert_eq!(payloads[0]["Hours"], json!(1));
    assert_eq!(payloads[0]["Minutes"], json!(0));
    assert_eq!(payloads[0]["TxnDate"], json!("2026-03-05"));
}

#[tokio::test]
async fn adp_test_connection_fails_on_401() {
    let app = app().await;
    let _calls = stand_in(&app).await;
    let boss = app.admin().await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "adp", "ADP Workforce Now", None, true)?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("bad-token".to_owned()),
                    refresh_token: None,
                    expires_at: None,
                    token_type: Some("Bearer".to_owned()),
                    scope: None,
                    extra_data: Some(json!({})),
                },
            )?;
            Ok(row.id)
        })
        .await;
    let reply = boss
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], false, "{}", reply.json);
}

#[tokio::test]
async fn a_retry_does_not_resolve_an_error_when_sync_reported_errors() {
    let app = app().await;
    let _calls = stand_in(&app).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Unmapped Client").await;
    make_invoice(&app, boss.user_id, client, "INV-1").await;
    let (error_id, invoice_id) = app
        .write(move |tx| {
            let now = tx.now();
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({
                    "realm_id": "R1",
                    "sync_invoices": true,
                    "sync_expenses": false,
                    "sync_time_entries": false,
                    "sync_items": ["invoices"],
                    "customer_mappings": {},
                }),
            )?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("qb-access".to_owned()),
                    refresh_token: None,
                    expires_at: None,
                    token_type: Some("Bearer".to_owned()),
                    scope: None,
                    extra_data: Some(json!({})),
                },
            )?;
            let invoice_id: i64 = tx.query_row(
                "SELECT id FROM invoices ORDER BY id DESC LIMIT 1",
                [],
                |x| x.get(0),
            )?;
            let error_id = twb_links::store::record_sync_error(
                tx,
                "quickbooks",
                "invoice",
                Some(invoice_id),
                "Customer mapping not found",
            )?;
            tx.execute(
                "UPDATE integrations SET is_active = 1 WHERE id = ?1",
                [row.id],
            )?;
            let _ = now;
            Ok((error_id, invoice_id))
        })
        .await;
    let reply = boss
        .post(
            &format!("{INTEGRATIONS}/sync-errors/{error_id}/retry"),
            json!({}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], false, "{}", reply.json);
    let resolved: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT resolved FROM integration_sync_errors WHERE id = ?1",
                [error_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(resolved, 0);
    let others: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM integration_sync_errors WHERE entity_id = ?1 AND resolved = 0",
                [invoice_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(others >= 1);
}

#[tokio::test]
async fn a_wizard_saves_client_id_and_secret() {
    let app = app().await;
    let _calls = stand_in(&app).await;
    let boss = app.admin().await;
    let reply = boss
        .post(
            &format!("{INTEGRATIONS}/quickbooks/wizard"),
            json!({
                "quickbooks_client_id": "qb-id",
                "quickbooks_client_secret": "qb-secret",
                "wizard_final_step": true,
                "wizard_step": 2,
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(setting(&app, "quickbooks_client_id").await, "qb-id");
    let secret = app
        .read(|r| {
            Ok(r.secret_setting("quickbooks_client_secret")
                .unwrap_or_default())
        })
        .await;
    assert!(!secret.is_empty());
}

#[tokio::test]
async fn xero_invoice_create_saves_a_mark_and_uses_the_same_idempotency_key_on_retry() {
    let app = app().await;
    let calls = stand_in(&app).await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Client One").await;
    make_invoice(&app, boss.user_id, client, "INV-1").await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "xero", "Xero", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"tenant_id": "TENANT1", "sync_invoices": true, "sync_expenses": false}),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "xero-access").await;
    calls.lock().expect("mock").xero_fail = true;
    let integration = app
        .read(move |r| twb_links::store::find_opened(r, id))
        .await
        .expect("integration");
    let failed = twb_links::sync::run(&app.app, &integration, "full").await;
    assert!(
        !failed.errors.is_empty(),
        "expected a failed call: {}",
        failed.message
    );
    let mark: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT external_id FROM integration_object_links WHERE provider = 'xero' AND entity_type = 'invoice' LIMIT 1",
                [],
                |x| x.get(0),
            )
            .ok())
        })
        .await;
    assert_eq!(mark.as_deref(), Some("pending"));
    calls.lock().expect("mock").xero_fail = false;
    let integration = app
        .read(move |r| twb_links::store::find_opened(r, id))
        .await
        .expect("integration");
    let ok = twb_links::sync::run(&app.app, &integration, "full").await;
    assert!(ok.errors.is_empty(), "{}", ok.message);
    assert_eq!(ok.synced_count, 1, "{}", ok.message);
    let saved: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT external_id FROM integration_object_links WHERE provider = 'xero' AND entity_type = 'invoice' LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(saved, "XINV-1");
    let keys = calls.lock().expect("mock").xero_invoice_keys.clone();
    assert_eq!(keys.len(), 1, "one invoice key, got {keys:?}");
    assert!(!keys[0].is_empty());
}

#[tokio::test]
async fn activitywatch_merged_run_keeps_one_entry_and_extends_it() {
    let app = app().await;
    let calls = stand_in(&app).await;
    set_setting(&app, "allow_private_addresses", "true").await;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Internal").await;
    let project = make_project(&app, boss.user_id, client, "Coding").await;
    let bucket = format!("aw-watcher-window_{}", "x".repeat(200));
    {
        let mut state = calls.lock().expect("mock");
        state.aw_bucket = bucket.clone();
        state.aw_events = vec![
            json!({"timestamp": "2026-03-04T09:00:00Z", "duration": 600, "data": {"app": "VS Code", "title": "main.rs"}}),
            json!({"timestamp": "2026-03-04T09:11:00Z", "duration": 600, "data": {"app": "VS Code", "title": "main.rs"}}),
        ];
    }
    let setup = boss
        .post(
            &format!("{INTEGRATIONS}/activitywatch/setup"),
            json!({
                "server_url": "http://127.0.0.1:5600",
                "default_project_id": project,
                "lookback_days": 7,
                "min_duration_seconds": 30,
                "review_mode": false,
            }),
        )
        .await;
    assert_eq!(setup.status, 200, "{}", setup.json);
    let integration_id = setup.json["integration"]["id"].as_i64().expect("id");
    let sync = |id: i64| {
        let boss = &boss;
        async move {
            boss.post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
                .await
        }
    };
    let first = sync(integration_id).await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["imported"], 1, "{}", first.json);
    let rows: Vec<(i64, i64)> = app
        .read(|r| {
            let mut q = r.prepare("SELECT id, duration_seconds FROM time_entries ORDER BY id")?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, 1260, "two merged events stay in one entry");
    // The run grows by a third event: the same entry gets longer, no overlapping second entry.
    calls.lock().expect("mock").aw_events.push(json!({
        "timestamp": "2026-03-04T09:23:00Z",
        "duration": 600,
        "data": {"app": "VS Code", "title": "main.rs"}
    }));
    let second = sync(integration_id).await;
    assert_eq!(second.status, 200, "{}", second.json);
    let rows: Vec<(i64, i64)> = app
        .read(|r| {
            let mut q = r.prepare("SELECT id, duration_seconds FROM time_entries ORDER BY id")?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(
        rows.len(),
        1,
        "an extended run must not make a second entry"
    );
    assert_eq!(rows[0].1, 1980, "the extension is added to the same entry");
}

#[tokio::test]
async fn jira_webhook_without_a_secret_is_refused() {
    let app = app().await;
    let _calls = stand_in(&app).await;
    let boss = app.admin().await;
    app.write(move |tx| {
        let row = twb_links::store::ensure(tx, "jira", "Jira", None, true)?;
        twb_links::store::save_config(
            tx,
            row.id,
            &json!({
                "jira_url": "https://jira.example.test",
                "auto_sync": true,
                "sync_user_id": boss.user_id,
                "webhook_secret": "",
            }),
        )?;
        twb_links::store::save_credentials(
            tx,
            row.id,
            twb_links::store::NewCredentials {
                access_token: Some("jira-access".to_owned()),
                refresh_token: None,
                expires_at: None,
                token_type: Some("Bearer".to_owned()),
                scope: None,
                extra_data: Some(json!({})),
            },
        )?;
        tx.execute(
            "UPDATE integrations SET is_active = 1 WHERE id = ?1",
            [row.id],
        )?;
        Ok(())
    })
    .await;
    let reply = app
        .anonymous()
        .post(
            "/api/v1/integrations/jira/webhook",
            json!({"webhookEvent": "jira:issue_created", "issue": {"key": "PROJ-1"}}),
        )
        .await;
    assert_ne!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], false, "{}", reply.json);
    let tasks: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM tasks", [], |x| x.get(0))?))
        .await;
    assert_eq!(tasks, 0);
}

#[tokio::test]
async fn sync_intervals_hourly_and_weekly_are_honoured() {
    let app = app().await;
    let _calls = stand_in(&app).await;
    let boss = app.admin().await;
    let id = app
        .write(move |tx| {
            let row = twb_links::store::ensure(tx, "jira", "Jira", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({
                    "jira_url": "https://jira.example.test",
                    "auto_sync": true,
                    "sync_interval": "weekly",
                    "sync_user_id": boss.user_id,
                    "last_scheduled_sync_at": "2026-03-04T10:00:00Z",
                }),
            )?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("jira-access".to_owned()),
                    refresh_token: None,
                    expires_at: None,
                    token_type: Some("Bearer".to_owned()),
                    scope: None,
                    extra_data: Some(json!({})),
                },
            )?;
            Ok(row.id)
        })
        .await;
    app.run_job("sync_integrations").await;
    assert_eq!(
        sync_events(&app, id).await,
        0,
        "a weekly sync does not run at once"
    );
    set_schedule(&app, id, "weekly", "2026-02-01T10:00:00Z").await;
    app.run_job("sync_integrations").await;
    assert_eq!(
        sync_events(&app, id).await,
        1,
        "a weekly sync runs when a week passed"
    );
    set_schedule(&app, id, "hourly", "2026-03-04T09:45:00Z").await;
    app.run_job("sync_integrations").await;
    assert_eq!(
        sync_events(&app, id).await,
        1,
        "an hourly sync waits an hour"
    );
    set_schedule(&app, id, "hourly", "2026-03-04T08:00:00Z").await;
    app.run_job("sync_integrations").await;
    assert_eq!(
        sync_events(&app, id).await,
        2,
        "an hourly sync runs after an hour"
    );
}

async fn sync_events(app: &TestApp, id: i64) -> i64 {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT count(*) FROM integration_events WHERE integration_id = ?1 AND event_type = 'sync'",
            [id],
            |x| x.get(0),
        )?)
    })
    .await
}

async fn set_schedule(app: &TestApp, id: i64, interval: &'static str, last: &'static str) {
    app.write(move |tx| {
        let current = twb_links::store::find_opened(tx, id)?.expect("integration");
        let mut cfg = current.config.clone();
        if let Some(map) = cfg.as_object_mut() {
            map.insert("sync_interval".to_owned(), json!(interval));
            map.insert("last_scheduled_sync_at".to_owned(), json!(last));
        }
        twb_links::store::save_config(tx, id, &cfg)
    })
    .await;
}

#[tokio::test]
async fn a_billing_event_sync_failure_is_reported_for_retry() {
    let app = app_with_events().await;
    let calls = stand_in(&app).await;
    calls.lock().expect("mock").qb_fail = true;
    let boss = app.admin().await;
    let client = make_client(&app, boss.user_id, "Client One").await;
    make_invoice(&app, boss.user_id, client, "INV-1").await;
    app.write(move |tx| {
        let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
        twb_links::store::save_config(
            tx,
            row.id,
            &json!({
                "realm_id": "R1",
                "auto_sync": true,
                "sync_invoices": true,
                "sync_expenses": false,
                "sync_time_entries": false,
                "sync_items": ["invoices"],
                "customer_mappings": {},
            }),
        )?;
        twb_links::store::save_credentials(
            tx,
            row.id,
            twb_links::store::NewCredentials {
                access_token: Some("qb-access".to_owned()),
                refresh_token: None,
                expires_at: None,
                token_type: Some("Bearer".to_owned()),
                scope: None,
                extra_data: Some(json!({})),
            },
        )?;
        tx.execute(
            "UPDATE integrations SET is_active = 1 WHERE id = ?1",
            [row.id],
        )?;
        Ok(())
    })
    .await;
    let reply = boss.post("/api/v1/test/emit-invoice-sent", json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let row: Option<(Option<String>, i64, Option<String>)> = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT done_at, attempts, last_error FROM core_deliveries
                 WHERE listener = 'links:invoice.sent' ORDER BY event_id DESC LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?)
        })
        .await;
    println!("delivery row: {row:?}");
    let (done_at, attempts, last_error) = row.expect("the listener got the event");
    assert!(
        done_at.is_none(),
        "the failed listener must wait for a retry"
    );
    assert!(attempts >= 1);
    assert!(last_error.is_some(), "the failure must be recorded");
}
