//! The MCP server through the real doors: `POST /mcp` with an API key, and the stdin/stdout lines
//! of `twb mcp`. The clock is 2026-03-04 10:00 UTC (a Wednesday); the office is in UTC and uses EUR.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_mcp::backend::{Backend, Caller};
use twb_mcp::cli;

const USER_SCOPES: &[&str] = &[
    "read:users",
    "read:projects",
    "read:tasks",
    "read:time_entries",
    "write:time_entries",
    "read:time_approvals",
    "write:time_approvals",
];

const USER_READ_SCOPES: &[&str] = &[
    "read:users",
    "read:projects",
    "read:tasks",
    "read:time_entries",
    "read:time_approvals",
];

const ADMIN_READ_ONLY: &[&str] = &[
    "read:users",
    "read:projects",
    "read:tasks",
    "read:time_entries",
    "read:clients",
    "read:invoices",
    "read:quotes",
    "read:expenses",
    "read:reports",
    "read:time_approvals",
];

const ADMIN_PRESET: &[&str] = &[
    "read:users",
    "read:projects",
    "write:projects",
    "read:tasks",
    "write:tasks",
    "read:time_entries",
    "write:time_entries",
    "read:clients",
    "write:clients",
    "read:invoices",
    "write:invoices",
    "read:quotes",
    "write:quotes",
    "read:expenses",
    "write:expenses",
    "read:reports",
    "read:time_approvals",
    "write:time_approvals",
];

const ADMIN_ALL: &[&str] = &["admin:all"];

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_prices::area(),
        twb_clients::area(),
        twb_projects::area(),
        twb_tasks::area(),
        twb_time::area(),
        twb_expenses::area(),
        twb_budgets::area(),
        twb_bills::area(),
        twb_quotes::area(),
        twb_reports::area(),
        twb_apikeys::area(),
        twb_mcp::area(),
    ])
    .await;
    app.write(|tx| {
        tx.set_setting("api_token_rate_limit_per_minute", "100000")?;
        tx.set_setting("api_token_rate_limit_per_hour", "1000000")?;
        Ok(())
    })
    .await;
    // Delegated MCP access ships OFF by default; existing 61-tool tests exercise it when enabled.
    app.app
        .agent_access()
        .update_policy(twb_core::agent_access::AgentAccessPolicyPatch {
            delegated_agents_enabled: Some(true),
            rate_limit_per_minute: Some(600),
            ..Default::default()
        })
        .await
        .expect("enable delegated MCP for test app");
    app
}

async fn seed_client_project(app: &TestApp, admin_id: i64) {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, billable, created_at, updated_at)
             VALUES (1, 'Acme', 'active', 1, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, hourly_rate, billable, status, created_at, updated_at)
             VALUES (1, 'Web', 1, 1000000, 1, 'active', ?1, ?1),
                    (2, 'App', 1, NULL, 1, 'active', ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (1, 1, 'Design', 'todo', 'medium', ?1, ?2, ?2),
                    (2, 1, 'Test', 'todo', 'medium', ?1, ?2, ?2)",
            params![admin_id, now],
        )?;
        Ok(())
    })
    .await;
}

