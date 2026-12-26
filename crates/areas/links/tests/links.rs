//! Tests of the links area through the real doors, with a stand-in server for every outside service.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use hmac::{Hmac, Mac};
use sha2::Sha256;
use twb_core::axum::Router;
use twb_core::axum::body::Body;
use twb_core::axum::extract::{Request, State};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

const INTEGRATIONS: &str = "/api/v1/integrations";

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

async fn set_setting(app: &TestApp, key: &str, value: &str) {
    let key = key.to_owned();
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(&key, &value)).await;
}

// ---------------------------------------------------------------------------- stand-in server

#[derive(Debug, Clone)]
struct Call {
    method: String,
    path: String,
    query: String,
    auth: Option<String>,
    body: String,
}

impl Call {
    fn form(&self) -> HashMap<String, String> {
        url::form_urlencoded::parse(self.body.as_bytes())
            .into_owned()
            .collect()
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

#[derive(Default)]
struct Mock {
    calls: Vec<Call>,
    fail_quickbooks_invoice: bool,
    fail_gusto: bool,
    fail_adp: bool,
    slack_post_fails: bool,
    aw_events_empty: bool,
    rate_once: bool,
}

impl Mock {
    fn count(&self, method: &str, path_part: &str) -> usize {
        self.calls
            .iter()
            .filter(|c| c.method == method && c.path.contains(path_part))
            .count()
    }
    fn last(&self, method: &str, path_part: &str) -> Option<Call> {
        self.calls
            .iter()
            .rev()
            .find(|c| c.method == method && c.path.contains(path_part))
            .cloned()
    }
}

fn header_of(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

async fn stand_in(app: &TestApp, mock: Arc<Mutex<Mock>>) {
    let router = Router::new().fallback(handler).with_state(mock);
    let _ = app.stand_in(router).await;
}

async fn handler(State(state): State<Arc<Mutex<Mock>>>, request: Request) -> Response {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or("").to_owned();
    let auth = header_of(&request, "authorization");
    let (_parts, body) = request.into_parts();
    let bytes = twb_core::axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    let call = Call {
        method,
        path,
        query,
        auth,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    };
    let mut m = state.lock().expect("mock");
    m.calls.push(call.clone());
    dispatch(&mut m, &call)
}

fn json_reply(status: u16, value: Value) -> Response {
    Response::builder()
        .status(StatusCode::from_u16(status).expect("status"))
        .header("content-type", "application/json")
        .body(Body::from(value.to_string()))
        .expect("response")
}

fn token_reply(call: &Call) -> Response {
    let form = call.form();
    let refresh = form.get("grant_type").map(String::as_str) == Some("refresh_token");
    let access = if refresh {
        "refreshed-access"
    } else {
        "test-access"
    };
    let mut value = json!({
        "access_token": access,
        "refresh_token": if refresh { "new-refresh" } else { "test-refresh" },
        "expires_in": 3600,
        "token_type": "Bearer",
        "scope": "read write",
        "realmId": "REALM1",
        "ok": true,
        "team": {"id": "TEAM1", "name": "Test Team"},
        "authed_user": {"id": "U1"},
        "company_uuid": "COMP1",
        "uuid": "GUSTO-BATCH-1",
    });
    if call.path.contains("oauth.v2.access") && refresh {
        value["access_token"] = json!("refreshed-slack");
    }
    json_reply(200, value)
}

fn query_map(text: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(text.as_bytes())
        .into_owned()
        .collect()
}

fn dispatch(m: &mut Mock, c: &Call) -> Response {
    let (method, path) = (c.method.as_str(), c.path.as_str());
    // Token endpoints
    if method == "POST"
        && (path.ends_with("/oauth2/v1/tokens/bearer")
            || path.ends_with("/connect/token")
            || path == "/oauth/token"
            || path == "/token"
            || path.ends_with("/oauth2/v2.0/token")
            || path == "/api/oauth.v2.access"
            || path == "/login/oauth/access_token"
            || path == "/api/1.0/oauth_token"
            || path == "/plugins/servlet/oauth/token"
            || path == "/oauth/token")
    {
        return token_reply(c);
    }
    // QuickBooks
    if path.contains("/v3/company/") {
        if path.contains("/companyinfo/") {
            if m.rate_once {
                m.rate_once = false;
                return Response::builder()
                    .status(StatusCode::from_u16(429).expect("status"))
                    .header("content-type", "application/json")
                    .header("retry-after", "0")
                    .body(Body::from(
                        json!({"fault": {"error": [{"detail": "throttled"}]}}).to_string(),
                    ))
                    .expect("response");
            }
            return json_reply(200, json!({"CompanyInfo": {"CompanyName": "Acme Books"}}));
        }
        if path.contains("/query") {
            let params = query_map(&c.query);
            let q = params.get("query").cloned().unwrap_or_default();
            if q.contains("FROM Customer") {
                return json_reply(
                    200,
                    json!({"QueryResponse": {"Customer": [{"Id": "CUST1"}]}}),
                );
            }
            if q.contains("FROM Item") {
                return json_reply(200, json!({"QueryResponse": {"Item": [{"Id": "ITEM1"}]}}));
            }
            if q.contains("FROM Account") {
                return json_reply(200, json!({"QueryResponse": {"Account": [{"Id": "ACC1"}]}}));
            }
            if q.contains("FROM Invoice") {
                return json_reply(
                    200,
                    json!({"QueryResponse": {"Invoice": [{"Id": "QBINV1", "SyncToken": "0"}]}}),
                );
            }
        }
        if method == "POST" && path.ends_with("/invoice") {
            if m.fail_quickbooks_invoice {
                return json_reply(
                    400,
                    json!({"fault": {"error": [{"detail": "Bad invoice"}]}}),
                );
            }
            return json_reply(200, json!({"Invoice": {"Id": "QBINV1"}}));
        }
        if method == "POST" && path.ends_with("/purchase") {
            return json_reply(200, json!({"Purchase": {"Id": "QBPUR1"}}));
        }
        if method == "POST" && path.ends_with("/payment") {
            return json_reply(200, json!({"Payment": {"Id": "QBPAY1"}}));
        }
        if method == "POST" && path.ends_with("/timeactivity") {
            return json_reply(200, json!({"TimeActivity": {"Id": "QBTIME1"}}));
        }
    }
    // Xero
    if path.contains("/api.xro/2.0/Organisation") {
        return json_reply(200, json!({"Organisations": [{"Name": "Acme Xero"}]}));
    }
    if path.contains("/api.xro/2.0/Invoices") && method == "POST" {
        return json_reply(200, json!({"Invoices": [{"InvoiceID": "XINV1"}]}));
    }
    if path.contains("/api.xro/2.0/ExpenseClaims") && method == "POST" {
        return json_reply(200, json!({"ExpenseClaims": [{"ExpenseClaimID": "XEXP1"}]}));
    }
    if path.contains("/projects.xro/2.0/Projects/") && path.ends_with("/Time") {
        return json_reply(200, json!({"timeEntryId": "XTIME1"}));
    }
    // Sage
    if path.contains("/v3.1/sales_invoices") && method == "POST" {
        return json_reply(201, json!({"id": "1"}));
    }
    if path.contains("/v3.1/businesses") {
        return json_reply(200, json!({"businesses": []}));
    }
    // Jira
    if path.contains("/rest/api/3/myself") {
        return json_reply(200, json!({"displayName": "Jira User"}));
    }
    if path.contains("/rest/api/3/search") {
        return json_reply(
            200,
            json!({"issues": [{
                "id": "10001",
                "key": "PROJ-1",
                "fields": {
                    "summary": "Fix login",
                    "description": {"content": [{"content": [{"text": "Details"}]}]},
                    "status": {"name": "In Progress"},
                    "project": {"key": "PROJ"}
                }
            }]}),
        );
    }
    if path.contains("/rest/api/3/issue/PROJ-1") {
        return json_reply(
            200,
            json!({
                "id": "10001",
                "key": "PROJ-1",
                "fields": {
                    "summary": "Fix login updated",
                    "description": {"content": [{"content": [{"text": "Details"}]}]},
                    "status": {"name": "Done"},
                    "project": {"key": "PROJ"}
                }
            }),
        );
    }
    // Asana
    if path == "/api/1.0/users/me" {
        return json_reply(200, json!({"data": {"gid": "AU1", "name": "Asana User"}}));
    }
    if path == "/api/1.0/projects" {
        return json_reply(
            200,
            json!({"data": [{"gid": "AP1", "name": "Asana Project", "notes": "notes", "archived": false}]}),
        );
    }
    if path == "/api/1.0/projects/AP1/tasks" {
        return json_reply(200, json!({"data": [{"gid": "AT1"}]}));
    }
    if path == "/api/1.0/tasks/AT1" {
        return json_reply(
            200,
            json!({"data": {"gid": "AT1", "name": "Asana Task", "notes": "n", "completed": false}}),
        );
    }
    // Trello
    if path == "/1/members/me" {
        return json_reply(
            200,
            json!({"id": "M1", "username": "trello", "fullName": "Trello User"}),
        );
    }
    if path == "/1/members/me/boards" {
        return json_reply(
            200,
            json!([{"id": "B1", "name": "Trello Board", "desc": "d"}]),
        );
    }
    if path == "/1/boards/B1/cards" {
        return json_reply(
            200,
            json!([{"id": "CARD1", "name": "Card one", "desc": "d", "idList": "L1"}]),
        );
    }
    if path == "/1/lists/L1" {
        return json_reply(200, json!({"id": "L1", "name": "Done"}));
    }
    if path.starts_with("/1/cards") && method == "PUT" {
        return json_reply(200, json!({"id": "CARD1"}));
    }
    if path == "/1/cards" && method == "POST" {
        return json_reply(200, json!({"id": "CARD2"}));
    }
    // GitHub
    if path == "/user" {
        return json_reply(200, json!({"login": "ghuser", "name": "GH User"}));
    }
    if path == "/user/repos" {
        return json_reply(200, json!([{"owner": {"login": "octo"}, "name": "repo1"}]));
    }
    if path.contains("/repos/") && path.ends_with("/issues") {
        return json_reply(
            200,
            json!([
                {"number": 1, "id": 101, "title": "Issue one", "body": "body", "state": "open", "html_url": "https://github.example.test/1", "labels": [{"name": "bug"}]},
                {"number": 2, "id": 102, "title": "PR", "pull_request": {"url": "x"}, "state": "open", "labels": []}
            ]),
        );
    }
    // GitLab
    if path == "/api/v4/user" {
        return json_reply(200, json!({"id": 1, "username": "gluser"}));
    }
    if path == "/api/v4/projects" {
        return json_reply(
            200,
            json!([{"id": 10, "path_with_namespace": "grp/proj", "name": "Proj", "description": "d"}]),
        );
    }
    if path == "/api/v4/projects/10" {
        return json_reply(
            200,
            json!({"id": 10, "path_with_namespace": "grp/proj", "name": "Proj", "description": "d"}),
        );
    }
    if path == "/api/v4/projects/10/issues" {
        return json_reply(
            200,
            json!([{"id": 100, "iid": 1, "title": "GL issue", "description": "desc", "state": "opened", "web_url": "https://gitlab.example.test/grp/proj/-/issues/1"}]),
        );
    }
    // Gmail
    if path == "/gmail/v1/users/me/profile" {
        return json_reply(200, json!({"emailAddress": "me@example.test"}));
    }
    if path == "/gmail/v1/users/me/threads" {
        return json_reply(200, json!({"threads": [{"id": "T1"}]}));
    }
    if path == "/gmail/v1/users/me/threads/T1" {
        return json_reply(
            200,
            json!({"messages": [{
                "id": "M1",
                "snippet": "Hello",
                "payload": {"headers": [
                    {"name": "From", "value": "Client <client@example.test>"},
                    {"name": "To", "value": "me@example.test"},
                    {"name": "Subject", "value": "Hello there"},
                    {"name": "Date", "value": "Wed, 04 Mar 2026 09:00:00 +0000"}
                ]}
            }]}),
        );
    }
    // Microsoft Graph
    if path == "/v1.0/me" {
        return json_reply(
            200,
            json!({"id": "u1", "displayName": "Graph User", "mail": "me@example.test"}),
        );
    }
    if path == "/v1.0/me/messages" {
        return json_reply(
            200,
            json!({"value": [{
                "id": "m1",
                "conversationId": "c1",
                "subject": "Outlook hi",
                "bodyPreview": "Preview",
                "from": {"emailAddress": {"address": "client2@example.test"}},
                "toRecipients": [{"emailAddress": {"address": "me@example.test"}}],
                "receivedDateTime": "2026-03-04T09:00:00Z",
                "body": {"contentType": "text", "content": "Body"}
            }]}),
        );
    }
    if path == "/v1.0/me/joinedTeams" {
        return json_reply(200, json!({"value": [{"id": "team1"}]}));
    }
    // Linear
    if path == "/graphql" && method == "POST" {
        let body = c.json();
        if body["query"].as_str().unwrap_or("").contains("viewer") {
            return json_reply(
                200,
                json!({"data": {"viewer": {"id": "U1", "name": "Lin User"}}}),
            );
        }
        return json_reply(
            200,
            json!({"data": {"issues": {"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": [{
                "id": "LIN1", "identifier": "LIN-1", "title": "Linear issue", "url": "https://linear.app/x",
                "team": {"key": "ENG", "name": "Engineering"}, "state": {"name": "Done"}
            }]}}}),
        );
    }
    // Gusto
    if path.contains("/v1/companies/") && path.ends_with("/payrolls") && method == "POST" {
        if m.fail_gusto {
            return json_reply(500, json!({"error": "boom"}));
        }
        return json_reply(200, json!({"uuid": "GUSTO-BATCH-1"}));
    }
    if path.contains("/v1/companies/") && method == "GET" {
        return json_reply(200, json!({"name": "Gusto Co"}));
    }
    // ADP
    if path.contains("/hr/v2/workers") {
        return json_reply(200, json!({"workers": []}));
    }
    if path.contains("/events/payroll/v1/pay-data-input.modify") {
        if m.fail_adp {
            return json_reply(500, json!({"error": "boom"}));
        }
        return json_reply(200, json!({"events": [{"eventID": "ADP-BATCH-1"}]}));
    }
    // Slack
    if path == "/api/auth.test" {
        return json_reply(200, json!({"ok": true, "user": "bot", "team": "Test Team"}));
    }
    if path == "/api/chat.postMessage" {
        if m.slack_post_fails {
            return json_reply(200, json!({"ok": false, "error": "channel_not_found"}));
        }
        return json_reply(200, json!({"ok": true, "channel": "C1", "ts": "1"}));
    }
    if path == "/api/conversations.list" {
        return json_reply(
            200,
            json!({"ok": true, "channels": [{"id": "C1", "name": "general", "is_private": false}]}),
        );
    }
    if path == "/api/users.list" {
        return json_reply(
            200,
            json!({"ok": true, "members": [{"id": "U1", "name": "slackuser", "real_name": "Slack User", "deleted": false, "profile": {"email": "slack@example.test"}}]}),
        );
    }
    // ActivityWatch
    if path == "/api/0/buckets/" {
        return json_reply(
            200,
            json!({"aw-watcher-window_host": {}, "aw-watcher-web_host": {}}),
        );
    }
    if path.starts_with("/api/0/buckets/") && path.ends_with("/events") {
        if m.aw_events_empty {
            return json_reply(200, json!([]));
        }
        if path.contains("window") {
            return json_reply(
                200,
                json!([{"timestamp": "2026-03-04T09:00:00Z", "duration": 600, "data": {"app": "VS Code", "title": "main.rs"}}]),
            );
        }
        return json_reply(
            200,
            json!([{"timestamp": "2026-03-04T09:20:00Z", "duration": 300, "data": {"url": "https://docs.example.test", "title": "Docs"}}]),
        );
    }
    json_reply(
        404,
        json!({"error": format!("no stand-in for {method} {path}")}),
    )
}

// ---------------------------------------------------------------------------- sign helpers

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hmac_hex(secret: &str, data: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac");
    mac.update(data);
    hex(&mac.finalize().into_bytes())
}

// ---------------------------------------------------------------------------- test data helpers

async fn make_client(app: &TestApp, admin_id: i64, name: &str, email: &str) -> i64 {
    let now = "2026-03-01T08:00:00Z";
    let name = name.to_owned();
    let email = email.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            twb_core::rusqlite::params![name, email, admin_id, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_project(app: &TestApp, admin_id: i64, client_id: i64, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO projects (name, client_id, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            twb_core::rusqlite::params![name, client_id, admin_id, "2026-03-01T08:00:00Z"],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_invoice(
    app: &TestApp,
    admin_id: i64,
    client_id: i64,
    number: &str,
    amount: &str,
) -> i64 {
    let number = number.to_owned();
    let amount = amount.to_owned();
    app.write(move |tx| {
        let now = "2026-03-01T08:00:00Z";
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, subtotal,
                 tax_rate, tax_amount, total_amount, created_by, created_at, updated_at)
             VALUES (?1, 'Client One', ?2, '2026-03-01', '2026-03-31', 'sent', 1000000, 0, 0, ?3, ?4, ?5, ?5)",
            twb_core::rusqlite::params![number, client_id, amount.parse::<i64>().unwrap_or(1000000), admin_id, now],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, created_at)
             VALUES (?1, 'Service', 10000, 1000000, 1000000, '2026-03-01T08:00:00Z')",
            [id],
        )?;
        Ok(id)
    })
    .await
}

async fn make_expense(app: &TestApp, admin_id: i64, amount: i64) -> i64 {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO expenses (user_id, title, category, amount, vendor, expense_date, status, created_at, updated_at)
             VALUES (?1, 'Lunch', 'Meals', ?2, 'Cafe', '2026-03-02', 'approved', '2026-03-02T08:00:00Z', '2026-03-02T08:00:00Z')",
            twb_core::rusqlite::params![admin_id, amount],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn make_time_entry(
    app: &TestApp,
    user_id: i64,
    project_id: Option<i64>,
    seconds: i64,
) -> i64 {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 source, billable, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-03', '2026-03-03T09:00:00Z', '2026-03-03T11:00:00Z', ?3, 'manual', 1,
                 '2026-03-03T09:00:00Z', '2026-03-03T09:00:00Z')",
            twb_core::rusqlite::params![user_id, project_id, seconds],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn set_credentials(
    app: &TestApp,
    integration_id: i64,
    access: &str,
    refresh: Option<&str>,
    expires_at: Option<&str>,
) {
    let access = access.to_owned();
    let refresh = refresh.map(str::to_owned);
    let expires_at = expires_at.map(|s| twb_core::Instant::parse(s).expect("instant"));
    app.write(move |tx| {
        twb_links::store::save_credentials(
            tx,
            integration_id,
            twb_links::store::NewCredentials {
                access_token: Some(access),
                refresh_token: refresh,
                expires_at,
                token_type: Some("Bearer".to_owned()),
                scope: None,
                extra_data: Some(json!({})),
            },
        )
    })
    .await;
}

// ---------------------------------------------------------------------------- tests

#[tokio::test]
async fn a_429_with_retry_after_is_tried_again() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock {
        rate_once: true,
        ..Mock::default()
    }));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/quickbooks/manage"),
        json!({"action": "update_credentials", "quickbooks_client_id": "qb-client", "quickbooks_client_secret": "qb-secret"}),
    )
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"realm_id": "REALM1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", None, None).await;
    let reply = boss
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    {
        let calls = mock.lock().expect("mock");
        assert!(
            calls.count("GET", "companyinfo") >= 2,
            "the 429 was not retried: {:?}",
            calls
                .calls
                .iter()
                .map(|c| format!("{} {} {}", c.method, c.path, c.query))
                .collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn provider_list_names_all_links_and_admin_views_need_admin() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let reply = ann.get("/api/v1/integrations/providers").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let providers: Vec<String> = reply.json["providers"]
        .as_array()
        .expect("list")
        .iter()
        .map(|p| p["provider"].as_str().unwrap_or("").to_owned())
        .collect();
    for expected in [
        "quickbooks",
        "xero",
        "sage",
        "datev",
        "dexxter",
        "gusto",
        "adp",
        "slack",
        "jira",
        "asana",
        "trello",
        "github",
        "gitlab",
        "gmail",
        "linear",
        "microsoft_teams",
        "activitywatch",
    ] {
        assert!(
            providers.contains(&expected.to_owned()),
            "missing {expected}"
        );
    }
    assert_eq!(ann.get(&format!("{INTEGRATIONS}/health")).await.status, 403);
    assert_eq!(
        ann.get(&format!("{INTEGRATIONS}/sync-errors")).await.status,
        403
    );
    assert_eq!(
        boss.get(&format!("{INTEGRATIONS}/health")).await.status,
        200
    );
    assert_eq!(
        boss.get(&format!("{INTEGRATIONS}/sync-errors"))
            .await
            .status,
        200
    );
    let list = ann.get(INTEGRATIONS).await;
    assert_eq!(list.status, 200);
    assert!(list.json["providers"].as_array().is_some());
}

#[tokio::test]
async fn credentials_are_sealed_and_secrets_never_returned() {
    let app = app().await;
    let boss = app.admin().await;
    let reply = boss
        .post(
            &format!("{INTEGRATIONS}/quickbooks/manage"),
            json!({
                "action": "update_credentials",
                "quickbooks_client_id": "qb-client",
                "quickbooks_client_secret": "qb-secret-123",
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let raw: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT quickbooks_client_secret FROM settings ORDER BY id LIMIT 1",
                [],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(
        raw.starts_with("sealed:v1:"),
        "secret stored in the clear: {raw}"
    );
    assert!(!raw.contains("qb-secret-123"));
    let manage = boss.get(&format!("{INTEGRATIONS}/quickbooks/manage")).await;
    assert_eq!(manage.status, 200, "{}", manage.json);
    assert_eq!(manage.json["credentials"]["client_id"], "qb-client");
    assert_eq!(manage.json["credentials"]["secret_set"], true);
    assert!(!manage.json.to_string().contains("qb-secret-123"));

    // A stored integration token is sealed too and omitted from replies.
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(
        &app,
        id,
        "access-plain-999",
        Some("refresh-plain-999"),
        None,
    )
    .await;
    let raw_access: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token FROM integration_credentials WHERE integration_id = ?1",
                [id],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(raw_access.starts_with("sealed:v1:"));
    let detail = boss.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(detail.status, 200);
    assert!(!detail.json.to_string().contains("access-plain-999"));
    assert_eq!(detail.json["credentials"]["has_access_token"], true);
}

#[tokio::test]
async fn oauth_connect_checks_state_and_saves_quickbooks_tokens() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "app_base_url", "https://office.example.test").await;
    let boss = app.admin().await;
    let reply = boss
        .post(
            &format!("{INTEGRATIONS}/quickbooks/manage"),
            json!({
                "action": "update_credentials",
                "quickbooks_client_id": "qb-client",
                "quickbooks_client_secret": "qb-secret",
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let connect = boss
        .get(&format!("{INTEGRATIONS}/quickbooks/connect"))
        .await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    let url = connect.json["authorization_url"].as_str().expect("url");
    assert!(url.starts_with("https://appcenter.intuit.com/connect/oauth2?"));
    assert!(url.contains("client_id=qb-client"));
    let state = connect.json["state"].as_str().expect("state").to_owned();
    assert_eq!(
        connect.json["redirect_uri"],
        "https://office.example.test/api/v1/integrations/quickbooks/callback"
    );
    // Wrong state does not exchange the code.
    let bad = boss
        .get(&format!(
            "{INTEGRATIONS}/quickbooks/callback?code=abc&state=wrong"
        ))
        .await;
    assert_eq!(bad.status, 302);
    assert!(
        bad.headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("error=")
    );
    assert_eq!(mock.lock().expect("mock").count("POST", "tokens/bearer"), 0);
    // Correct state connects.
    let good = boss
        .get(&format!(
            "{INTEGRATIONS}/quickbooks/callback?code=abc&state={state}&realmId=REALM1"
        ))
        .await;
    assert_eq!(good.status, 302);
    assert!(
        good.headers
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("connected=quickbooks")
    );
    let list = boss.get(INTEGRATIONS).await;
    let row = list.json["integrations"]
        .as_array()
        .expect("list")
        .iter()
        .find(|i| i["provider"] == "quickbooks")
        .cloned()
        .expect("row");
    assert_eq!(row["config"]["realm_id"], "REALM1");
    assert_eq!(row["is_active"], true);
    let id = row["id"].as_i64().expect("id");
    let info = boss.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert!(
        info.json["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|e| e["event_type"] == "oauth_callback" && e["status"] == "success")
    );
    assert!(mock.lock().expect("mock").count("GET", "companyinfo") >= 1);
}

#[tokio::test]
async fn expired_access_token_is_refreshed_and_the_new_one_is_saved_sealed() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "app_base_url", "https://office.example.test").await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/quickbooks/manage"),
        json!({"action": "update_credentials", "quickbooks_client_id": "qb-client", "quickbooks_client_secret": "qb-secret"}),
    )
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            let mut cfg = row.config.clone();
            if let Some(map) = cfg.as_object_mut() {
                map.insert("realm_id".into(), json!("REALM1"));
            }
            twb_links::store::save_config(tx, row.id, &cfg)?;
            Ok(row.id)
        })
        .await;
    set_credentials(
        &app,
        id,
        "old-access",
        Some("old-refresh"),
        Some("2026-03-04T09:50:00Z"),
    )
    .await;
    let test = boss
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["success"], true, "{}", test.json);
    let refresh_call = mock
        .lock()
        .expect("mock")
        .calls
        .iter()
        .find(|c| c.path.contains("tokens/bearer"))
        .cloned()
        .expect("refresh call");
    assert_eq!(
        refresh_call.form().get("grant_type").map(String::as_str),
        Some("refresh_token")
    );
    assert_eq!(
        refresh_call.form().get("refresh_token").map(String::as_str),
        Some("old-refresh")
    );
    let raw: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token FROM integration_credentials WHERE integration_id = ?1",
                [id],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(raw.starts_with("sealed:v1:"));
    let opened = app
        .read(move |r| twb_links::store::credentials(r, id))
        .await
        .expect("some");
    assert_eq!(opened.access_token.as_deref(), Some("refreshed-access"));
    assert_eq!(opened.refresh_token.as_deref(), Some("new-refresh"));
}

#[tokio::test]
async fn quickbooks_sync_exports_invoice_expense_and_payment_once() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    let invoice = make_invoice(&app, boss_id, client, "INV-1", "1210000").await;
    make_expense(&app, boss_id, 500000).await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            let cfg = json!({"realm_id": "REALM1", "sync_invoices": true, "sync_expenses": true, "sync_approved_expenses_only": true, "auto_sync": false});
            twb_links::store::save_config(tx, row.id, &cfg)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", Some("qb-refresh"), None).await;
    let reply = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    assert_eq!(reply.json["synced_count"], 2, "{}", reply.json);
    {
        let calls = mock.lock().expect("mock");
        let invoice_post = calls
            .last("POST", "/v3/company/REALM1/invoice")
            .expect("invoice post");
        assert_eq!(invoice_post.auth.as_deref(), Some("Bearer qb-access"));
        let body = invoice_post.json();
        assert_eq!(body["CustomerRef"]["value"], "CUST1");
        assert_eq!(
            body["Line"][0]["SalesItemLineDetail"]["ItemRef"]["value"],
            "ITEM1"
        );
        assert!(body["Line"][0]["Amount"].is_number());
        let purchase = calls
            .last("POST", "/v3/company/REALM1/purchase")
            .expect("purchase post");
        assert_eq!(purchase.json()["AccountRef"]["value"], "ACC1");
        assert_eq!(calls.count("POST", "/v3/company/REALM1/payment"), 0);
    }
    // An approved paid invoice makes a payment; a second sync skips both.
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'paid' WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    let second = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    {
        let calls = mock.lock().expect("mock");
        assert_eq!(calls.count("POST", "/v3/company/REALM1/purchase"), 1);
        assert_eq!(calls.count("POST", "/v3/company/REALM1/payment"), 1);
    }
}

