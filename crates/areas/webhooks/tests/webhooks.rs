//! Tests of the webhooks area through the real doors and a stand-in server.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use twb_core::axum::Router;
use twb_core::axum::body::Bytes;
use twb_core::axum::extract::State;
use twb_core::axum::http::{HeaderMap, Method, StatusCode, Uri};
use twb_core::axum::response::IntoResponse;
use twb_core::axum::routing::any;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Area, Ctx, Event, Instant, Json, Need, Result};

use twb_webhooks::rules;
use twb_webhooks::service;

#[derive(Clone, Debug)]
struct Saw {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

#[derive(Clone)]
struct StandInState {
    seen: Arc<Mutex<Vec<Saw>>>,
    status: Arc<AtomicU16>,
}

async fn hook_reply(
    State(state): State<StandInState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    state.seen.lock().expect("seen").push(Saw {
        method: method.to_string(),
        path: uri.path().to_owned(),
        headers: headers
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect(),
        body: body.to_vec(),
    });
    let status = state.status.load(Ordering::Relaxed);
    let text = if status == 200 { "OK" } else { "Server error" };
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        [("x-reply", "yes")],
        text,
    )
}

struct StandIn {
    state: StandInState,
}

impl StandIn {
    async fn start(app: &TestApp, status: u16) -> StandIn {
        let state = StandInState {
            seen: Arc::new(Mutex::new(Vec::new())),
            status: Arc::new(AtomicU16::new(status)),
        };
        let router = Router::new()
            .route("/hook", any(hook_reply))
            .with_state(state.clone());
        let _base = app.stand_in(router).await;
        StandIn { state }
    }

    fn set_status(&self, status: u16) {
        self.state.status.store(status, Ordering::Relaxed);
    }

    fn seen(&self) -> Vec<Saw> {
        self.state.seen.lock().expect("seen").clone()
    }

    fn header(saw: &Saw, name: &str) -> Option<String> {
        saw.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }
}

