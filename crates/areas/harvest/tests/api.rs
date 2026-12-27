use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use twb_core::axum::Router;
use twb_core::axum::extract::{Path, Query, State};
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::IntoResponse;
use twb_core::axum::routing::get;
use twb_core::rusqlite::params;
use twb_core::testing::{Client, TestApp};

const TOKEN: &str = "made-up-token-123";
const ACCOUNT: &str = "acct-demo-001";

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/harvest_move")
}

fn fixture(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(fixture_dir().join(format!("{name}.json"))).unwrap())
        .unwrap()
}

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_expenses::area(),
        twb_prices::area(),
        twb_harvest::area(),
    ])
    .await
}

#[derive(Clone)]
struct Stand {
    rate_limit_once: Arc<Mutex<bool>>,
    paginate: Arc<Mutex<bool>>,
    fail_invoice_key: Arc<Mutex<Option<String>>>,
    fail_receipt: Arc<Mutex<bool>>,
    server_error_once: Arc<Mutex<bool>>,
    foreign_next: Arc<Mutex<bool>>,
    no_receipt: Arc<Mutex<bool>>,
}

impl Stand {
    fn new() -> Stand {
        Stand {
            rate_limit_once: Arc::new(Mutex::new(false)),
            paginate: Arc::new(Mutex::new(false)),
            fail_invoice_key: Arc::new(Mutex::new(None)),
            fail_receipt: Arc::new(Mutex::new(false)),
            server_error_once: Arc::new(Mutex::new(false)),
            foreign_next: Arc::new(Mutex::new(false)),
            no_receipt: Arc::new(Mutex::new(false)),
        }
    }
}

fn check_headers(headers: &HeaderMap) -> Option<StatusCode> {
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth != format!("Bearer {TOKEN}") {
        return Some(StatusCode::UNAUTHORIZED);
    }
    let account = headers
        .get("harvest-account-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if account != ACCOUNT {
        return Some(StatusCode::FORBIDDEN);
    }
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if ua != "time-will-bill-move-in" {
        return Some(StatusCode::BAD_REQUEST);
    }
    None
}

fn list(key: &str, rows: Vec<Value>) -> Value {
    json!({key: rows, "links": {"next": null}})
}