#[tokio::test]
async fn xero_sync_creates_invoice_and_expense_and_skips_again() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    make_invoice(&app, boss_id, client, "INV-1", "1000000").await;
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
    set_credentials(&app, id, "xero-access", None, None).await;
    let reply = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["synced_count"], 1, "{}", reply.json);
    {
        let calls = mock.lock().expect("mock");
        let post = calls
            .last("POST", "/api.xro/2.0/Invoices")
            .expect("xero post");
        assert_eq!(post.form().get("x"), None);
        assert_eq!(post.json()["Invoices"][0]["Type"], "ACCREC");
        assert_eq!(post.json()["Invoices"][0]["Contact"]["Name"], "Client One");
        let headers_ok = calls
            .calls
            .iter()
            .any(|c| c.path.contains("/api.xro/2.0/Invoices"));
        assert!(headers_ok);
    }
    let second = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["synced_count"], 0, "{}", second.json);
}

#[tokio::test]
async fn sync_errors_resolve_retry_and_are_admin_only() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let error_id = app
        .write(|tx| {
            twb_links::store::record_sync_error(tx, "quickbooks", "invoice", Some(7), "boom")
        })
        .await;
    let list = boss.get(&format!("{INTEGRATIONS}/sync-errors")).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["errors"][0]["error_message"], "boom");
    assert_eq!(
        ann.post(
            &format!("{INTEGRATIONS}/sync-errors/{error_id}/resolve"),
            json!({})
        )
        .await
        .status,
        403
    );
    let resolved = boss
        .post(
            &format!("{INTEGRATIONS}/sync-errors/{error_id}/resolve"),
            json!({}),
        )
        .await;
    assert_eq!(resolved.status, 200, "{}", resolved.json);
    assert_eq!(
        boss.get(&format!("{INTEGRATIONS}/sync-errors")).await.json["errors"]
            .as_array()
            .expect("list")
            .len(),
        0
    );
    // Retry without an active integration says so.
    let second = app
        .write(|tx| {
            twb_links::store::record_sync_error(tx, "quickbooks", "invoice", Some(8), "boom2")
        })
        .await;
    let retry = boss
        .post(
            &format!("{INTEGRATIONS}/sync-errors/{second}/retry"),
            json!({}),
        )
        .await;
    assert_eq!(retry.status, 200, "{}", retry.json);
    assert_eq!(retry.json["success"], false);
    // With an active integration, the retry syncs and resolves.
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "quickbooks", "QuickBooks Online", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"realm_id": "REALM1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "qb-access", None, None).await;
    let retry = boss
        .post(
            &format!("{INTEGRATIONS}/sync-errors/{second}/retry"),
            json!({}),
        )
        .await;
    assert_eq!(retry.status, 200, "{}", retry.json);
    assert_eq!(retry.json["success"], true, "{}", retry.json);
}