async fn emit(c: Ctx, Json(input): Json<Value>) -> Result<Json<Value>> {
    let name = input["name"].as_str().unwrap_or_default().to_owned();
    let payload = input.get("payload").cloned().unwrap_or(Value::Null);
    c.write(move |tx| {
        tx.event(&name, payload)?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

fn test_area() -> Area {
    Area::new("eventsrc")
        .routes(|r| r.post("/api/v1/test-emit", Need::signed_in(), emit))
        .events(&[
            "project.created",
            "client.created",
            "invoice.paid",
            "weekly_goal.created",
        ])
}

async fn app() -> TestApp {
    TestApp::new(vec![twb_webhooks::area(), test_area()]).await
}

async fn create_webhook(client: &Client, body: Value) -> (i64, Value, String) {
    let reply = client.post("/api/v1/webhooks", body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["webhook"]["id"].as_i64().expect("webhook id");
    let secret = reply.json["webhook"]["secret"]
        .as_str()
        .expect("secret once")
        .to_owned();
    (id, reply.json["webhook"].clone(), secret)
}

fn base_webhook(name: &str, events: Value) -> Value {
    json!({
        "name": name,
        "description": "A webhook for a test",
        "url": "https://hooks.example.test/hook",
        "events": events,
        "http_method": "POST",
        "content_type": "application/json",
        "headers": {"X-Custom": "yes"},
        "is_active": true,
        "max_retries": 2,
        "retry_delay_seconds": 10,
        "timeout_seconds": 5,
    })
}

#[tokio::test]
async fn a_webhook_is_made_shown_and_deleted_without_leaking_its_secret() {
    let app = app().await;
    let admin = app.admin().await;
    let (id, created, secret) = create_webhook(
        &admin,
        base_webhook("Project hook", json!(["project.created"])),
    )
    .await;
    assert!(!secret.is_empty());
    assert_eq!(created["name"], "Project hook");
    assert_eq!(created["description"], "A webhook for a test");
    assert_eq!(created["url"], "https://hooks.example.test/hook");
    assert_eq!(created["events"], json!(["project.created"]));
    assert_eq!(created["http_method"], "POST");
    assert_eq!(created["content_type"], "application/json");
    assert_eq!(created["headers"], json!({"X-Custom": "yes"}));
    assert_eq!(created["is_active"], true);
    assert_eq!(created["max_retries"], 2);
    assert_eq!(created["retry_delay_seconds"], 10);
    assert_eq!(created["timeout_seconds"], 5);
    assert_eq!(created["secret"], secret);
    assert_eq!(
        created["secret_prefix"],
        format!("{}...", secret.chars().take(20).collect::<String>())
    );

    // The database keeps the secret sealed, never as text.
    let stored: String = app
        .read({
            move |r| {
                Ok(
                    r.query_row("SELECT secret FROM webhooks WHERE id = ?1", [id], |row| {
                        row.get(0)
                    })?,
                )
            }
        })
        .await;
    assert!(stored.starts_with("sealed:v1:"), "{stored}");
    assert!(!stored.contains(&secret));

    // A normal read does not give the secret again.
    let got = admin.get(&format!("/api/v1/webhooks/{id}")).await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert!(got.json["webhook"].get("secret").is_none());
    assert_eq!(
        got.json["webhook"]["secret_prefix"],
        created["secret_prefix"]
    );

    // The list has the old keys, the standard items, and the old pagination object.
    let list = admin.get("/api/v1/webhooks?is_active=true").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["items"][0]["id"], id);
    assert_eq!(list.json["webhooks"][0]["id"], id);
    for key in [
        "page",
        "per_page",
        "total",
        "pages",
        "has_next",
        "has_prev",
        "next_page",
        "prev_page",
    ] {
        assert!(
            list.json["pagination"].get(key).is_some(),
            "pagination.{key}"
        );
    }
    assert_eq!(
        admin.get("/api/v1/webhooks?is_active=false").await.json["total"],
        0
    );
    let events = admin.get("/api/v1/webhooks/events").await;
    assert_eq!(events.status, 200, "{}", events.json);
    assert_eq!(events.json["events"].as_array().map(Vec::len), Some(36));
    assert!(
        events.json["events"]
            .as_array()
            .is_some_and(|e| e.iter().any(|v| v == "project.created"))
    );

    // Edit keeps the secret unless a new one is asked for.
    let edited = admin
        .patch(
            &format!("/api/v1/webhooks/{id}"),
            json!({"name": "Project hook 2", "description": null, "is_active": false}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["webhook"]["name"], "Project hook 2");
    assert!(edited.json["webhook"]["description"].is_null());
    assert_eq!(edited.json["webhook"]["is_active"], false);
    assert_eq!(
        edited.json["webhook"]["secret_prefix"],
        created["secret_prefix"]
    );
    assert!(edited.json["webhook"].get("secret").is_none());
    let regenerated = admin
        .patch(
            &format!("/api/v1/webhooks/{id}"),
            json!({"regenerate_secret": true}),
        )
        .await;
    assert_eq!(regenerated.status, 200, "{}", regenerated.json);
    assert_ne!(
        regenerated.json["webhook"]["secret_prefix"],
        created["secret_prefix"]
    );
    let stored_again: String = app
        .read({
            move |r| {
                Ok(
                    r.query_row("SELECT secret FROM webhooks WHERE id = ?1", [id], |row| {
                        row.get(0)
                    })?,
                )
            }
        })
        .await;
    assert_ne!(stored_again, stored);

    // Delete takes the webhook and its deliveries away.
    let gone = admin.delete(&format!("/api/v1/webhooks/{id}")).await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    assert_eq!(gone.json["message"], "Webhook deleted successfully");
    assert_eq!(
        admin.get(&format!("/api/v1/webhooks/{id}")).await.status,
        404
    );
    assert_eq!(admin.get("/api/v1/webhooks").await.json["total"], 0);
}

#[tokio::test]
async fn an_event_is_delivered_with_the_old_headers_and_signature() {
    let app = app().await;
    let stand = StandIn::start(&app, 200).await;
    let admin = app.admin().await;
    let (id, _, secret) = create_webhook(
        &admin,
        base_webhook("Events hook", json!(["project.created"])),
    )
    .await;

    // A second webhook asks for another event and must not get this one.
    let (other_id, _, _) = create_webhook(
        &admin,
        base_webhook("Other hook", json!(["client.created"])),
    )
    .await;
    let (wild_id, _, _) = create_webhook(&admin, base_webhook("Wild hook", json!(["*"]))).await;

    let reply = admin
        .post(
            "/api/v1/test-emit",
            json!({"name": "project.created", "payload": {"project_id": 7, "name": "Harbour"}}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);

    let seen = stand.seen();
    assert_eq!(
        seen.len(),
        2,
        "the project webhook and the wildcard one only"
    );
    let sent = seen
        .iter()
        .find(|saw| {
            StandIn::header(saw, "x-webhook-id").as_deref() == Some(id.to_string().as_str())
        })
        .expect("the project webhook delivery");
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.path, "/hook");
    assert_eq!(
        serde_json::from_slice::<Value>(&sent.body).expect("json body"),
        json!({"project_id": 7, "name": "Harbour"})
    );
    assert_eq!(
        StandIn::header(sent, "content-type").as_deref(),
        Some("application/json")
    );
    assert_eq!(
        StandIn::header(sent, "x-webhook-event").as_deref(),
        Some("project.created")
    );
    assert_eq!(StandIn::header(sent, "x-custom").as_deref(), Some("yes"));
    let signature = StandIn::header(sent, "x-webhook-signature").expect("signature");
    assert!(signature.starts_with("sha256="), "{signature}");
    assert!(rules::verify_signature(&secret, &sent.body, &signature));
    assert!(!rules::verify_signature(
        "wrong-secret",
        &sent.body,
        &signature
    ));

    // The delivery and the counts are saved.
    let deliveries = admin
        .get(&format!("/api/v1/webhooks/{id}/deliveries"))
        .await;
    assert_eq!(deliveries.status, 200, "{}", deliveries.json);
    assert_eq!(deliveries.json["total"], 1);
    let delivery = &deliveries.json["deliveries"][0];
    assert_eq!(delivery["event_type"], "project.created");
    assert_eq!(delivery["status"], "success");
    assert_eq!(delivery["attempt_number"], 1);
    assert_eq!(delivery["response_status_code"], 200);
    assert!(delivery["response_status_code"].is_number());
    let hook = admin.get(&format!("/api/v1/webhooks/{id}")).await;
    assert_eq!(hook.json["webhook"]["total_deliveries"], 1);
    assert_eq!(hook.json["webhook"]["successful_deliveries"], 1);
    assert_eq!(hook.json["webhook"]["failed_deliveries"], 0);
    assert!(hook.json["webhook"]["last_success_at"].is_string());
    let other = admin
        .get(&format!("/api/v1/webhooks/{other_id}/deliveries"))
        .await;
    assert_eq!(other.json["total"], 0);
    let wild = admin
        .get(&format!("/api/v1/webhooks/{wild_id}/deliveries"))
        .await;
    assert_eq!(wild.json["total"], 1);

    // A listener that runs twice for the same event does not send twice.
    let event = Event {
        id: 987_654,
        name: "project.created".to_owned(),
        payload: json!({"project_id": 7}),
        actor_id: Some(admin.user_id),
        at: Instant::parse("2026-03-04T10:00:00Z").expect("instant"),
    };
    let before = stand.seen().len();
    service::on_event(app.app.clone(), event.clone())
        .await
        .expect("first listener run");
    let after_first = stand.seen().len();
    assert_eq!(
        after_first,
        before + 2,
        "project webhook + wildcard webhook"
    );
    service::on_event(app.app.clone(), event)
        .await
        .expect("second listener run");
    assert_eq!(stand.seen().len(), after_first);
}

#[tokio::test]
async fn a_failed_delivery_waits_and_retries_then_succeeds() {
    let app = app().await;
    let stand = StandIn::start(&app, 500).await;
    let admin = app.admin().await;
    let (id, _, _) = create_webhook(
        &admin,
        json!({
            "name": "Retry hook",
            "url": "https://hooks.example.test/hook",
            "events": ["client.created"],
            "max_retries": 2,
            "retry_delay_seconds": 10,
            "timeout_seconds": 5,
        }),
    )
    .await;
    admin
        .post(
            "/api/v1/test-emit",
            json!({"name": "client.created", "payload": {"id": 3}}),
        )
        .await;
    let first = admin
        .get(&format!("/api/v1/webhooks/{id}/deliveries"))
        .await;
    let delivery = &first.json["deliveries"][0];
    assert_eq!(delivery["status"], "retrying");
    assert_eq!(delivery["attempt_number"], 1);
    assert_eq!(delivery["retry_count"], 1);
    assert_eq!(delivery["response_status_code"], 500);
    assert_eq!(delivery["error_type"], "http_error");
    assert!(
        delivery["error_message"]
            .as_str()
            .unwrap_or_default()
            .starts_with("HTTP 500:")
    );
    assert!(delivery["next_retry_at"].is_string());
    let hook = admin.get(&format!("/api/v1/webhooks/{id}")).await;
    assert_eq!(hook.json["webhook"]["total_deliveries"], 1);
    assert_eq!(hook.json["webhook"]["failed_deliveries"], 1);

    // Before the delay has passed nothing runs.
    app.run_job("retry_failed_webhooks").await;
    assert_eq!(stand.seen().len(), 1);

    // After the delay, the retry succeeds.
    app.set_now("2026-03-04T10:00:10Z");
    stand.set_status(200);
    app.run_job("retry_failed_webhooks").await;
    let retried = admin
        .get(&format!("/api/v1/webhooks/{id}/deliveries"))
        .await;
    let delivery = &retried.json["deliveries"][0];
    assert_eq!(delivery["status"], "success");
    assert_eq!(delivery["attempt_number"], 2);
    assert_eq!(delivery["retry_count"], 1);
    assert_eq!(delivery["response_status_code"], 200);
    assert!(delivery["error_message"].is_null());
    assert_eq!(stand.seen().len(), 2);
    let hook = admin.get(&format!("/api/v1/webhooks/{id}")).await;
    assert_eq!(hook.json["webhook"]["total_deliveries"], 2);
    assert_eq!(hook.json["webhook"]["successful_deliveries"], 1);
    assert_eq!(hook.json["webhook"]["failed_deliveries"], 1);
    admin
        .patch(
            &format!("/api/v1/webhooks/{id}"),
            json!({"is_active": false}),
        )
        .await;

    // With no retries left the delivery stays failed and the job does not pick it up again.
    stand.set_status(500);
    app.set_now("2026-03-04T10:01:00Z");
    let (limited_id, _, _) = create_webhook(
        &admin,
        json!({
            "name": "One retry",
            "url": "https://hooks.example.test/hook",
            "events": ["client.created"],
            "max_retries": 1,
            "retry_delay_seconds": 5,
            "timeout_seconds": 5,
        }),
    )
    .await;
    admin
        .post(
            "/api/v1/test-emit",
            json!({"name": "client.created", "payload": {"id": 4}}),
        )
        .await;
    app.set_now("2026-03-04T10:01:05Z");
    app.run_job("retry_failed_webhooks").await;
    let failed = admin
        .get(&format!("/api/v1/webhooks/{limited_id}/deliveries"))
        .await;
    let delivery = &failed.json["deliveries"][0];
    assert_eq!(delivery["status"], "failed");
    assert_eq!(delivery["attempt_number"], 2);
    assert_eq!(delivery["retry_count"], 1);
    assert!(delivery["next_retry_at"].is_null());
    admin
        .patch(
            &format!("/api/v1/webhooks/{limited_id}"),
            json!({"is_active": false}),
        )
        .await;
    let before = stand.seen().len();
    app.set_now("2026-03-04T11:00:00Z");
    app.run_job("retry_failed_webhooks").await;
    assert_eq!(stand.seen().len(), before);

    // A webhook switched off after a failure is marked inactive at its retry.
    stand.set_status(500);
    let (off_id, _, _) = create_webhook(
        &admin,
        json!({
            "name": "Off hook",
            "url": "https://hooks.example.test/hook",
            "events": ["client.created"],
            "max_retries": 2,
            "retry_delay_seconds": 5,
            "timeout_seconds": 5,
        }),
    )
    .await;
    admin
        .post(
            "/api/v1/test-emit",
            json!({"name": "client.created", "payload": {"id": 5}}),
        )
        .await;
    admin
        .patch(
            &format!("/api/v1/webhooks/{off_id}"),
            json!({"is_active": false}),
        )
        .await;
    app.set_now("2026-03-04T11:00:06Z");
    app.run_job("retry_failed_webhooks").await;
    let off = admin
        .get(&format!("/api/v1/webhooks/{off_id}/deliveries"))
        .await;
    let delivery = &off.json["deliveries"][0];
    assert_eq!(delivery["status"], "failed");
    assert_eq!(delivery["error_type"], "webhook_inactive");
    assert_eq!(delivery["error_message"], "Webhook is inactive or deleted");
    let hook = admin.get(&format!("/api/v1/webhooks/{off_id}")).await;
    assert_eq!(hook.json["webhook"]["failed_deliveries"], 2);
}

#[tokio::test]
async fn the_test_button_sends_the_old_test_event() {
    let app = app().await;
    let stand = StandIn::start(&app, 200).await;
    let admin = app.admin().await;
    let (id, _, secret) = create_webhook(
        &admin,
        base_webhook("Test hook", json!(["project.created"])),
    )
    .await;
    let reply = admin
        .post(&format!("/api/v1/webhooks/{id}/test"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["message"], "Test webhook sent successfully");
    assert_eq!(reply.json["delivery"]["event_type"], "webhook.test");
    assert_eq!(reply.json["delivery"]["status"], "success");
    let seen = stand.seen();
    assert_eq!(seen.len(), 1);
    let sent = &seen[0];
    assert_eq!(
        StandIn::header(sent, "x-webhook-event").as_deref(),
        Some("webhook.test")
    );
    let body: Value = serde_json::from_slice(&sent.body).expect("json");
    assert_eq!(body["event_type"], "webhook.test");
    assert_eq!(body["user"]["id"], admin.user_id);
    assert_eq!(body["user"]["username"], admin.username);
    assert_eq!(body["message"], "This is a test webhook event");
    assert!(body["timestamp"].is_string());
    let signature = StandIn::header(sent, "x-webhook-signature").expect("signature");
    assert!(rules::verify_signature(&secret, &sent.body, &signature));

    admin
        .patch(
            &format!("/api/v1/webhooks/{id}"),
            json!({"is_active": false}),
        )
        .await;
    let off = admin
        .post(&format!("/api/v1/webhooks/{id}/test"), json!({}))
        .await;
    assert_eq!(off.status, 400, "{}", off.json);
    assert_eq!(off.json["error"], "Webhook is not active");
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let admin = app.admin().await;
    for (body, field) in [
        (
            json!({"url": "https://hooks.example.test/hook", "events": ["project.created"]}),
            "name",
        ),
        (
            json!({"name": "No url", "events": ["project.created"]}),
            "url",
        ),
        (
            json!({"name": "No events", "url": "https://hooks.example.test/hook"}),
            "events",
        ),
        (
            json!({"name": "Empty events", "url": "https://hooks.example.test/hook", "events": []}),
            "events",
        ),
        (
            json!({"name": "Bad event", "url": "https://hooks.example.test/hook", "events": ["not.an.event"]}),
            "events",
        ),
        (
            json!({"name": "Bad method", "url": "https://hooks.example.test/hook", "events": ["project.created"], "http_method": "GET"}),
            "http_method",
        ),
        (
            json!({"name": "Bad url", "url": "ftp://hooks.example.test/hook", "events": ["project.created"]}),
            "url",
        ),
        (
            json!({"name": "Private url", "url": "http://127.0.0.1/hook", "events": ["project.created"]}),
            "url",
        ),
        (
            json!({"name": "Many retries", "url": "https://hooks.example.test/hook", "events": ["project.created"], "max_retries": -1}),
            "max_retries",
        ),
        (
            json!({"name": "Zero timeout", "url": "https://hooks.example.test/hook", "events": ["project.created"], "timeout_seconds": 0}),
            "timeout_seconds",
        ),
    ] {
        let reply = admin.post("/api/v1/webhooks", body).await;
        assert_eq!(reply.status, 400, "{field}: {}", reply.json);
        assert!(
            reply.json["fields"][field].is_string(),
            "{field}: {}",
            reply.json
        );
    }
    let invalid_update = admin
        .post(
            "/api/v1/webhooks",
            base_webhook("Valid", json!(["project.created"])),
        )
        .await;
    let id = invalid_update.json["webhook"]["id"].as_i64().expect("id");
    let bad_method = admin
        .patch(
            &format!("/api/v1/webhooks/{id}"),
            json!({"http_method": "DELETE"}),
        )
        .await;
    assert_eq!(bad_method.status, 400, "{}", bad_method.json);
    assert!(bad_method.json["fields"]["http_method"].is_string());
    let bad_event = admin
        .patch(
            &format!("/api/v1/webhooks/{id}"),
            json!({"events": ["nope.nope"]}),
        )
        .await;
    assert_eq!(bad_event.status, 400, "{}", bad_event.json);
    let bad_url = admin
        .patch(
            &format!("/api/v1/webhooks/{id}"),
            json!({"url": "file:///etc/passwd"}),
        )
        .await;
    assert_eq!(bad_url.status, 400, "{}", bad_url.json);
    assert_eq!(
        admin
            .post("/api/v1/webhooks/99999/test", json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .patch("/api/v1/webhooks/99999", json!({"name": "x"}))
            .await
            .status,
        404
    );
    assert_eq!(admin.delete("/api/v1/webhooks/99999").await.status, 404);
    assert_eq!(
        admin.get("/api/v1/webhooks/99999/deliveries").await.status,
        404
    );

    // A private address is allowed only when the office turns the setting on.
    app.write(|tx| tx.set_setting("allow_private_addresses", "true"))
        .await;
    let local = admin
        .post(
            "/api/v1/webhooks",
            json!({"name": "Local", "url": "http://127.0.0.1:8088/hook", "events": ["project.created"]}),
        )
        .await;
    assert_eq!(local.status, 201, "{}", local.json);
}

#[tokio::test]
async fn a_person_sees_and_changes_only_own_webhooks() {
    let app = app().await;
    let admin = app.admin().await;
    // Webhooks through the browser need `manage_webhooks`; both people have it for their own rows.
    let member = app.with_permissions(&["manage_webhooks"]).await;
    let other = app.with_permissions(&["manage_webhooks"]).await;

    let (admin_id, _, _) = create_webhook(
        &admin,
        base_webhook("Admin hook", json!(["project.created"])),
    )
    .await;
    let (member_id, _, _) = create_webhook(
        &member,
        base_webhook("Member hook", json!(["project.created"])),
    )
    .await;
    // Nobody signed in is refused; a key without the old scope is refused.
    assert_eq!(app.anonymous().get("/api/v1/webhooks").await.status, 401);
    let no_scope = app.api_key(&member, &["read:projects"]).await;
    assert_eq!(no_scope.get("/api/v1/webhooks").await.status, 403);
    // A non-admin key with the old scope works on the old API door.
    let reader = app.api_key(&member, &["read:webhooks"]).await;
    let own = reader.get("/api/v1/webhooks").await;
    assert_eq!(own.status, 200, "{}", own.json);
    assert_eq!(own.json["total"], 1);
    assert_eq!(own.json["webhooks"][0]["id"], member_id);
    let no_write = reader
        .post(
            "/api/v1/webhooks",
            base_webhook("Nope", json!(["project.created"])),
        )
        .await;
    assert_eq!(no_write.status, 403, "{}", no_write.json);

    // The admin sees all; another person does not see or change these rows.
    assert_eq!(admin.get("/api/v1/webhooks").await.json["total"], 2);
    for client in [&member, &other] {
        assert_eq!(
            client
                .get(&format!("/api/v1/webhooks/{admin_id}"))
                .await
                .status,
            404
        );
        assert_eq!(
            client
                .patch(
                    &format!("/api/v1/webhooks/{admin_id}"),
                    json!({"name": "Taken"})
                )
                .await
                .status,
            404
        );
        assert_eq!(
            client
                .delete(&format!("/api/v1/webhooks/{admin_id}"))
                .await
                .status,
            404
        );
        assert_eq!(
            client
                .get(&format!("/api/v1/webhooks/{admin_id}/deliveries"))
                .await
                .status,
            404
        );
        assert_eq!(
            client
                .post(&format!("/api/v1/webhooks/{admin_id}/test"), json!({}))
                .await
                .status,
            404
        );
    }
    assert_eq!(
        other
            .get(&format!("/api/v1/webhooks/{member_id}"))
            .await
            .status,
        404
    );
    // The owner can read, edit and delete the own row.
    assert_eq!(
        member
            .get(&format!("/api/v1/webhooks/{member_id}"))
            .await
            .status,
        200
    );
    assert_eq!(
        member
            .patch(
                &format!("/api/v1/webhooks/{member_id}"),
                json!({"name": "Renamed"})
            )
            .await
            .status,
        200
    );
    assert_eq!(
        member
            .delete(&format!("/api/v1/webhooks/{member_id}"))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn the_list_pages_and_filters_as_before() {
    let app = app().await;
    let admin = app.admin().await;
    let (first, _, _) =
        create_webhook(&admin, base_webhook("First", json!(["project.created"]))).await;
    let (second, _, _) =
        create_webhook(&admin, base_webhook("Second", json!(["client.created"]))).await;
    admin
        .patch(
            &format!("/api/v1/webhooks/{second}"),
            json!({"is_active": false}),
        )
        .await;
    let page = admin.get("/api/v1/webhooks?page=1&per_page=1").await;
    assert_eq!(page.status, 200, "{}", page.json);
    assert_eq!(page.json["total"], 2);
    assert_eq!(page.json["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(page.json["pagination"]["pages"], 2);
    assert_eq!(page.json["pagination"]["has_next"], true);
    assert_eq!(page.json["pagination"]["next_page"], 2);
    let page2 = admin.get("/api/v1/webhooks?page=2&per_page=1").await;
    assert_eq!(page2.json["pagination"]["has_prev"], true);
    assert_eq!(page2.json["pagination"]["prev_page"], 1);
    assert_eq!(page2.json["pagination"]["has_next"], false);
    let active = admin.get("/api/v1/webhooks?is_active=true").await;
    assert_eq!(active.json["total"], 1);
    assert_eq!(active.json["items"][0]["id"], first);
    let inactive = admin.get("/api/v1/webhooks?is_active=false").await;
    assert_eq!(inactive.json["total"], 1);
    assert_eq!(inactive.json["items"][0]["id"], second);
    // Sorting is refused like the old list (there was no sort parameter).
    let list = admin.get("/api/v1/webhooks?sort=name").await;
    assert_eq!(list.status, 200);
}

#[tokio::test]
async fn signatures_and_url_checks_follow_the_old_rules() {
    let app = app().await;
    let _admin = app.admin().await;
    assert_eq!(rules::available_events().len(), 36);
    assert!(!rules::available_events().contains(&"webhook.test"));
    assert!(rules::subscribes_to(
        &["project.created".to_owned()],
        "project.created"
    ));
    assert!(!rules::subscribes_to(
        &["client.created".to_owned()],
        "project.created"
    ));
    assert!(rules::subscribes_to(&["*".to_owned()], "anything.at.all"));
    assert!(!rules::subscribes_to(&[], "project.created"));
    assert!(rules::valid_http_method("POST"));
    assert!(rules::valid_http_method("PUT"));
    assert!(rules::valid_http_method("PATCH"));
    assert!(!rules::valid_http_method("GET"));
    let secret = rules::generate_secret();
    assert!(secret.len() >= 32);
    assert_ne!(secret, rules::generate_secret());
    let payload = b"{\"hello\":\"world\"}";
    let signature = rules::generate_signature(&secret, payload).expect("signature");
    assert!(signature.starts_with("sha256="));
    assert!(rules::verify_signature(&secret, payload, &signature));
    assert!(rules::verify_signature(
        &secret,
        payload,
        signature.trim_start_matches("sha256=")
    ));
    assert!(!rules::verify_signature(
        &secret,
        payload,
        "sha256=deadbeef"
    ));
    assert!(!rules::verify_signature("other", payload, &signature));
    assert!(!rules::verify_signature("", payload, &signature));
    assert_eq!(rules::generate_signature("", payload), None);
    assert_eq!(rules::payload_hash(payload).len(), 64);
    assert_eq!(rules::payload_hash(payload), rules::payload_hash(payload));
    assert_eq!(rules::truncate_chars("abcdef", 3), "abc");
    assert_eq!(rules::truncate_chars("abc", 3), "abc");

    let (clean, local) = app
        .read(|r| {
            Ok((
                rules::validate_url(r, "https://example.com/hook#part")?,
                rules::validate_url(r, "http://127.0.0.1/hook"),
            ))
        })
        .await;
    assert_eq!(clean, "https://example.com/hook");
    assert!(local.is_err());
    assert!(rules::parse_is_active("true"));
    assert!(rules::parse_is_active("TRUE"));
    assert!(!rules::parse_is_active("false"));
}