fn resource_rows(name: &str) -> Vec<Value> {
    match name {
        "users" => fixture("users").as_array().cloned().unwrap_or_default(),
        "clients" => fixture("clients").as_array().cloned().unwrap_or_default(),
        "contacts" => fixture("contacts").as_array().cloned().unwrap_or_default(),
        "projects" => fixture("projects").as_array().cloned().unwrap_or_default(),
        "user_assignments" => fixture("user_assignments")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        "task_assignments" => fixture("task_assignments")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        "tasks" => fixture("tasks").as_array().cloned().unwrap_or_default(),
        "roles" => fixture("roles").as_array().cloned().unwrap_or_default(),
        "time_entries" => fixture("time_entries")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        "expense_categories" => fixture("expense_categories")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        "expenses" => {
            let mut rows = fixture("expenses").as_array().cloned().unwrap_or_default();
            for row in &mut rows {
                if row["id"] == 1101 {
                    row["receipt"] = json!({
                        "url": "https://files.harvestapp.com/receipts/r1.png",
                        "file_name": "r1.png"
                    });
                }
            }
            rows
        }
        "invoices" => fixture("invoices").as_array().cloned().unwrap_or_default(),
        "invoice_payments" => fixture("invoice_payments")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        "estimates" => fixture("estimates").as_array().cloned().unwrap_or_default(),
        "pto_types" => fixture("pto_types").as_array().cloned().unwrap_or_default(),
        "pto_balances" => fixture("pto_balances")
            .as_array()
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

async fn api_resource(
    State(stand): State<Stand>,
    Path(path): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if let Some(status) = check_headers(&headers) {
        return (status, "refused").into_response();
    }
    {
        let mut once = stand.rate_limit_once.lock().unwrap();
        if *once {
            *once = false;
            return (
                StatusCode::TOO_MANY_REQUESTS,
                [(twb_core::axum::http::header::RETRY_AFTER, "0")],
                "slow down",
            )
                .into_response();
        }
    }
    {
        let mut once = stand.server_error_once.lock().unwrap();
        if *once {
            *once = false;
            return (StatusCode::INTERNAL_SERVER_ERROR, "busy").into_response();
        }
    }
    if let Some(per_page) = query.get("per_page")
        && per_page != "2000"
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid per_page parameter",
        )
            .into_response();
    }
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    // /v2/<resource>... or /users/{id}/billable_rates or /invoices/{id}/payments
    let (list_key, rows): (&str, Vec<Value>) = match parts.as_slice() {
        ["users", "me"] => {
            return twb_core::axum::Json(json!({"id": 1, "access_roles": ["administrator"]}))
                .into_response();
        }
        ["company"] => {
            let mut company = fixture("company");
            company["base_uri"] = json!("https://example.harvestapp.com");
            return twb_core::axum::Json(company).into_response();
        }
        ["users", id, "billable_rates"] => (
            "billable_rates",
            fixture("billable_rates")
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r["_user_id"].as_i64() == id.parse::<i64>().ok())
                .collect(),
        ),
        ["users", id, "cost_rates"] => (
            "cost_rates",
            fixture("cost_rates")
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r["_user_id"].as_i64() == id.parse::<i64>().ok())
                .collect(),
        ),
        ["invoices", id, "payments"] => (
            "invoice_payments",
            fixture("invoice_payments")
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r["_invoice_id"].as_i64() == id.parse::<i64>().ok())
                .collect(),
        ),
        ["pto", "types"] => ("pto_types", resource_rows("pto_types")),
        ["pto", "balances"] => ("pto_balances", resource_rows("pto_balances")),
        [name] => {
            let mut rows = resource_rows(name);
            if *name == "expenses" && *stand.no_receipt.lock().unwrap() {
                for row in &mut rows {
                    row["receipt"] = Value::Null;
                }
            }
            if *name == "clients" && *stand.paginate.lock().unwrap() && rows.len() > 1 {
                if query.get("page").map(String::as_str) == Some("2") {
                    return twb_core::axum::Json(list("clients", rows.split_off(1)))
                        .into_response();
                }
                let first = rows.drain(..1).collect::<Vec<_>>();
                let next = if *stand.foreign_next.lock().unwrap() {
                    "https://elsewhere.example.test/v2/clients?page=2&per_page=2000"
                } else {
                    "https://api.harvestapp.com/v2/clients?page=2&per_page=2000"
                };
                return twb_core::axum::Json(json!({
                    "clients": first,
                    "links": {"next": next}
                }))
                .into_response();
            }
            let key = match *name {
                "user_assignments" | "task_assignments" | "time_entries" | "expense_categories"
                | "expenses" | "invoices" | "estimates" | "pto_types" | "pto_balances" => *name,
                other => other,
            };
            (key, rows)
        }
        _ => return (StatusCode::NOT_FOUND, format!("not found: {:?}", parts)).into_response(),
    };
    twb_core::axum::Json(list(list_key, rows)).into_response()
}

async fn pdf(State(stand): State<Stand>, Path(file): Path<String>) -> impl IntoResponse {
    let key = file.strip_suffix(".pdf").unwrap_or(&file).to_owned();
    let fail = stand.fail_invoice_key.lock().unwrap().clone();
    if fail.as_deref() == Some(key.as_str()) {
        return (StatusCode::NOT_FOUND, "missing").into_response();
    }
    (
        StatusCode::OK,
        [(
            twb_core::axum::http::header::CONTENT_TYPE,
            "application/pdf",
        )],
        b"%PDF-1.4 made-up invoice".to_vec(),
    )
        .into_response()
}

async fn receipt(State(stand): State<Stand>) -> impl IntoResponse {
    if *stand.fail_receipt.lock().unwrap() {
        return (StatusCode::NOT_FOUND, "missing").into_response();
    }
    let png = b"\x89PNG\r\n\x1a\nmade-up-receipt".to_vec();
    (
        StatusCode::OK,
        [(twb_core::axum::http::header::CONTENT_TYPE, "image/png")],
        png,
    )
        .into_response()
}