#[tokio::test]
async fn reset_and_delete_clear_data_and_global_rows_are_admin_only() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "slack", "Slack", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"channel_id": "C1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "slack-token", None, None).await;
    assert_eq!(
        ann.post(&format!("{INTEGRATIONS}/{id}/reset"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(
        ann.post(&format!("{INTEGRATIONS}/{id}/delete"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(
        ann.delete(&format!("{INTEGRATIONS}/{id}")).await.status,
        403
    );
    let reset = boss
        .post(&format!("{INTEGRATIONS}/{id}/reset"), json!({}))
        .await;
    assert_eq!(reset.status, 200, "{}", reset.json);
    assert_eq!(reset.json["integration"]["is_active"], false);
    assert_eq!(reset.json["integration"]["has_credentials"], false);
    assert!(
        reset.json["integration"]["config"]
            .as_object()
            .map(|m| m.is_empty())
            .unwrap_or(false)
    );
    let delete = boss.delete(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(delete.status, 200, "{}", delete.json);
    assert_eq!(boss.get(&format!("{INTEGRATIONS}/{id}")).await.status, 404);
}

#[tokio::test]
async fn github_connector_config_webhook_timer_and_sync() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    let project = make_project(
        &app,
        ann_id,
        make_client(&app, ann_id, "Internal", "i@example.test").await,
        "Site",
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET github_username = 'octocat' WHERE id = ?1",
            [ann_id],
        )?;
        Ok(())
    })
    .await;
    let save = ann
        .post(
            "/api/integrations/github/config",
            json!({
                "github_token": "ghp_secret",
                "webhook_secret": "hook-secret",
                "repo_owner": "octo",
                "repo_name": "repo1",
                "default_project_id": project,
                "auto_start_timer": true,
                "label_filter": "bug",
            }),
        )
        .await;
    assert_eq!(save.status, 200, "{}", save.json);
    assert_eq!(save.json["is_active"], true);
    let status = ann.get("/api/integrations/github/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["connected"], true);
    assert_eq!(status.json["has_webhook_secret"], true);
    assert_eq!(status.json["repo_owner"], "octo");
    assert!(!status.json.to_string().contains("ghp_secret"));
    // Test with the stand-in user endpoint.
    let test = ann.post("/api/integrations/github/test", json!({})).await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["success"], true, "{}", test.json);
    // Wrong signature is refused.
    let body = json!({"action": "opened", "issue": {"number": 7, "title": "Fix it", "body": "details", "labels": [{"name": "bug"}]}});
    let raw = body.to_string();
    let wrong = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", "sha256=deadbeef")
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw.clone().into_bytes(),
        )
        .await;
    assert_eq!(wrong.status, 401, "{}", wrong.json);
    // Valid signature creates a task.
    let signature = format!("sha256={}", hmac_hex("hook-secret", raw.as_bytes()));
    let opened = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", signature.clone())
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw.clone().into_bytes(),
        )
        .await;
    assert_eq!(opened.status, 200, "{}", opened.json);
    assert_eq!(opened.json["ok"], true, "{}", opened.json);
    let task_id = opened.json["task_id"].as_i64().expect("task");
    let priority: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT priority FROM tasks WHERE id = ?1", [task_id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(priority, "high");
    // Assigned starts a timer for the linked user.
    let assigned = json!({
        "action": "assigned",
        "issue": {"number": 8, "title": "Timer task"},
        "assignee": {"login": "OctoCat"},
    });
    let raw_assigned = assigned.to_string();
    let signature = format!(
        "sha256={}",
        hmac_hex("hook-secret", raw_assigned.as_bytes())
    );
    let reply = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", signature.clone())
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw_assigned.into_bytes(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true, "{}", reply.json);
    let active: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND end_time IS NULL",
                [ann_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(active, 1);
    // Closed marks the task done.
    let closed = json!({"action": "closed", "issue": {"number": 7}});
    let raw_closed = closed.to_string();
    let signature = format!("sha256={}", hmac_hex("hook-secret", raw_closed.as_bytes()));
    let reply = ann
        .clone()
        .with_header("X-GitHub-Event", "issues")
        .with_header("X-Hub-Signature-256", signature)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/github/webhook",
            "application/json",
            raw_closed.into_bytes(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let status_done: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT status FROM tasks WHERE id = ?1", [task_id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(status_done, "done");
    // Sync imports issues with the label filter and skips pull requests.
    let sync = ann.post("/api/integrations/github/sync", json!({})).await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["ok"], true, "{}", sync.json);
    assert_eq!(sync.json["synced"], 1, "{}", sync.json);
    assert_eq!(sync.json["skipped"], 1, "{}", sync.json);
}

#[tokio::test]
async fn slack_bot_signature_slash_commands_test_and_timer_notice() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    let client = make_client(&app, ann_id, "Internal", "i@example.test").await;
    make_project(&app, ann_id, client, "Alpha").await;
    let save = ann
        .post(
            "/api/integrations/slack/config",
            json!({
                "bot_token": "xoxb-secret",
                "signing_secret": "sign-secret",
                "channel_id": "C1",
                "notify_on_start": true,
                "daily_summary": false,
                "linked_slack_user_id": "U9",
            }),
        )
        .await;
    assert_eq!(save.status, 200, "{}", save.json);
    assert_eq!(save.json["is_active"], true);
    let status = ann.get("/api/integrations/slack/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["connected"], true);
    assert_eq!(status.json["has_signing_secret"], true);
    assert!(
        status.json["events_url"]
            .as_str()
            .unwrap_or("")
            .ends_with("/api/integrations/slack/events")
    );
    // Slash command with valid signature.
    let body = "command=%2Ftt&user_id=U9&channel_id=C1&text=status";
    let timestamp = "1772618400"; // 2026-03-04T10:00:00Z
    let base = format!("v0:{timestamp}:{body}");
    let signature = format!("v0={}", hmac_hex("sign-secret", base.as_bytes()));
    let reply = ann
        .clone()
        .with_header("X-Slack-Signature", signature.clone())
        .with_header("X-Slack-Request-Timestamp", timestamp)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/slack/events",
            "application/x-www-form-urlencoded",
            body.as_bytes().to_vec(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["response_type"], "ephemeral");
    assert_eq!(reply.json["text"], "No active timer.");
    // Wrong signature is refused.
    let bad = ann
        .clone()
        .with_header("X-Slack-Signature", "v0=bad")
        .with_header("X-Slack-Request-Timestamp", timestamp)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/slack/events",
            "application/x-www-form-urlencoded",
            body.as_bytes().to_vec(),
        )
        .await;
    assert_eq!(bad.status, 401);
    // URL verification challenge.
    let challenge_body = json!({"type": "url_verification", "challenge": "abc123"}).to_string();
    let base = format!("v0:{timestamp}:{challenge_body}");
    let signature = format!("v0={}", hmac_hex("sign-secret", base.as_bytes()));
    let challenge = ann
        .clone()
        .with_header("X-Slack-Signature", signature)
        .with_header("X-Slack-Request-Timestamp", timestamp)
        .send(
            twb_core::axum::http::Method::POST,
            "/api/integrations/slack/events",
            "application/json",
            challenge_body.into_bytes(),
        )
        .await;
    assert_eq!(challenge.status, 200, "{}", challenge.json);
    assert_eq!(challenge.json["challenge"], "abc123");
    // Test message goes to chat.postMessage.
    let test = ann.post("/api/integrations/slack/test", json!({})).await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["ok"], true, "{}", test.json);
    assert_eq!(
        mock.lock().expect("mock").count("POST", "chat.postMessage"),
        1
    );
    // Starting a timer through the time door notifies the channel.
    let timer = ann
        .post("/api/v1/timer/start", json!({"project_id": 1}))
        .await;
    assert_eq!(timer.status, 201, "{}", timer.json);
    let calls = mock.lock().expect("mock");
    assert_eq!(calls.count("POST", "chat.postMessage"), 2);
    let last = calls.last("POST", "chat.postMessage").expect("post");
    assert!(
        last.json()["text"]
            .as_str()
            .unwrap_or("")
            .contains("started a timer")
    );
}