async fn seed_entry(app: &TestApp, user: i64, project: i64, day: &str, seconds: i64) -> i64 {
    let day = day.to_owned();
    app.write(move |tx| {
        let start = format!("{day}T08:00:00Z");
        let end = format!("{day}T18:00:00Z");
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
               duration_seconds, billable, notes, source, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 'work', 'manual', ?4, ?4)",
            params![user, project, day, start, end, seconds],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn list_tools(client: &Client) -> Vec<Value> {
    let reply = client
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    reply.json["result"]["tools"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn tool_names(tools: &[Value]) -> Vec<String> {
    tools
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect()
}

async fn call_tool(client: &Client, name: &str, arguments: Value) -> (bool, String) {
    let reply = client
        .post(
            "/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {"name": name, "arguments": arguments},
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let result = &reply.json["result"];
    let text = result["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    (result["isError"].as_bool().unwrap_or(false), text)
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("not JSON: {e}: {text}"))
}

#[tokio::test]
async fn the_mcp_endpoint_needs_a_bearer_key_with_the_resource_metadata() {
    let app = app().await;
    let _admin = app.admin().await;
    let reply = app
        .anonymous()
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
    assert_eq!(reply.status, 401);
    assert_eq!(reply.json["error"], "unauthorized");
    assert_eq!(reply.json["message"], "Bearer token required");
    let challenge = reply
        .headers
        .get("www-authenticate")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(challenge.contains("resource_metadata="), "{challenge}");
    assert!(
        challenge.contains("/.well-known/oauth-protected-resource"),
        "{challenge}"
    );
}

#[tokio::test]
async fn a_bad_token_is_refused() {
    let app = app().await;
    let _admin = app.admin().await;
    let client = app
        .anonymous()
        .with_header("authorization", "Bearer tt_not_a_real_key");
    let reply = client
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
    assert_eq!(reply.status, 401);
    assert_eq!(reply.json["message"], "Invalid or expired token");
    assert_eq!(
        reply
            .headers
            .get("www-authenticate")
            .and_then(|v| v.to_str().ok()),
        Some("Bearer")
    );
}

#[tokio::test]
async fn initialize_answers_with_the_protocol_version_and_instructions() {
    let app = app().await;
    let member = app.member().await;
    let key = app.api_key(&member, USER_SCOPES).await;
    let reply = key
        .post(
            "/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": {"name": "test", "version": "1.0"},
                },
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(reply.json["result"]["serverInfo"]["name"], "TimeTracker");
    assert!(reply.json["result"]["capabilities"]["tools"].is_object());
    assert!(
        reply.json["result"]["instructions"]
            .as_str()
            .unwrap_or("")
            .contains("TimeTracker MCP server")
    );
    // A version we do not know gives our newest one.
    let asked = key
        .post(
            "/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "initialize",
                "params": {"protocolVersion": "1999-01-01"},
            }),
        )
        .await;
    assert_eq!(asked.json["result"]["protocolVersion"], "2025-06-18");
}

#[tokio::test]
async fn a_notification_gets_202_and_no_body() {
    let app = app().await;
    let member = app.member().await;
    let key = app.api_key(&member, USER_SCOPES).await;
    let reply = key
        .post(
            "/mcp",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        )
        .await;
    assert_eq!(reply.status, 202);
    assert!(reply.body.is_empty());
}

#[tokio::test]
async fn an_unsupported_protocol_version_header_is_refused() {
    let app = app().await;
    let member = app.member().await;
    let key = app
        .api_key(&member, USER_SCOPES)
        .await
        .with_header("mcp-protocol-version", "1999-01-01");
    let reply = key
        .post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .await;
    assert_eq!(reply.status, 400);
    let ok = app
        .api_key(&member, USER_SCOPES)
        .await
        .with_header("mcp-protocol-version", "2025-06-18")
        .post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .await;
    assert_eq!(ok.status, 200);
    assert_eq!(ok.json["result"], json!({}));
}

#[tokio::test]
async fn a_foreign_origin_is_refused() {
    let app = app().await;
    let member = app.member().await;
    let evil = app
        .api_key(&member, USER_SCOPES)
        .await
        .with_header("origin", "https://evil.example");
    let reply = evil
        .post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .await;
    assert_eq!(reply.status, 403);
    let same = app
        .api_key(&member, USER_SCOPES)
        .await
        .with_header("origin", "http://localhost:8088");
    let reply = same
        .post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
}

#[tokio::test]
async fn a_user_key_gets_the_13_user_tools() {
    let app = app().await;
    let member = app.member().await;
    let key = app.api_key(&member, USER_SCOPES).await;
    let tools = list_tools(&key).await;
    assert_eq!(tools.len(), 13);
    let names = tool_names(&tools);
    assert!(names.contains(&"whoami".to_owned()));
    assert!(names.contains(&"log_time".to_owned()));
    assert!(!names.contains(&"list_clients".to_owned()));
    assert!(!names.contains(&"create_invoice".to_owned()));
}

#[tokio::test]
async fn a_key_without_write_scopes_gets_no_write_tools() {
    let app = app().await;
    let admin = app.admin().await;
    let key = app.api_key(&admin, ADMIN_READ_ONLY).await;
    let tools = list_tools(&key).await;
    let names = tool_names(&tools);
    // 6 user read tools + 24 admin read tools.
    assert_eq!(tools.len(), 30);
    assert!(names.contains(&"list_clients".to_owned()));
    assert!(names.contains(&"whoami".to_owned()));
    assert!(!names.contains(&"log_time".to_owned()));
    assert!(!names.contains(&"create_client".to_owned()));
    // A user key with read scopes only gets the 6 read tools of the personal set.
    let member = app.member().await;
    let user_key = app.api_key(&member, USER_READ_SCOPES).await;
    assert_eq!(list_tools(&user_key).await.len(), 6);
}

#[tokio::test]
async fn an_admin_key_with_admin_all_sees_all_61_tools() {
    let app = app().await;
    let admin = app.admin().await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let tools = list_tools(&key).await;
    assert_eq!(tools.len(), 61);
    let names = tool_names(&tools);
    for expected in [
        "whoami",
        "log_time",
        "list_users",
        "create_invoice",
        "update_invoice_items",
    ] {
        assert!(names.contains(&expected.to_owned()), "missing {expected}");
    }
    // The inputs are the names of the old MCP server.
    let log_time = tools.iter().find(|t| t["name"] == "log_time").unwrap();
    assert_eq!(log_time["inputSchema"]["type"], "object");
    assert!(log_time["inputSchema"]["properties"]["duration_seconds"].is_object());
    assert_eq!(log_time["annotations"]["destructiveHint"], false);
    assert_eq!(log_time["annotations"]["idempotentHint"], true);
    let create_client = tools.iter().find(|t| t["name"] == "create_client").unwrap();
    assert_eq!(create_client["inputSchema"]["required"], json!(["fields"]));
    assert_eq!(create_client["annotations"]["destructiveHint"], false);
    let whoami = tools.iter().find(|t| t["name"] == "whoami").unwrap();
    assert_eq!(whoami["annotations"]["readOnlyHint"], true);
}

#[tokio::test]
async fn an_admin_with_only_the_user_preset_gets_the_user_tools() {
    let app = app().await;
    let admin = app.admin().await;
    let key = app.api_key(&admin, USER_SCOPES).await;
    let tools = list_tools(&key).await;
    assert_eq!(tools.len(), 13);
    let reply = key
        .post(
            "/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {"name": "list_clients", "arguments": {}},
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let message = reply.json["error"]["message"].as_str().unwrap_or("");
    assert_eq!(message, "Unknown tool: list_clients", "{}", reply.json);
}

#[tokio::test]
async fn whoami_returns_the_person_of_the_key() {
    let app = app().await;
    let member = app.member().await;
    let username = member.username.clone();
    let key = app.api_key(&member, USER_SCOPES).await;
    let (is_error, text) = call_tool(&key, "whoami", json!({})).await;
    assert!(!is_error, "{text}");
    let value = parse(&text);
    assert_eq!(value["user"]["username"], username);
}

#[tokio::test]
async fn log_time_previews_then_writes_with_confirm_and_asks_for_approval() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    let key = app.api_key(&member, USER_SCOPES).await;

    let (is_error, text) = call_tool(
        &key,
        "log_time",
        json!({
            "project_id": 1,
            "date": "2026-03-04",
            "duration_seconds": 3600,
            "notes": "From the assistant",
        }),
    )
    .await;
    assert!(!is_error, "{text}");
    let preview = parse(&text);
    assert_eq!(preview["preview"], true);
    assert!(
        preview["hint"]
            .as_str()
            .unwrap_or("")
            .contains("confirm=true")
    );
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 0, "a preview must not write");

    let (is_error, text) = call_tool(
        &key,
        "log_time",
        json!({
            "project_id": 1,
            "date": "2026-03-04",
            "duration_seconds": 3600,
            "notes": "From the assistant",
            "confirm": true,
            "unconfirmed": true,
            "idempotency_key": "agent-key-1",
        }),
    )
    .await;
    assert!(!is_error, "{text}");
    let written = parse(&text);
    assert_eq!(written["idempotency_key"], "agent-key-1");
    assert_eq!(written["created"]["time_entry"]["source"], "agent");
    assert_eq!(written["created"]["time_entry"]["user_id"], member.user_id);
    assert!(
        written.get("approval").is_some() || written.get("approval_warning").is_some(),
        "{written}"
    );

    // The same idempotency key again does not make a second entry.
    let (is_error, text) = call_tool(
        &key,
        "log_time",
        json!({
            "project_id": 1,
            "date": "2026-03-04",
            "duration_seconds": 3600,
            "notes": "From the assistant",
            "confirm": true,
            "idempotency_key": "agent-key-1",
        }),
    )
    .await;
    assert!(!is_error, "{text}");
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 1, "the same idempotency key must not book twice");
}

#[tokio::test]
async fn log_time_batch_previews_and_writes_each_entry() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    let key = app.api_key(&member, USER_SCOPES).await;
    let entries = json!([
        {"project_id": 1, "date": "2026-03-04", "duration_seconds": 1800, "notes": "One"},
        {"project_id": 1, "date": "2026-03-04", "duration_seconds": 900, "notes": "Two"},
    ]);
    let (is_error, text) = call_tool(&key, "log_time_batch", json!({"entries": entries})).await;
    assert!(!is_error, "{text}");
    let preview = parse(&text);
    assert_eq!(preview["preview"], true);
    assert_eq!(preview["entries"].as_array().map(Vec::len), Some(2));

    let (is_error, text) = call_tool(
        &key,
        "log_time_batch",
        json!({"entries": entries, "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    let written = parse(&text);
    assert_eq!(written["results"].as_array().map(Vec::len), Some(2));
    let count: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE source = 'agent'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 2);
}

#[tokio::test]
async fn my_tools_refuse_to_change_another_persons_entry() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let bob = app.member().await;
    let entry_id = seed_entry(&app, bob.user_id, 1, "2026-03-04", 3600).await;

    // An admin key can see and change another person's entry through the API; the "my" tools
    // still refuse it.
    let admin_key = app.api_key(&admin, ADMIN_ALL).await;
    for tool in ["update_my_time_entry", "delete_my_time_entry"] {
        let args = if tool == "update_my_time_entry" {
            json!({"entry_id": entry_id, "fields": {"notes": "Mine now"}, "confirm": true})
        } else {
            json!({"entry_id": entry_id, "confirm": true})
        };
        let (is_error, text) = call_tool(&admin_key, tool, args).await;
        assert!(!is_error, "{tool}: {text}");
        let value = parse(&text);
        assert_eq!(value["error"], "not_your_entry", "{tool}: {value}");
    }

    // A member key follows the API: another person's entry is not found.
    let ann = app.member().await;
    let member_key = app.api_key(&ann, USER_SCOPES).await;
    let (is_error, text) = call_tool(
        &member_key,
        "delete_my_time_entry",
        json!({"entry_id": entry_id, "confirm": true}),
    )
    .await;
    assert!(is_error, "{text}");
    assert!(text.contains("failed (404)"), "{text}");

    let notes: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT notes FROM time_entries WHERE id = ?1",
                [entry_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(notes, "work");
}

#[tokio::test]
async fn timer_tools_preview_start_status_and_stop() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    let key = app.api_key(&member, USER_SCOPES).await;

    let (is_error, text) = call_tool(&key, "start_timer", json!({"project_id": 1})).await;
    assert!(!is_error, "{text}");
    assert_eq!(parse(&text)["preview"], true);

    let (is_error, text) = call_tool(
        &key,
        "start_timer",
        json!({"project_id": 1, "notes": "Design", "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    let started = parse(&text);
    assert_eq!(started["success"], true);

    let (is_error, text) = call_tool(&key, "timer_status", json!({})).await;
    assert!(!is_error, "{text}");
    assert!(parse(&text).is_object());

    let (is_error, text) = call_tool(&key, "stop_timer", json!({"confirm": true})).await;
    assert!(!is_error, "{text}");
    assert_eq!(parse(&text)["success"], true);
}

#[tokio::test]
async fn my_week_gives_hours_per_day_against_standard_hours() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    seed_entry(&app, member.user_id, 1, "2026-03-02", 7200).await; // Monday, 2 h
    seed_entry(&app, member.user_id, 1, "2026-03-04", 3600).await; // Wednesday, 1 h
    let key = app.api_key(&member, USER_SCOPES).await;
    let (is_error, text) = call_tool(&key, "my_week", json!({"week_start": "2026-03-02"})).await;
    assert!(!is_error, "{text}");
    let week = parse(&text);
    assert_eq!(week["week_start"], "2026-03-02");
    assert_eq!(week["week_end"], "2026-03-08");
    let days = week["days"].as_array().unwrap();
    assert_eq!(days.len(), 7);
    assert_eq!(days[0]["date"], "2026-03-02");
    assert_eq!(days[0]["hours"], 2);
    assert_eq!(days[0]["empty"], false);
    assert_eq!(days[1]["empty"], true);
    assert_eq!(days[2]["hours"], 1);
    assert_eq!(week["total_hours"], 3);
}

#[tokio::test]
async fn find_project_and_list_my_projects_bring_tasks_and_favorites_first() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO user_favorite_projects (user_id, project_id, created_at) VALUES (?1, 2, ?2)",
            (member.user_id, tx.now()),
        )?;
        // The member made the tasks: the tasks API shows a person their own tasks.
        tx.execute("UPDATE tasks SET created_by = ?1", [member.user_id])?;
        Ok(())
    })
    .await;
    let key = app.api_key(&member, USER_SCOPES).await;

    let (is_error, text) = call_tool(&key, "list_my_projects", json!({})).await;
    assert!(!is_error, "{text}");
    let listed = parse(&text);
    let projects = listed["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    // The favorite project "App" (id 2) comes first.
    assert_eq!(projects[0]["id"], 2);
    assert_eq!(listed["favorite_ids"], json!([2]));
    let web = projects.iter().find(|p| p["id"] == 1).unwrap();
    assert_eq!(web["tasks"].as_array().map(Vec::len), Some(2));

    let (is_error, text) = call_tool(
        &key,
        "find_project",
        json!({"query": "web", "task_query": "des"}),
    )
    .await;
    assert!(!is_error, "{text}");
    let found = parse(&text);
    let matches = found["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0]["project"]["name"], "Web");
    let tasks = matches[0]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["name"], "Design");
}