fn stand_router(stand: Stand) -> Router {
    Router::new()
        .route("/v2/{*path}", get(api_resource))
        .route("/client/invoices/{file}", get(pdf))
        .route("/receipts/r1.png", get(receipt))
        .fallback(|req: twb_core::axum::extract::Request| async move {
            (
                StatusCode::IM_A_TEAPOT,
                format!("fallback {}", req.uri().path()),
            )
        })
        .with_state(stand)
}

async fn wait_job(admin: &Client) -> Value {
    for _ in 0..400 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let reply = admin.get("/api/v1/harvest-move-in/status").await;
        assert_eq!(reply.status, 200, "{}", reply.json);
        if reply.json["status"] != "running" {
            return reply.json;
        }
    }
    panic!("the job did not finish");
}

#[tokio::test]
async fn a_non_admin_cannot_use_the_move_in_doors() {
    let app = app().await;
    let member = app.member().await;
    let anon = app.anonymous();
    assert_eq!(
        member.get("/api/v1/harvest-move-in/status").await.status,
        403
    );
    assert_eq!(member.get("/api/harvest-move-in/status").await.status, 403);
    assert_eq!(
        member
            .post(
                "/api/v1/harvest-move-in/fetch",
                json!({"account_id": ACCOUNT, "token": TOKEN})
            )
            .await
            .status,
        403
    );
    assert_eq!(
        member
            .post("/api/v1/harvest-move-in/check", json!({}))
            .await
            .status,
        403
    );
    assert_eq!(
        member
            .post("/api/v1/harvest-move-in/load", json!({}))
            .await
            .status,
        403
    );
    assert_eq!(anon.get("/api/v1/harvest-move-in/status").await.status, 401);
    let old = member.post("/api/import/harvest", json!({})).await;
    assert_eq!(old.status, 410);
    assert!(
        old.json["error"]
            .as_str()
            .unwrap()
            .contains("Move in from Harvest")
    );
}

#[tokio::test]
async fn wrong_input_and_order_are_refused_with_plain_text() {
    let app = app().await;
    let admin = app.admin().await;
    let reply = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": "", "token": ""}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["ok"], false);
    assert_eq!(reply.json["started"], false);
    assert_eq!(reply.json["error"], "Enter the Account ID and token.");
    let check = admin.post("/api/v1/harvest-move-in/check", json!({})).await;
    assert_eq!(check.status, 400);
    assert_eq!(check.json["error"], "Copy your Harvest data first.");
    let load = admin.post("/api/v1/harvest-move-in/load", json!({})).await;
    assert_eq!(load.status, 400);
    assert_eq!(load.json["error"], "Run Check first. Nothing was saved.");
    let retry = admin
        .post("/api/v1/harvest-move-in/retry-files", json!({}))
        .await;
    assert_eq!(retry.status, 400);
    assert_eq!(retry.json["error"], "Copy your Harvest data first.");
}