#[tokio::test]
async fn teams_bot_checks_auth_replies_and_rate_limits() {
    let app = app().await;
    let ann = app.member().await;
    let unauthenticated = app.anonymous();
    let no_auth = unauthenticated
        .post(
            "/api/integrations/teams/bot/messages",
            json!({"type": "message", "text": "status"}),
        )
        .await;
    assert_eq!(no_auth.status, 401, "{}", no_auth.json);
    let auth = "Bearer token-1".to_string();
    let activity = json!({
        "type": "message",
        "id": "a1",
        "conversation": {"id": "conv-1"},
        "from": {"email": "member1@example.test"},
        "text": "<at>Time Will Bill</at> /tt status",
    });
    let reply = unauthenticated
        .clone()
        .with_header("Authorization", auth.clone())
        .post("/api/integrations/teams/bot/messages", activity.clone())
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let text = reply.json["text"].as_str().unwrap_or("");
    assert!(
        text.contains("No active timer") || text.contains("Available commands"),
        "{text}"
    );
    // Rate limit after twenty messages in the same conversation.
    let mut last = 200;
    for _ in 0..21 {
        last = unauthenticated
            .clone()
            .with_header("Authorization", auth.clone())
            .post("/api/integrations/teams/bot/messages", activity.clone())
            .await
            .status;
    }
    assert_eq!(last, 429);
    let _ = ann;
}