#[tokio::test]
async fn admin_creates_and_updates_a_client_after_confirm() {
    let app = app().await;
    let admin = app.admin().await;
    let key = app.api_key(&admin, ADMIN_ALL).await;

    let (is_error, text) =
        call_tool(&key, "create_client", json!({"fields": {"name": "Bolt"}})).await;
    assert!(!is_error, "{text}");
    assert_eq!(parse(&text)["preview"], true);
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM clients", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 0);

    let (is_error, text) = call_tool(
        &key,
        "create_client",
        json!({"fields": {"name": "Bolt"}, "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    let created = parse(&text);
    let client_id = created["client"]["id"].as_i64().unwrap();

    let (is_error, text) = call_tool(
        &key,
        "update_client",
        json!({"client_id": client_id, "fields": {"description": "Car maker"}, "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    assert_eq!(parse(&text)["client"]["description"], "Car maker");

    let (is_error, text) = call_tool(&key, "list_clients", json!({})).await;
    assert!(!is_error, "{text}");
    assert_eq!(parse(&text)["clients"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn admin_tools_keep_the_api_token_scopes() {
    let app = app().await;
    let admin = app.admin().await;
    // The admin OAuth preset has no admin:all scope: the API door of /api/v1/users refuses it.
    let preset = app.api_key(&admin, ADMIN_PRESET).await;
    assert_eq!(list_tools(&preset).await.len(), 61);
    let (is_error, text) = call_tool(&preset, "list_users", json!({})).await;
    assert!(is_error, "{text}");
    assert!(text.contains("failed (403)"), "{text}");
    // A key with admin:all may list the people.
    let full = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(&full, "list_users", json!({})).await;
    assert!(!is_error, "{text}");
    assert!(parse(&text)["users"].as_array().is_some());
}

#[tokio::test]
async fn delete_invoice_refuses_a_sent_invoice_and_cancels_a_draft() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (id, invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES (1, 'INV-1', 'Acme', 1, '2026-03-01', '2026-03-31', 'sent', ?1, ?2, ?2),
                    (2, 'INV-2', 'Acme', 1, '2026-03-01', '2026-03-31', 'draft', ?1, ?2, ?2)",
            params![admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let key = app.api_key(&admin, ADMIN_ALL).await;

    let (is_error, text) = call_tool(
        &key,
        "delete_invoice",
        json!({"invoice_id": 1, "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    let refused = parse(&text);
    assert_eq!(refused["error"], "refused");
    assert_eq!(refused["status"], "sent");

    let (is_error, text) = call_tool(&key, "delete_invoice", json!({"invoice_id": 2})).await;
    assert!(!is_error, "{text}");
    assert_eq!(parse(&text)["preview"], true);

    let (is_error, text) = call_tool(
        &key,
        "delete_invoice",
        json!({"invoice_id": 2, "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    let status: String = app
        .read(|r| Ok(r.query_row("SELECT status FROM invoices WHERE id = 2", [], |x| x.get(0))?))
        .await;
    assert_eq!(status, "cancelled");
}

#[tokio::test]
async fn list_invoice_time_entries_reads_the_line_time_entry_ids() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let entry_a = seed_entry(&app, admin.user_id, 1, "2026-03-02", 3600).await;
    let entry_b = seed_entry(&app, admin.user_id, 1, "2026-03-03", 3600).await;
    let admin_id = admin.user_id;
    let ids = format!("{entry_a},{entry_b}");
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (id, invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES (1, 'INV-1', 'Acme', 1, '2026-03-01', '2026-03-31', 'draft', ?1, ?2, ?2)",
            params![admin_id, now],
        )?;
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, time_entry_ids, created_at)
             VALUES (1, 'Work', 20000, 1000000, 2000000, ?1, ?2)",
            params![ids, now],
        )?;
        Ok(())
    })
    .await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) =
        call_tool(&key, "list_invoice_time_entries", json!({"invoice_id": 1})).await;
    assert!(!is_error, "{text}");
    let listed = parse(&text);
    assert_eq!(listed["time_entry_ids"], json!([entry_a, entry_b]));
    assert_eq!(listed["time_entries"].as_array().map(Vec::len), Some(2));
    assert_eq!(listed["errors"], json!([]));

    // The PDF path answer does not send anything.
    let (is_error, text) = call_tool(&key, "get_invoice_pdf_url", json!({"invoice_id": 1})).await;
    assert!(!is_error, "{text}");
    assert_eq!(parse(&text)["path"], "/api/v1/invoices/1/pdf");
}

#[tokio::test]
async fn report_missing_hours_lists_people_with_missing_time() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    let member_name = member.username.clone();
    seed_entry(&app, member.user_id, 1, "2026-03-04", 3600).await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(
        &key,
        "report_missing_hours",
        json!({"start_date": "2026-03-02", "end_date": "2026-03-06"}),
    )
    .await;
    assert!(!is_error, "{text}");
    let report = parse(&text);
    assert_eq!(report["weekdays"], 5);
    let rows = report["users"].as_array().unwrap();
    let row = rows
        .iter()
        .find(|r| r["username"] == member_name.as_str())
        .unwrap_or_else(|| panic!("no row for {member_name}: {report}"));
    assert_eq!(row["expected_hours"], 40);
    assert_eq!(row["logged_hours"], 1);
    assert_eq!(row["missing_hours"], 39);
}

#[tokio::test]
async fn report_summary_sums_the_hours_of_a_period() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    seed_entry(&app, member.user_id, 1, "2026-03-04", 3600).await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(
        &key,
        "report_summary",
        json!({"start_date": "2026-03-02", "end_date": "2026-03-06"}),
    )
    .await;
    assert!(!is_error, "{text}");
    let report = parse(&text);
    assert_eq!(report["summary"]["total_hours"], 1);
    assert_eq!(report["summary"]["total_entries"], 1);
    let projects = report["summary"]["by_project"].as_array().unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0]["project_id"], 1);
    assert_eq!(projects[0]["entries"], 1);
}

#[tokio::test]
async fn report_unbilled_uses_the_project_rate() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    seed_entry(&app, member.user_id, 1, "2026-03-02", 3600).await;
    seed_entry(&app, member.user_id, 1, "2026-03-03", 5400).await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(&key, "report_unbilled", json!({})).await;
    assert!(!is_error, "{text}");
    let report = parse(&text);
    let projects = report["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1);
    let row = &projects[0];
    assert_eq!(row["project_id"], 1);
    assert_eq!(row["entry_count"], 2);
    assert_eq!(row["hours"], 2.5);
    assert_eq!(row["hourly_rate"], 100);
    assert_eq!(row["amount"], 250);
    assert_eq!(report["total_amount"], 250);
    assert_eq!(report["currency"], "EUR");
}

#[tokio::test]
async fn report_expenses_requires_admin() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO expense_categories (id, name, created_at, updated_at) VALUES (1, 'Travel', ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO expenses (id, user_id, title, category, amount, currency_code, tax_amount, expense_date, status, created_at, updated_at)
             VALUES (1, ?1, 'Train', 'Travel', 100000, 'EUR', 0, '2026-03-03', 'pending', ?2, ?2)",
            params![admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(
        &key,
        "report_expenses",
        json!({"start_date": "2026-03-01", "end_date": "2026-03-31"}),
    )
    .await;
    assert!(!is_error, "{text}");
    let report = parse(&text);
    assert_eq!(report["count"], 1);
    assert_eq!(report["total_amount"], 10);
}

#[tokio::test]
async fn report_budget_gathers_estimates_alerts_and_health() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(&key, "report_budget", json!({"project_id": 1})).await;
    assert!(!is_error, "{text}");
    let report = parse(&text);
    assert!(report.get("estimates_vs_actuals").is_some(), "{report}");
    assert!(report.get("budget_alerts").is_some(), "{report}");
    assert!(
        report.get("health").is_some() || report.get("health_error").is_some(),
        "{report}"
    );
}

#[tokio::test]
async fn the_stdio_lines_answer_the_same_handshake_and_tools() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    let user_id = member.user_id;
    let (_, token) = app
        .write(move |tx| {
            twb_core::auth::create_api_token(
                tx,
                user_id,
                "stdio key",
                &[
                    "read:users",
                    "read:projects",
                    "read:tasks",
                    "read:time_entries",
                    "write:time_entries",
                ],
                None,
            )
        })
        .await;
    let backend = Backend {
        app: app.app.clone(),
        auth: format!("Bearer {token}"),
        caller: Caller {
            user_id: Some(member.user_id),
            is_admin: false,
            scopes: vec![
                "read:users".into(),
                "read:projects".into(),
                "read:tasks".into(),
                "read:time_entries".into(),
                "write:time_entries".into(),
            ],
        },
        http_mode: false,
        toolset_override: None,
        peer: None,
    };

    let init = cli::handle_line(
        &backend,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}})
            .to_string(),
    )
    .await
    .expect("initialize reply");
    let init = parse(&init);
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");

    // A notification has no reply line.
    let none = cli::handle_line(
        &backend,
        &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
    )
    .await;
    assert!(none.is_none());

    let listed = cli::handle_line(
        &backend,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string(),
    )
    .await
    .expect("tools/list reply");
    let listed = parse(&listed);
    assert_eq!(listed["result"]["tools"].as_array().map(Vec::len), Some(13));

    let called = cli::handle_line(
        &backend,
        &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "whoami", "arguments": {}}})
            .to_string(),
    )
    .await
    .expect("tools/call reply");
    let called = parse(&called);
    assert_eq!(called["result"]["isError"], false, "{called}");
    let who = parse(called["result"]["content"][0]["text"].as_str().unwrap());
    assert_eq!(who["user"]["username"], member.username);

    // A line that is not JSON is a parse error, not a crash.
    let bad = cli::handle_line(&backend, "not json")
        .await
        .expect("parse error reply");
    assert_eq!(parse(&bad)["error"]["code"], -32700);
}