#[tokio::test]
async fn fetch_check_load_and_zip_work_against_a_stand_in_harvest() {
    let app = app().await;
    let admin = app.admin().await;
    let stand = Stand::new();
    *stand.rate_limit_once.lock().unwrap() = true;
    *stand.paginate.lock().unwrap() = true;
    app.stand_in(stand_router(stand)).await;

    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["started"], true);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok", "{}", status);
    assert_eq!(status["copy_ready"], true);
    assert_eq!(status["can_check"], true);
    assert_eq!(status["can_load"], false);
    assert_eq!(status["has_bill_pdfs"], true);
    assert_eq!(status["missing_files"], Value::Null);
    assert!(status["export_id"].as_str().unwrap().starts_with("export-"));

    // The old API status address gives the same reply.
    let old_status = admin.get("/api/harvest-move-in/status").await;
    assert_eq!(old_status.status, 200);
    assert_eq!(old_status.json["status"], "ok");

    let check = admin.post("/api/v1/harvest-move-in/check", json!({})).await;
    assert_eq!(check.status, 200, "{}", check.json);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok", "{}", status);
    assert_eq!(status["check_ok"], true);
    assert_eq!(status["can_load"], true);
    assert_eq!(status["load_ok"], false);
    let view = &status["check_report"];
    assert_eq!(view["ok"], true);
    assert_eq!(view["saved"], false);
    assert_eq!(
        view["created_rows"],
        json!([
            {"kind": "users", "count": 3},
            {"kind": "clients", "count": 2},
            {"kind": "contacts", "count": 2},
            {"kind": "projects", "count": 4},
            {"kind": "tasks", "count": 4},
            {"kind": "rates", "count": 3},
            {"kind": "time_entries", "count": 9},
            {"kind": "expense_categories", "count": 1},
            {"kind": "expenses", "count": 1},
            {"kind": "invoices", "count": 3},
            {"kind": "payments", "count": 1},
            {"kind": "fees", "count": 1}
        ])
    );
    assert_eq!(view["invoice_rows_harvest"], view["invoice_rows_here"]);
    assert_eq!(view["invoice_rows_harvest"].as_array().unwrap().len(), 2);
    let row = &view["invoice_rows_harvest"][0];
    assert!(
        row.get("harvest_paid").is_some(),
        "the money column is harvest_paid: {row}"
    );
    assert!(
        row.get("paid").is_none(),
        "a generic key named paid collides with the yes/no paid field of time entries: {row}"
    );
    assert_eq!(view["amount_rows"][0]["year"], "2024");

    let load = admin.post("/api/v1/harvest-move-in/load", json!({})).await;
    assert_eq!(load.status, 200, "{}", load.json);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok", "{}", status);
    assert_eq!(status["load_ok"], true);
    assert_eq!(status["done"], true);
    assert_eq!(status["saved"], true);
    assert_eq!(status["can_check"], false);
    assert_eq!(status["can_load"], false);
    let view = &status["done_report"];
    assert_eq!(view["ok"], true);
    assert_eq!(view["saved"], true);
    assert_eq!(view["receipts_copied"], 1);
    assert_eq!(view["receipts_missing"], 0);

    // The ZIP has the three invoice PDFs.
    let zip = admin.get("/api/v1/harvest-move-in/bill-pdfs.zip").await;
    assert_eq!(zip.status, 200);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip.body)).expect("zip");
    assert_eq!(archive.len(), 3);
    let mut names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().to_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["901.pdf", "902.pdf", "903.pdf"]);

    // A second copy after the load is refused; the old PDFs stay.
    let again = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(again.status, 409);
    assert!(again.json["error"].as_str().unwrap().contains("already in"));
    let load_again = admin.post("/api/v1/harvest-move-in/load", json!({})).await;
    assert_eq!(load_again.status, 409);
    let over = admin
        .post("/api/v1/harvest-move-in/start-over", json!({}))
        .await;
    assert_eq!(over.status, 409);

    // The numbers are in the database.
    let counts: (i64, i64, i64, i64, i64, i64) = app
        .read(|r| {
            Ok((
                r.query_row("SELECT count(*) FROM clients", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM projects", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?,
                r.query_row("SELECT count(*) FROM invoices", [], |x| x.get(0))?,
                r.query_row(
                    "SELECT count(*) FROM invoices WHERE reminder_policy_id IS NOT NULL",
                    [],
                    |x| x.get(0),
                )?,
                r.query_row("SELECT count(*) FROM payments", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!(counts, (2, 4, 9, 3, 3, 1));
}

#[tokio::test]
async fn missing_files_are_shown_and_retried() {
    let app = app().await;
    let admin = app.admin().await;
    let stand = Stand::new();
    *stand.fail_receipt.lock().unwrap() = true;
    let state = stand.clone();
    app.stand_in(stand_router(stand)).await;
    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok", "{}", status);
    assert_eq!(status["missing_files"]["receipts"]["count"], 1);
    assert_eq!(
        status["missing_files"]["receipts"]["names"],
        json!(["r1.png"])
    );
    assert_eq!(status["missing_files"]["invoice_pdfs"]["count"], 0);
    assert_eq!(status["can_retry_files"], true);
    assert!(
        status["message"]
            .as_str()
            .unwrap()
            .contains("Some files could not be downloaded.")
    );

    *state.fail_receipt.lock().unwrap() = false;
    let retry = admin
        .post("/api/v1/harvest-move-in/retry-files", json!({}))
        .await;
    assert_eq!(retry.status, 200, "{}", retry.json);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok", "{}", status);
    assert_eq!(status["message"], "All files are here.");
    assert_eq!(status["missing_files"], Value::Null);
    assert_eq!(status["can_retry_files"], false);
}

#[tokio::test]
async fn start_over_removes_an_unloaded_copy_and_the_status() {
    let app = app().await;
    let admin = app.admin().await;
    let stand = Stand::new();
    app.stand_in(stand_router(stand)).await;
    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(started.status, 200);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok");
    let export_id = status["export_id"].as_str().unwrap().to_owned();
    let over = admin
        .post("/api/v1/harvest-move-in/start-over", json!({}))
        .await;
    assert_eq!(over.status, 200, "{}", over.json);
    assert_eq!(over.json["status"], "idle");
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "idle");
    let root = app.app.data_dir().join("harvest_move_in");
    assert!(!root.join(&export_id).exists());
    assert!(!root.join("status.json").exists());
    // A new copy can start again.
    let again = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.json);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok");
}

#[tokio::test]
async fn a_wrong_token_fails_with_plain_text() {
    let app = app().await;
    let admin = app.admin().await;
    let stand = Stand::new();
    app.stand_in(stand_router(stand)).await;
    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": "wrong-one"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "failed");
    assert_eq!(
        status["message"],
        "Harvest did not accept the Account ID or token."
    );
    assert_eq!(status["can_retry"], true);
    assert!(status["export_id"].is_string());
}

#[tokio::test]
async fn a_dead_running_job_shows_stopped_and_can_retry() {
    let app = app().await;
    let admin = app.admin().await;
    let root = app.app.data_dir().join("harvest_move_in");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("status.json"),
        serde_json::to_vec(&json!({
            "status": "running",
            "state": "running",
            "step": "fetch",
            "message": "Copying...",
            "started": "2026-03-04T10:00:00Z",
            "finished": null,
            "job_id": "dead-job",
            "export_id": "export-old",
            "export_folder": "export-old",
            "check_ok": false,
            "saved": false,
            "result_available": false
        }))
        .unwrap(),
    )
    .unwrap();
    let status = admin.get("/api/v1/harvest-move-in/status").await;
    assert_eq!(status.status, 200);
    assert_eq!(status.json["status"], "stopped");
    assert_eq!(status.json["stopped"], true);
    assert_eq!(status.json["can_retry"], true);
    assert_eq!(
        status.json["message"],
        "The job stopped before it finished."
    );
}

#[tokio::test]
async fn fetch_retries_a_server_error_and_refuses_a_foreign_next_link() {
    let first_app = app().await;
    let stand = Stand::new();
    *stand.server_error_once.lock().unwrap() = true;
    first_app.stand_in(stand_router(stand)).await;
    let dir = std::env::temp_dir().join(format!("twb-harvest-fetch-retry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let manifest =
        twb_harvest::fetch::fetch_all_with_delay_scale(&first_app.app, ACCOUNT, TOKEN, &dir, 0.0)
            .await
            .expect("the 500 is tried again");
    assert_eq!(manifest["complete"], true);
    let _ = std::fs::remove_dir_all(&dir);

    let app2 = app().await;
    let stand2 = Stand::new();
    *stand2.paginate.lock().unwrap() = true;
    *stand2.foreign_next.lock().unwrap() = true;
    app2.stand_in(stand_router(stand2)).await;
    let dir2 =
        std::env::temp_dir().join(format!("twb-harvest-fetch-foreign-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir2);
    let error =
        twb_harvest::fetch::fetch_all_with_delay_scale(&app2.app, ACCOUNT, TOKEN, &dir2, 0.0)
            .await
            .expect_err("a next link outside the API origin is refused");
    assert!(
        error.to_string().contains("outside the Harvest API origin"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(&dir2);
}

#[tokio::test]
async fn an_expense_without_a_receipt_is_not_a_missing_file() {
    let app = app().await;
    let admin = app.admin().await;
    let stand = Stand::new();
    *stand.no_receipt.lock().unwrap() = true;
    app.stand_in(stand_router(stand)).await;
    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let status = wait_job(&admin).await;
    assert_eq!(status["status"], "ok", "{}", status);
    assert_eq!(status["missing_files"], Value::Null, "{}", status);
    assert_eq!(status["can_retry_files"], false);
}

#[tokio::test]
async fn a_check_that_cannot_be_saved_is_not_reported_as_passed() {
    let app = app().await;
    let admin = app.admin().await;
    let stand = Stand::new();
    app.stand_in(stand_router(stand)).await;
    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let status = wait_job(&admin).await;
    let export_id = status["export_id"].as_str().unwrap().to_owned();
    let root = app.app.data_dir().join("harvest_move_in");
    // A folder where the check result file must go makes that write fail.
    std::fs::create_dir_all(root.join(format!("check-{export_id}.json"))).unwrap();
    let check = admin.post("/api/v1/harvest-move-in/check", json!({})).await;
    assert_eq!(check.status, 200, "{}", check.json);
    let status = wait_job(&admin).await;
    println!("status after unsaved check: {status}");
    assert_eq!(status["status"], "failed", "{}", status);
    assert_ne!(status["message"], "Check passed. Nothing is saved yet.");
    assert_eq!(status["check_ok"], false);
    assert_eq!(status["can_load"], false);
}

#[tokio::test]
async fn a_bill_pdf_zip_that_cannot_be_made_is_not_reported_as_no_pdfs() {
    let app = app().await;
    let admin = app.admin().await;
    let stand = Stand::new();
    app.stand_in(stand_router(stand)).await;
    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let status = wait_job(&admin).await;
    let export_id = status["export_id"].as_str().unwrap().to_owned();
    let root = app.app.data_dir().join("harvest_move_in");
    std::fs::create_dir_all(root.join(format!("bill-pdfs-{export_id}.zip"))).unwrap();
    let zip = admin.get("/api/v1/harvest-move-in/bill-pdfs.zip").await;
    assert_eq!(zip.status, 500, "{}", zip.text());
    assert_eq!(zip.json["code"], "internal");
}

#[tokio::test]
async fn harvest_status_hides_money_rows_from_a_person_without_see_prices() {
    let app = app().await;
    let stand = Stand::new();
    app.stand_in(stand_router(stand)).await;
    let admin = app.admin().await;
    let started = admin
        .post(
            "/api/v1/harvest-move-in/fetch",
            json!({"account_id": ACCOUNT, "token": TOKEN}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let _ = wait_job(&admin).await;
    let check = admin.post("/api/v1/harvest-move-in/check", json!({})).await;
    assert_eq!(check.status, 200, "{}", check.json);
    let _ = wait_job(&admin).await;
    // A person who passes the admin door but has no see_prices permission.
    let token = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO users (username, email, role, created_at) VALUES ('limitedadmin', 'limited@example.test', 'admin', ?1)",
                [now],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO user_roles (user_id, role_id, assigned_at) SELECT ?1, id, ?2 FROM roles WHERE name = 'user'",
                params![id, now],
            )?;
            twb_core::auth::create_session(tx, id, true)
        })
        .await;
    let limited = app
        .anonymous()
        .with_header("cookie", format!("twb_session={token}"));
    let status = limited.get("/api/v1/harvest-move-in/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    let report = &status.json["check_report"];
    assert_eq!(report["amount_rows"].as_array().unwrap().len(), 0);
    assert_eq!(report["wrong_rates"].as_array().unwrap().len(), 0);
    assert_eq!(report["rate_examples"].as_array().unwrap().len(), 0);
    assert_eq!(report["different_rows"].as_array().unwrap().len(), 0);
    assert_eq!(report["invoice_rows_here"][0]["total"], Value::Null);
    assert_eq!(report["invoice_rows_here"][0]["harvest_paid"], Value::Null);
    assert_eq!(report["wrong_total"], Value::Null);
    assert_eq!(report["uninvoiced_hours"]["file"], json!(28));
}