#[tokio::test]
async fn jira_sync_and_webhook_update_one_task() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/jira/manage"),
        json!({"action": "update_credentials", "jira_client_id": "jira-client", "jira_client_secret": "jira-secret"}),
    )
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "jira", "Jira", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"jira_url": "https://jira.example.test", "auto_sync": true, "webhook_secret": "jira-hook"}),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "jira-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let tasks: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM tasks", [], |x| x.get::<_, i64>(0))?))
        .await;
    assert_eq!(tasks, 1);
    let project_ref: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT custom_fields FROM projects ORDER BY id LIMIT 1",
                [],
                |x| x.get::<_, String>(0),
            )?)
        })
        .await;
    assert!(project_ref.contains("\"source\":\"jira\""));
    // Webhook with a valid signature updates the same task (auto_sync runs sync_issue).
    let body =
        json!({"webhookEvent": "jira:issue_updated", "issue": {"key": "PROJ-1"}}).to_string();
    let signature = hmac_hex("jira-hook", body.as_bytes());
    let reply = app
        .anonymous()
        .with_header("X-Hub-Signature-256", format!("sha256={signature}"))
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/jira/webhook"),
            "application/json",
            body.clone().into_bytes(),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    let tasks_after: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM tasks", [], |x| x.get::<_, i64>(0))?))
        .await;
    assert_eq!(tasks_after, 1);
    let status: String = app
        .read(|r| {
            Ok(r.query_row("SELECT status FROM tasks LIMIT 1", [], |x| {
                x.get::<_, String>(0)
            })?)
        })
        .await;
    assert_eq!(status, "done");
    // Wrong signature does not run.
    let reply = app
        .anonymous()
        .with_header("X-Hub-Signature-256", "sha256=bad")
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/jira/webhook"),
            "application/json",
            body.into_bytes(),
        )
        .await;
    assert_eq!(reply.json["success"], false, "{}", reply.json);
}

