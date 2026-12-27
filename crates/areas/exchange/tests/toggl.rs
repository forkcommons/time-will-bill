mod common;

use std::sync::{Arc, Mutex};

use base64::Engine;
use common::*;
use serde_json::{Value, json};
use twb_core::axum::Router;
use twb_core::axum::extract::{Path, Query, State};
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::IntoResponse;
use twb_core::axum::routing::get;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Good,
    Forbidden,
    ServerError,
}

#[derive(Clone)]
struct Stand {
    mode: Arc<Mutex<Mode>>,
    projects_ok: Arc<Mutex<bool>>,
}

async fn time_entries(
    State(stand): State<Stand>,
    headers: HeaderMap,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let mode = *stand.mode.lock().unwrap();
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode("made-up-token:api_token")
    );
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth != expected {
        return (
            StatusCode::FORBIDDEN,
            "User does not have access to this resource.",
        )
            .into_response();
    }
    if headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        != Some("application/json")
    {
        return (
            StatusCode::BAD_REQUEST,
            "Content-Type must be application/json",
        )
            .into_response();
    }
    for key in query.keys() {
        if !matches!(key.as_str(), "start_date" | "end_date") {
            return (StatusCode::BAD_REQUEST, "Unknown query parameter").into_response();
        }
    }
    for key in ["start_date", "end_date"] {
        let Some(value) = query.get(key) else {
            return (
                StatusCode::BAD_REQUEST,
                "start_date and end_date are required",
            )
                .into_response();
        };
        if twb_core::Date::parse(value).is_err() {
            return (StatusCode::BAD_REQUEST, "Bad date").into_response();
        }
    }
    if mode == Mode::Forbidden {
        return (
            StatusCode::FORBIDDEN,
            "User does not have access to this resource.",
        )
            .into_response();
    }
    if mode == Mode::ServerError {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response();
    }
    let body = json!([
        {
            "id": 1001, "workspace_id": 123, "project_id": 7, "project_name": "Example Project",
            "description": "Imported work", "start": "2026-03-02T09:00:00+00:00",
            "stop": "2026-03-02T10:30:00+00:00", "duration": 5400,
            "tags": ["imported", "client"], "billable": true, "user_id": 9,
            "at": "2026-03-02T10:30:05+00:00"
        },
        {
            "id": 1002, "workspace_id": 123, "project_id": 7, "project_name": "Example Project",
            "description": "Second work", "start": "2026-03-03T08:00:00+00:00",
            "stop": null, "duration": 3600, "tags": null, "billable": false, "user_id": 9,
            "at": "2026-03-03T09:00:05+00:00"
        },
        {
            "id": 1003, "workspace_id": 123, "project_id": 7, "project_name": "Example Project",
            "description": "Running timer", "start": "2026-03-04T08:00:00+00:00",
            "stop": null, "duration": -1, "tags": null, "billable": true, "user_id": 9,
            "at": "2026-03-04T08:05:05+00:00"
        }
    ]);
    (StatusCode::OK, twb_core::axum::Json(body)).into_response()
}

async fn projects(
    State(stand): State<Stand>,
    Path(workspace_id): Path<String>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode("made-up-token:api_token")
    );
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth != expected {
        return (
            StatusCode::FORBIDDEN,
            "User does not have access to this resource.",
        )
            .into_response();
    }
    if !workspace_id.chars().all(|c| c.is_ascii_digit()) {
        return (StatusCode::BAD_REQUEST, "Invalid workspace_id").into_response();
    }
    if !*stand.projects_ok.lock().unwrap() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response();
    }
    let body = json!([{
        "id": 7, "workspace_id": 123, "name": "Example Project", "client_id": 3,
        "client_name": "Example Client", "billable": true, "active": true, "status": "active"
    }]);
    (StatusCode::OK, twb_core::axum::Json(body)).into_response()
}

fn stand_router(mode: Mode, projects_ok: bool) -> Router {
    let stand = Stand {
        mode: Arc::new(Mutex::new(mode)),
        projects_ok: Arc::new(Mutex::new(projects_ok)),
    };
    Router::new()
        .route("/api/v9/me/time_entries", get(time_entries))
        .route("/api/v9/workspaces/{workspace_id}/projects", get(projects))
        .with_state(stand)
}