#[tokio::test]
async fn the_tools_page_lists_the_61_tools_for_the_screen() {
    let app = app().await;
    let admin = app.admin().await;
    let info = admin.get("/api/v1/mcp/info").await;
    assert_eq!(info.status, 200, "{}", info.json);
    assert_eq!(info.json["endpoint"], "/mcp");
    assert_eq!(info.json["server_name"], "TimeTracker");

    let all = admin.get("/api/v1/mcp/tools?per_page=100").await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert_eq!(all.json["total"], 61);
    assert_eq!(all.json["items"].as_array().map(Vec::len), Some(61));

    let searched = admin.get("/api/v1/mcp/tools?q=log_time&per_page=100").await;
    let names: Vec<&str> = searched.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"log_time"), "{names:?}");
    assert!(names.contains(&"log_time_batch"), "{names:?}");

    let member = app.member().await;
    let refused = member.get("/api/v1/mcp/info").await;
    assert_eq!(refused.status, 403);
}

#[tokio::test]
async fn log_time_for_user_requires_a_user_id() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    seed_client_project(&app, admin_id).await;
    let member = app.member().await;
    let member_id = member.user_id;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(
        &key,
        "log_time_for_user",
        json!({"project_id": 1, "date": "2026-03-04", "duration_seconds": 3600, "confirm": true}),
    )
    .await;
    assert!(is_error, "{text}");
    assert!(text.contains("user_id is required"), "{text}");
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 0);
    // With a user_id the entry is booked for that person.
    let (is_error, text) = call_tool(
        &key,
        "log_time_for_user",
        json!({"user_id": member_id, "project_id": 1, "date": "2026-03-04", "duration_seconds": 3600, "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    let owner: Option<i64> = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT user_id FROM time_entries ORDER BY id DESC LIMIT 1",
                [],
                |x| x.get(0),
            )
            .ok())
        })
        .await;
    assert_eq!(owner, Some(member_id));
}