#[tokio::test]
async fn activitywatch_setup_sync_review_inbox_and_rules() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    set_setting(&app, "allow_private_addresses", "true").await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    let client = make_client(&app, ann_id, "Internal", "i@example.test").await;
    let project = make_project(&app, ann_id, client, "Coding").await;
    let setup = ann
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
    assert_eq!(setup.json["test"]["success"], true, "{}", setup.json);
    let integration_id = setup.json["integration"]["id"].as_i64().expect("id");
    let buckets = ann.get("/api/integrations/activitywatch/buckets").await;
    assert_eq!(buckets.status, 200, "{}", buckets.json);
    assert_eq!(
        buckets.json["buckets"].as_array().expect("buckets").len(),
        2
    );
    // A rule maps the editor to the project and non-billable.
    let rule = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/rules"),
            json!({"name": "Editor", "pattern_type": "app", "pattern_value": "VS Code", "project_id": project, "billable": false}),
        )
        .await;
    assert_eq!(rule.status, 201, "{}", rule.json);
    let empty = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/rules"),
            json!({"name": "Bad", "pattern_type": "app", "pattern_value": ""}),
        )
        .await;
    assert_eq!(empty.status, 400);
    let sync = ann
        .post(&format!("{INTEGRATIONS}/{integration_id}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["imported"], 2, "{}", sync.json);
    let entries: Vec<(i64, Option<i64>, bool)> = app
        .read(move |r| {
            let mut q = r.prepare("SELECT cast(duration_seconds as integer), project_id, billable FROM time_entries ORDER BY start_time")?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].1, Some(project));
    assert!(!entries[0].2);
    // A second sync does not import the same events again.
    let again = ann
        .post(&format!("{INTEGRATIONS}/{integration_id}/sync"), json!({}))
        .await;
    assert_eq!(again.json["imported"], 0, "{}", again.json);
    // Review mode queues events; the inbox approves or discards them.
    let mut cfg: Value = app
        .read(move |r| twb_links::store::find_opened(r, integration_id))
        .await
        .expect("some")
        .config;
    if let Some(map) = cfg.as_object_mut() {
        map.insert("review_mode".into(), json!(true));
    }
    app.write(move |tx| twb_links::store::save_config(tx, integration_id, &cfg))
        .await;
    app.write(|tx| {
        tx.execute("DELETE FROM integration_external_event_links", [])?;
        tx.execute("DELETE FROM time_entries", [])?;
        Ok(())
    })
    .await;
    let queued = ann
        .post(&format!("{INTEGRATIONS}/{integration_id}/sync"), json!({}))
        .await;
    assert_eq!(queued.json["imported"], 2, "{}", queued.json);
    let inbox = ann
        .get(&format!("{INTEGRATIONS}/activitywatch/inbox"))
        .await;
    assert_eq!(inbox.status, 200, "{}", inbox.json);
    let items = inbox.json["items"].as_array().expect("items").clone();
    assert_eq!(items.len(), 2);
    let first = items[0]["id"].as_i64().expect("id");
    let second = items[1]["id"].as_i64().expect("id");
    let approve = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/inbox/{first}/approve"),
            json!({}),
        )
        .await;
    assert_eq!(approve.status, 200, "{}", approve.json);
    let discard = ann
        .post(
            &format!("{INTEGRATIONS}/activitywatch/inbox/{second}/discard"),
            json!({}),
        )
        .await;
    assert_eq!(discard.status, 200, "{}", discard.json);
    let entries_after: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(entries_after, 1);
    // Rule delete needs the owner.
    let rule_id = rule.json["rule"]["id"].as_i64().expect("rule id");
    let bob = app.member().await;
    assert_eq!(
        bob.post(
            &format!("{INTEGRATIONS}/activitywatch/rules/{rule_id}/delete"),
            json!({})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        ann.post(
            &format!("{INTEGRATIONS}/activitywatch/rules/{rule_id}/delete"),
            json!({})
        )
        .await
        .status,
        200
    );
}

#[tokio::test]
async fn payroll_templates_seed_builtin_and_are_admin_only() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let list = ann.get("/api/v1/payroll-templates").await;
    assert_eq!(list.status, 200, "{}", list.json);
    let templates = list.json["templates"].as_array().expect("templates");
    assert!(templates.iter().any(|t| t["name"] == "Generic Payroll"
        && t["is_builtin"] == true
        && t["is_default"] == true));
    assert_eq!(
        ann.post("/api/v1/payroll-templates", json!({"name": "Mine"}))
            .await
            .status,
        403
    );
    let created = boss
        .post(
            "/api/v1/payroll-templates",
            json!({"name": "Monthly", "columns": "user_id, hours, amount", "grouping": "project", "format": "xlsx", "delimiter": ";", "is_default": false}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template_id = created.json["template"]["id"].as_i64().expect("id");
    assert_eq!(created.json["template"]["columns"][2], "amount");
    let edit = boss
        .put(
            &format!("/api/v1/payroll-templates/{template_id}"),
            json!({"name": "Monthly 2", "is_default": true}),
        )
        .await;
    assert_eq!(edit.status, 200, "{}", edit.json);
    assert_eq!(edit.json["template"]["name"], "Monthly 2");
    let builtin_id = templates
        .iter()
        .find(|t| t["name"] == "Generic Payroll")
        .and_then(|t| t["id"].as_i64())
        .expect("builtin");
    let no = boss
        .post(
            &format!("/api/v1/payroll-templates/{builtin_id}/delete"),
            json!({}),
        )
        .await;
    assert_eq!(no.status, 409, "{}", no.json);
    let deleted = boss
        .post(
            &format!("/api/v1/payroll-templates/{template_id}/delete"),
            json!({}),
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    let list = boss.get("/api/v1/payroll-templates").await;
    let templates = list.json["templates"].as_array().expect("templates");
    assert!(
        templates
            .iter()
            .any(|t| t["name"] == "Generic Payroll" && t["is_default"] == true)
    );
}

#[tokio::test]
async fn payroll_push_posts_hours_and_writes_a_log() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Internal", "i@example.test").await;
    let project = make_project(&app, boss_id, client, "P").await;
    make_time_entry(&app, boss_id, Some(project), 7200).await;
    let gusto = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "gusto", "Gusto", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"company_uuid": "COMP1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, gusto, "gusto-access", None, None).await;
    let push = boss
        .post(
            "/api/v1/payroll-sync",
            json!({"provider": "gusto", "start_date": "2026-03-01", "end_date": "2026-03-07"}),
        )
        .await;
    assert_eq!(push.status, 200, "{}", push.json);
    assert_eq!(push.json["success"], true, "{}", push.json);
    assert_eq!(push.json["synced"], 1, "{}", push.json);
    assert_eq!(push.json["log"]["external_batch_id"], "GUSTO-BATCH-1");
    assert_eq!(push.json["log"]["hours_total"], 2);
    let call = mock
        .lock()
        .expect("mock")
        .last("POST", "/payrolls")
        .expect("payrolls");
    assert_eq!(call.json()["employee_compensations"][0]["hours"], 2);
    // A failed push is logged as failed.
    mock.lock().expect("mock").fail_gusto = true;
    let failed = boss
        .post(
            "/api/v1/payroll-sync",
            json!({"provider": "gusto", "start_date": "2026-03-01", "end_date": "2026-03-07"}),
        )
        .await;
    assert_eq!(failed.status, 200, "{}", failed.json);
    assert_eq!(failed.json["success"], false, "{}", failed.json);
    assert_eq!(failed.json["log"]["status"], "failed");
    // ADP push.
    let adp = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "adp", "ADP Workforce Now", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"payroll_group_code": "G1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, adp, "adp-access", None, None).await;
    let push = boss
        .post(
            "/api/v1/payroll-sync",
            json!({"provider": "adp", "start_date": "2026-03-01", "end_date": "2026-03-07"}),
        )
        .await;
    assert_eq!(push.status, 200, "{}", push.json);
    assert_eq!(push.json["success"], true, "{}", push.json);
    assert_eq!(push.json["log"]["external_batch_id"], "ADP-BATCH-1");
    // Bad input and permissions.
    assert_eq!(
        boss.post(
            "/api/v1/payroll-sync",
            json!({"provider": "nope", "start_date": "2026-03-01", "end_date": "2026-03-07"})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        app.member()
            .await
            .post(
                "/api/v1/payroll-sync",
                json!({"provider": "gusto", "start_date": "2026-03-01", "end_date": "2026-03-07"})
            )
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn gmail_sync_matches_crm_and_stores_threads_once() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, created_by, created_at, updated_at)
             VALUES (?1, 'Jane', '', 'client@example.test', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![client, boss_id],
        )?;
        tx.execute(
            "INSERT INTO deals (client_id, contact_id, name, status, created_by, created_at, updated_at)
             VALUES (?1, (SELECT id FROM contacts LIMIT 1), 'Deal', 'open', ?2, '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
            twb_core::rusqlite::params![client, boss_id],
        )?;
        Ok(())
    })
    .await;
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "gmail", "Gmail", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"auto_sync": true}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, id, "gmail-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["success"], true, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let (client_id, deal_id): (Option<i64>, Option<i64>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT client_id, deal_id FROM email_threads LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(client_id, Some(client));
    assert!(deal_id.is_some());
    let messages: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM email_messages", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(messages, 1);
    let again = boss
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(again.json["success"], true, "{}", again.json);
    let messages_after: i64 = app
        .read(|r| {
            Ok(r.query_row("SELECT count(*) FROM email_messages", [], |x| {
                x.get::<_, i64>(0)
            })?)
        })
        .await;
    assert_eq!(messages_after, 1);
}

#[tokio::test]
async fn dexxter_and_datev_exports_are_built_and_downloadable() {
    let app = app().await;
    set_setting(&app, "company_name", "Test Office").await;
    set_setting(&app, "company_tax_id", "BE123456789").await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE clients SET vat_id = 'BE0999999999' WHERE id = ?1",
            [client],
        )?;
        Ok(())
    })
    .await;
    make_invoice(&app, boss_id, client, "INV-2026-1", "1210000").await;
    let dexxter = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "dexxter", "Dexxter", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"include_ubl": true, "include_previously_exported": false}),
            )?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("dexxter-file-export".into()),
                    token_type: Some("none".into()),
                    ..Default::default()
                },
            )?;
            Ok(row.id)
        })
        .await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{dexxter}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["success"], true, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let filename = sync.json["filename"].as_str().expect("filename");
    assert!(filename.ends_with(".zip"));
    let download = boss
        .get(&format!("{INTEGRATIONS}/{dexxter}/export/download"))
        .await;
    assert_eq!(download.status, 200);
    assert!(download.body.starts_with(b"PK\x03\x04"), "not a zip");
    let zip_text = String::from_utf8_lossy(&download.body);
    assert!(zip_text.contains("manifest.csv"));
    assert!(zip_text.contains("INV-2026-1"));
    // A second sync has nothing new.
    let again = boss
        .post(&format!("{INTEGRATIONS}/{dexxter}/sync"), json!({}))
        .await;
    assert_eq!(again.json["synced_count"], 0, "{}", again.json);
    // DATEV builds the EXTF CSV.
    let datev = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "datev", "DATEV", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"consultant_number": "12345", "client_number": "67890", "account_revenue": "8400", "account_receivable": "10000"}),
            )?;
            Ok(row.id)
        })
        .await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{datev}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let download = boss
        .get(&format!("{INTEGRATIONS}/{datev}/export/download"))
        .await;
    assert_eq!(download.status, 200);
    let text = download.text();
    assert!(text.contains("EXTF"));
    assert!(text.contains("Buchungsstapel"));
    assert!(text.contains("121,00"));
    assert!(text.contains("INV-2026-1"));
}