#[tokio::test]
async fn toggl_import_maps_entries_and_skips_running_timers() {
    let app = app().await;
    let admin = app.admin().await;
    app.stand_in(stand_router(Mode::Good, true)).await;
    let reply = admin
        .post(
            "/api/v1/imports/toggl",
            json!({
                "api_token": "made-up-token",
                "workspace_id": "123",
                "start_date": "2026-03-01",
                "end_date": "2026-03-05"
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["summary"]["total"], 3);
    assert_eq!(reply.json["summary"]["successful"], 2);
    assert_eq!(reply.json["summary"]["failed"], 0);
    let kinds: Vec<String> = app
        .events()
        .await
        .iter()
        .filter(|(name, _)| name == "import.completed")
        .map(|(_, payload)| payload["import_type"].as_str().unwrap_or("").to_owned())
        .collect();
    assert_eq!(kinds, vec!["toggl".to_owned()]);
    let import_id = reply.json["import_id"].as_i64().unwrap();
    let (entries, tags, notes, seconds, client, project): (i64, String, String, i64, i64, i64) =
        app.read(|r| {
            let entries: i64 =
                r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?;
            let tags: String = r.query_row(
                "SELECT tags FROM time_entries WHERE notes = 'Imported work'",
                [],
                |x| x.get(0),
            )?;
            let notes: String = r.query_row(
                "SELECT notes FROM time_entries WHERE duration_seconds = 3600",
                [],
                |x| x.get(0),
            )?;
            let seconds: i64 = r.query_row(
                "SELECT duration_seconds FROM time_entries WHERE notes = 'Second work'",
                [],
                |x| x.get(0),
            )?;
            let client: i64 = r.query_row(
                "SELECT count(*) FROM clients WHERE name = 'Example Client'",
                [],
                |x| x.get(0),
            )?;
            let project: i64 = r.query_row(
                "SELECT count(*) FROM projects WHERE name = 'Example Project'",
                [],
                |x| x.get(0),
            )?;
            Ok((entries, tags, notes, seconds, client, project))
        })
        .await;
    assert_eq!(entries, 2);
    assert_eq!(tags, "imported,client");
    assert_eq!(notes, "Second work");
    assert_eq!(seconds, 3600);
    assert_eq!(client, 1);
    assert_eq!(project, 1);
    // Toggl hours keep the old source (`data_import.py` wrote `toggl`).
    let sources: Vec<String> = app
        .read(|r| {
            let mut q = r.prepare("SELECT DISTINCT source FROM time_entries ORDER BY source")?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(sources, vec!["toggl".to_owned()]);
    let undo = admin
        .post(&format!("/api/v1/imports/{import_id}/undo"), json!({}))
        .await;
    assert_eq!(undo.status, 200, "{}", undo.json);
    let left: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    assert_eq!(left, 0);
}

#[tokio::test]
async fn toggl_import_reports_bad_credentials_bad_input_and_server_errors() {
    let app = app().await;
    let admin = app.admin().await;
    app.stand_in(stand_router(Mode::Forbidden, true)).await;
    let failed = admin
        .post(
            "/api/v1/imports/toggl",
            json!({
                "api_token": "wrong-token",
                "workspace_id": 123,
                "start_date": "2026-03-01",
                "end_date": "2026-03-05"
            }),
        )
        .await;
    assert_eq!(failed.status, 500, "{}", failed.json);
    let history = admin.get("/api/v1/imports/history").await;
    assert_eq!(history.json["imports"][0]["status"], "failed");
    assert_eq!(history.json["imports"][0]["import_type"], "toggl");
    assert!(
        !history.json["imports"][0]["error_log"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let missing = admin
        .post("/api/v1/imports/toggl", json!({"api_token": "x"}))
        .await;
    assert_eq!(missing.status, 400);
    let bad_workspace = admin
        .post(
            "/api/v1/imports/toggl",
            json!({
                "api_token": "made-up-token",
                "workspace_id": "12a",
                "start_date": "2026-03-01",
                "end_date": "2026-03-05"
            }),
        )
        .await;
    assert_eq!(bad_workspace.status, 400);

    // A server error on the time entries marks the import failed as well.
    let app2 = common::app().await;
    let admin2 = app2.admin().await;
    app2.stand_in(stand_router(Mode::ServerError, true)).await;
    let reply = admin2
        .post(
            "/api/v1/imports/toggl",
            json!({
                "api_token": "made-up-token",
                "workspace_id": "123",
                "start_date": "2026-03-01",
                "end_date": "2026-03-05"
            }),
        )
        .await;
    assert_eq!(reply.status, 500);
    let history = admin2.get("/api/v1/imports/history").await;
    assert_eq!(history.json["imports"][0]["status"], "failed");
    let _: Value = json!({});
}