#[tokio::test]
async fn bulk_task_update_reprices_the_entry() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    seed_client_project(&app, admin_id).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "UPDATE tasks SET hourly_rate = ?1 WHERE id = 1",
            [twb_core::Dec4::parse("150").unwrap()],
        )?;
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, billable_rate, paid, created_at, updated_at)
             VALUES (?1, 1, '2026-03-03', '2026-03-03T09:00:00Z', '2026-03-03T10:00:00Z', 3600, 1, ?2, 0, ?3, ?3)",
            params![admin_id, twb_core::Dec4::parse("100").unwrap(), now],
        )?;
        Ok(())
    })
    .await;
    let entry_id: i64 = app
        .read(|r| Ok(r.query_row("SELECT id FROM time_entries LIMIT 1", [], |x| x.get(0))?))
        .await;
    let key = app.api_key(&admin, ADMIN_ALL).await;
    let (is_error, text) = call_tool(
        &key,
        "bulk_update_time_entries",
        json!({"entry_ids": [entry_id], "task_id": 1, "confirm": true}),
    )
    .await;
    assert!(!is_error, "{text}");
    let (task_id, rate): (Option<i64>, Option<twb_core::Dec4>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT task_id, billable_rate FROM time_entries WHERE id = ?1",
                [entry_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(task_id, Some(1));
    assert_eq!(rate, Some(twb_core::Dec4::parse("150").unwrap()));
}

#[tokio::test]
async fn my_week_groups_by_local_work_date() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    let member_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET timezone = 'America/New_York' WHERE id = ?1",
            [member_id],
        )?;
        // Monday 19:00 in New York is Tuesday 00:00 UTC; work_date is Monday.
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, notes, source, created_at, updated_at)
             VALUES (?1, 1, '2026-03-02', '2026-03-03T00:00:00Z', '2026-03-03T01:00:00Z', 3600, 1,
                 'late Monday', 'manual', '2026-03-03T00:00:00Z', '2026-03-03T00:00:00Z')",
            [member_id],
        )?;
        Ok(())
    })
    .await;
    let key = app.api_key(&member, USER_SCOPES).await;
    let (is_error, text) = call_tool(&key, "my_week", json!({"week_start": "2026-03-02"})).await;
    assert!(!is_error, "{text}");
    let week = parse(&text);
    assert_eq!(week["days"][0]["date"], "2026-03-02");
    assert_eq!(week["days"][0]["hours"], 1);
    assert_eq!(week["days"][1]["hours"], 0);
}