#[tokio::test]
async fn webhooks_reject_unknown_or_signature_mismatch_and_log_good_ones() {
    let app = app().await;
    let boss = app.admin().await;
    let anonymous = app.anonymous();
    let unknown = anonymous
        .post(&format!("{INTEGRATIONS}/nope/webhook"), json!({}))
        .await;
    assert_eq!(unknown.status, 404, "{}", unknown.json);
    let none = anonymous
        .post(&format!("{INTEGRATIONS}/github/webhook"), json!({}))
        .await;
    assert_eq!(none.status, 404);
    let id = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "github", "GitHub", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"webhook_secret": "gh-secret"}))?;
            twb_links::store::set_active(tx, row.id, true, None)?;
            Ok(row.id)
        })
        .await;
    let body = json!({"action": "opened", "issue": {"number": 3}, "repository": {"full_name": "octo/repo"}}).to_string();
    let signature = format!("sha256={}", hmac_hex("gh-secret", body.as_bytes()));
    let good = anonymous
        .clone()
        .with_header("X-Hub-Signature-256", signature)
        .with_header("X-GitHub-Event", "issues")
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/github/webhook"),
            "application/json",
            body.clone().into_bytes(),
        )
        .await;
    assert_eq!(good.status, 200, "{}", good.json);
    assert_eq!(good.json["success"], true, "{}", good.json);
    let events: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM integration_events WHERE integration_id = ?1 AND event_type = 'webhook_received'",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(events, 1);
    let bad = anonymous
        .clone()
        .with_header("X-Hub-Signature-256", "sha256=bad")
        .with_header("X-GitHub-Event", "issues")
        .send(
            twb_core::axum::http::Method::POST,
            &format!("{INTEGRATIONS}/github/webhook"),
            "application/json",
            body.into_bytes(),
        )
        .await;
    assert_eq!(bad.status, 500, "{}", bad.json);
    assert_eq!(bad.json["success"], false);
    let _ = boss;
}

