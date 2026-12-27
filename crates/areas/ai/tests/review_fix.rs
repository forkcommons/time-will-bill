use std::sync::{Arc, Mutex};

use twb_core::axum::extract::State;
use twb_core::axum::http::StatusCode;
use twb_core::axum::routing::post;
use twb_core::axum::{Json as AxumJson, Router};
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_approvals::area(),
        twb_time::area(),
        twb_ai::area(),
        twb_chat::area(),
    ])
    .await
}

async fn configure(app: &TestApp, provider: &str, base: &str, model: &str) {
    let provider = provider.to_owned();
    let base = base.to_owned();
    let model = model.to_owned();
    app.write(move |tx| {
        tx.set_setting("ai_enabled", "true")?;
        tx.set_setting("ai_provider", &provider)?;
        tx.set_setting("ai_base_url", &base)?;
        tx.set_setting("ai_model", &model)?;
        Ok(())
    })
    .await;
}

#[derive(Clone)]
struct Seen(Arc<Mutex<Vec<Value>>>);

async fn provider(
    State(seen): State<Seen>,
    AxumJson(body): AxumJson<Value>,
) -> (StatusCode, AxumJson<Value>) {
    seen.0.lock().expect("seen").push(body);
    (
        StatusCode::OK,
        AxumJson(json!({
            "choices": [{"message": {"role": "assistant", "content": "[]"}}]
        })),
    )
}

#[tokio::test]
async fn ai_context_does_not_send_a_hidden_budget_amount_to_the_provider() {
    let app = app().await;
    let member = app.member().await;
    let uid = member.user_id;
    configure(&app, "openai", "https://api.example.test", "gpt-test").await;
    app.write(move |tx| {
        tx.set_setting("ai_api_key", "sk-test")?;
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, billable, created_at, updated_at)
             VALUES (1, 'Acme', 'active', 1, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, description, billable, status, hourly_rate, budget_amount, created_at, updated_at)
             VALUES (1, 'Acme', 1, 'Project', 1, 'active', 100, 43210000, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time, duration_seconds, billable, created_at, updated_at)
             VALUES (?1, 1, 1, '2026-03-02', '2026-03-02T09:00:00Z', '2026-03-02T10:00:00Z', 3600, 1, ?2, ?2)",
            params![uid, now],
        )?;
        Ok(())
    })
    .await;
    let seen = Seen(Arc::new(Mutex::new(Vec::new())));
    let router = Router::new()
        .route("/v1/chat/completions", post(provider))
        .with_state(Seen(seen.0.clone()));
    app.stand_in(router).await;
    let preview = member.get("/api/ai/context-preview").await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert!(preview.json["context"]["projects"][0]["budget_amount"].is_null());
    let rich = member.get("/api/ai/suggest?rich=1").await;
    assert_eq!(rich.status, 200, "{}", rich.json);
    let calls = seen.0.lock().expect("seen").clone();
    assert!(!calls.is_empty());
    let context_text = calls[0]["messages"][1]["content"].as_str().unwrap_or("");
    assert!(!context_text.contains("4321"), "{context_text}");
    assert!(
        context_text.contains("\"budget_amount\":null"),
        "{context_text}"
    );
}

#[tokio::test]
async fn ai_chat_uses_the_ai_area_and_reaches_a_litellm_proxy() {
    let app = app().await;
    let member = app.member().await;
    configure(&app, "litellm", "https://litellm.example.test", "gpt-test").await;
    let seen = Seen(Arc::new(Mutex::new(Vec::new())));
    let router = Router::new()
        .route(
            "/v1/chat/completions",
            post(
                |State(seen): State<Seen>, AxumJson(body): AxumJson<Value>| async move {
                    seen.0.lock().expect("seen").push(body);
                    (
                        StatusCode::OK,
                        AxumJson(json!({
                            "choices": [{"message": {"role": "assistant", "content": "Hello from the proxy"}}]
                        })),
                    )
                },
            ),
        )
        .with_state(Seen(seen.0.clone()));
    app.stand_in(router).await;
    let reply = member
        .post("/api/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true);
    assert_eq!(reply.json["reply"], "Hello from the proxy");
    assert_eq!(reply.json["provider"]["provider"], "litellm");
    let key = app.api_key(&member, &["write:ai"]).await;
    let v1 = key
        .post("/api/v1/ai/chat", json!({"prompt": "Hello again"}))
        .await;
    assert_eq!(v1.status, 200, "{}", v1.json);
    assert_eq!(v1.json["success"], true);
    let calls = seen.0.lock().expect("seen").clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["model"], "gpt-test");
}