#[tokio::test]
async fn my_week_pages_through_all_entries() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let member = app.member().await;
    let member_id = member.user_id;
    app.write(move |tx| {
        for i in 0..105 {
            let h = 8 + (i % 10);
            let day = format!("2026-03-0{}", 2 + (i % 5));
            let start = format!("{day}T{h:02}:00:00Z");
            let end = format!("{day}T{h:02}:30:00Z");
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                     billable, notes, source, created_at, updated_at)
                 VALUES (?1, 1, ?2, ?3, ?4, 3600, 1, 'many', 'manual', ?3, ?3)",
                params![member_id, &day, &start, &end],
            )?;
        }
        Ok(())
    })
    .await;
    let key = app.api_key(&member, USER_SCOPES).await;
    let (is_error, text) = call_tool(&key, "my_week", json!({"week_start": "2026-03-02"})).await;
    assert!(!is_error, "{text}");
    let week = parse(&text);
    assert_eq!(week["total_hours"], 105);
}

#[tokio::test]
async fn an_empty_idempotency_key_gets_a_real_key() {
    let app = app().await;
    let admin = app.admin().await;
    seed_client_project(&app, admin.user_id).await;
    let key = app.api_key(&admin, USER_SCOPES).await;
    let (is_error, text) = call_tool(
        &key,
        "log_time",
        json!({"project_id": 1, "date": "2026-03-04", "duration_seconds": 3600, "confirm": true, "idempotency_key": ""}),
    )
    .await;
    assert!(!is_error, "{text}");
    let reply = parse(&text);
    let created_key = reply["idempotency_key"].as_str().unwrap_or("").to_owned();
    assert!(!created_key.is_empty(), "{reply}");
    // A retry with the returned key does not make a second entry.
    let (is_error, _) = call_tool(
        &key,
        "log_time",
        json!({"project_id": 1, "date": "2026-03-04", "duration_seconds": 3600, "confirm": true, "idempotency_key": created_key}),
    )
    .await;
    assert!(!is_error);
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 1);
}

#[tokio::test]
async fn the_mcp_http_door_keeps_the_caller_address_for_inner_calls() {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use tower::ServiceExt;
    use twb_core::axum::body::{Body, to_bytes};
    use twb_core::axum::extract::ConnectInfo;
    use twb_core::axum::http::{Method, Request};

    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (key_id, token) = app
        .write(move |tx| {
            twb_core::auth::create_api_token(tx, admin_id, "office key", ADMIN_ALL, None)
        })
        .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE api_tokens SET ip_whitelist = ?1 WHERE id = ?2",
            params!["203.0.113.5", key_id],
        )?;
        Ok(())
    })
    .await;
    let message = json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {"name": "whoami", "arguments": {}}
    });
    let request = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header("host", "localhost")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .extension(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5)),
            4000,
        )))
        .body(Body::from(message.to_string()))
        .unwrap();
    let response = app.app.router().oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let reply: Value = serde_json::from_slice(&bytes).unwrap();
    let result = &reply["result"];
    assert_ne!(result["isError"], json!(true), "{reply}");
    let text = result["content"][0]["text"].as_str().unwrap_or("");
    assert!(!text.contains("401"), "{reply}");
    let me = parse(text);
    assert_eq!(me["user"]["username"], admin.username.as_str());
}