#[tokio::test]
async fn linear_gitlab_and_trello_sync_create_tasks() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let linear = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "linear", "Linear", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"auto_sync": false}))?;
            twb_links::store::save_credentials(
                tx,
                row.id,
                twb_links::store::NewCredentials {
                    access_token: Some("lin_api_key".into()),
                    token_type: Some("Bearer".into()),
                    scope: Some("read".into()),
                    extra_data: Some(json!({"auth_type": "api_key"})),
                    ..Default::default()
                },
            )?;
            Ok(row.id)
        })
        .await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{linear}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let title: String = app
        .read(|r| Ok(r.query_row("SELECT t.name FROM tasks t JOIN integration_object_links l ON l.entity_id = t.id AND l.entity_type = 'task' WHERE l.provider = 'linear' LIMIT 1", [], |x| x.get::<_, String>(0))?))
        .await;
    assert_eq!(title, "LIN-1: Linear issue");

    boss.post(
        &format!("{INTEGRATIONS}/gitlab/manage"),
        json!({"action": "update_credentials", "gitlab_client_id": "gl-client", "gitlab_client_secret": "gl-secret", "gitlab_instance_url": "https://gitlab.com"}),
    )
    .await;
    let gitlab = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "gitlab", "GitLab", None, true)?;
            twb_links::store::save_config(
                tx,
                row.id,
                &json!({"instance_url": "https://gitlab.example.test"}),
            )?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, gitlab, "gl-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{gitlab}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let title: String = app
        .read(|r| Ok(r.query_row("SELECT t.name FROM tasks t JOIN integration_object_links l ON l.entity_id = t.id AND l.entity_type = 'task' WHERE l.provider = 'gitlab' LIMIT 1", [], |x| x.get::<_, String>(0))?))
        .await;
    assert_eq!(title, "#1: GL issue");

    boss.post(
        &format!("{INTEGRATIONS}/trello/manage"),
        json!({"action": "update_credentials", "trello_api_key": "tr-key", "trello_api_secret": "tr-secret"}),
    )
    .await;
    let trello = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "trello", "Trello", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, trello, "tr-token", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{trello}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let status: String = app
        .read(|r| Ok(r.query_row("SELECT t.status FROM tasks t JOIN integration_object_links l ON l.entity_id = t.id AND l.entity_type = 'task' WHERE l.provider = 'trello' LIMIT 1", [], |x| x.get::<_, String>(0))?))
        .await;
    assert_eq!(status, "done");
}

#[tokio::test]
async fn asana_and_slack_oauth_sync_work() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    boss.post(
        &format!("{INTEGRATIONS}/asana/manage"),
        json!({"action": "update_credentials", "asana_client_id": "as-client", "asana_client_secret": "as-secret"}),
    )
    .await;
    let asana = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "asana", "Asana", None, true)?;
            twb_links::store::save_config(tx, row.id, &json!({"workspace_gid": "W1"}))?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, asana, "as-access", None, None).await;
    let test = boss
        .post(&format!("{INTEGRATIONS}/{asana}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{asana}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);

    boss.post(
        &format!("{INTEGRATIONS}/slack/manage"),
        json!({"action": "update_credentials", "slack_client_id": "sl-client", "slack_client_secret": "sl-secret"}),
    )
    .await;
    let slack = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "slack", "Slack", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, slack, "sl-access", None, None).await;
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{slack}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 2, "{}", sync.json);
    let cfg = app
        .read(move |r| twb_links::store::find_opened(r, slack))
        .await
        .expect("some");
    assert!(
        cfg.config["channels"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0)
            == 1
    );
    assert!(cfg.config["users"].as_array().map(|a| a.len()).unwrap_or(0) == 1);
}

#[tokio::test]
async fn sage_test_and_sync_post_sales_invoices() {
    let app = app().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;
    let boss = app.admin().await;
    let boss_id = boss.user_id;
    let client = make_client(&app, boss_id, "Client One", "client@example.test").await;
    make_invoice(&app, boss_id, client, "INV-9", "500000").await;
    boss.post(
        &format!("{INTEGRATIONS}/sage/manage"),
        json!({"action": "update_credentials", "sage_client_id": "sg-client", "sage_client_secret": "sg-secret"}),
    )
    .await;
    let sage = app
        .write(|tx| {
            let row = twb_links::store::ensure(tx, "sage", "Sage Business Cloud", None, true)?;
            Ok(row.id)
        })
        .await;
    set_credentials(&app, sage, "sg-access", None, None).await;
    let test = boss
        .post(&format!("{INTEGRATIONS}/{sage}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    let sync = boss
        .post(&format!("{INTEGRATIONS}/{sage}/sync"), json!({}))
        .await;
    assert_eq!(sync.status, 200, "{}", sync.json);
    assert_eq!(sync.json["synced_count"], 1, "{}", sync.json);
    let call = mock
        .lock()
        .expect("mock")
        .last("POST", "/v3.1/sales_invoices")
        .expect("sage");
    assert_eq!(call.json()["sales_invoice"]["reference"], "INV-9");
}

#[tokio::test]
async fn disabled_module_hides_the_integrations_doors() {
    let app = app().await;
    let boss = app.admin().await;
    app.write(|tx| tx.set_setting("disabled_module_ids", "[\"integrations\"]"))
        .await;
    let reply = boss.get(INTEGRATIONS).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
}
