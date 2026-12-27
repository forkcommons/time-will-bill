//! The AI helper and receipt reading, through the real doors and a stand-in provider.
//! The clock is 2026-03-04 10:00 UTC; the office is in UTC.

use std::sync::{Arc, Mutex};

use twb_core::axum::extract::State;
use twb_core::axum::http::{HeaderMap, StatusCode};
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

async fn configure(app: &TestApp, provider: &str, base: &str, model: &str, key: &str) {
    let provider = provider.to_owned();
    let base = base.to_owned();
    let model = model.to_owned();
    let key = key.to_owned();
    let expected = key.clone();
    app.write(move |tx| {
        tx.set_setting("ai_enabled", "true")?;
        tx.set_setting("ai_provider", &provider)?;
        tx.set_setting("ai_base_url", &base)?;
        tx.set_setting("ai_model", &model)?;
        if !key.is_empty() {
            tx.set_setting("ai_api_key", &key)?;
        }
        Ok(())
    })
    .await;
    let stored = app.read(|r| r.secret_setting("ai_api_key")).await;
    assert_eq!(stored, expected);
}

struct Seed {
    project: i64,
    task: i64,
}

async fn seed_work(app: &TestApp, user_id: i64) -> Seed {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (id, name, status, billable, created_at, updated_at)
             VALUES (1, 'Acme', 'active', 1, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, description, billable, status, hourly_rate, created_at, updated_at)
             VALUES (1, 'Acme work', 1, 'Website rebuild', 1, 'active', 1000000, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, description, status, priority, estimated_hours, due_date, created_by, created_at, updated_at)
             VALUES (1, 1, 'Design', 'Design review', 'todo', 'high', 20000, '2026-03-05', ?1, ?2, ?2)",
            params![user_id, now],
        )?;
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (1, ?1, ?2)",
            params![user_id, now],
        )?;
        Ok(())
    })
    .await;
    Seed {
        project: 1,
        task: 1,
    }
}

#[allow(clippy::too_many_arguments)]
async fn entry(
    app: &TestApp,
    user_id: i64,
    project_id: i64,
    task_id: Option<i64>,
    day: &str,
    start_hour: u32,
    seconds: i64,
    notes: &str,
) {
    let day = day.to_owned();
    let notes = notes.to_owned();
    app.write(move |tx| {
        let start = format!("{day}T{start_hour:02}:00:00Z");
        let end = format!("{day}T{:02}:00:00Z", start_hour + 1);
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                 duration_seconds, billable, notes, tags, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, 'tag', ?5, ?5)",
            params![user_id, project_id, task_id, day, start, end, seconds, notes],
        )?;
        Ok(())
    })
    .await;
}

#[derive(Clone)]
struct Provider {
    seen: Arc<Mutex<Vec<Value>>>,
    auth: Option<String>,
}

async fn provider_reply(
    State(state): State<Provider>,
    headers: HeaderMap,
    AxumJson(body): AxumJson<Value>,
) -> (StatusCode, AxumJson<Value>) {
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let reply_error = |status: StatusCode, text: &str| {
        (
            status,
            AxumJson(json!({"error": {"message": text, "type": "invalid_request_error"}})),
        )
    };
    if model == "error-401" {
        return reply_error(StatusCode::UNAUTHORIZED, "bad key");
    }
    if model == "error-429" {
        return reply_error(StatusCode::TOO_MANY_REQUESTS, "slow down");
    }
    if model == "slow" {
        tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
    }
    let headers_ok = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("application/json"))
        && headers
            .get("accept")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("application/json"));
    let keys_ok = body.as_object().is_some_and(|o| {
        o.keys()
            .all(|k| ["model", "messages", "temperature", "max_tokens"].contains(&k.as_str()))
    });
    let messages_ok = body
        .get("messages")
        .and_then(Value::as_array)
        .is_some_and(|list| {
            !list.is_empty()
                && list.iter().all(|m| {
                    m.as_object().is_some_and(|o| {
                        o.get("role")
                            .and_then(Value::as_str)
                            .is_some_and(|r| matches!(r, "system" | "user" | "assistant"))
                            && o.contains_key("content")
                    })
                })
        });
    let fields_ok = headers_ok
        && keys_ok
        && messages_ok
        && !model.is_empty()
        && body.get("temperature").and_then(Value::as_f64).is_some()
        && body.get("max_tokens").and_then(Value::as_u64).is_some();
    let auth_ok = state
        .auth
        .as_ref()
        .is_none_or(|want| auth.as_deref() == Some(want.as_str()));
    if !fields_ok || !auth_ok {
        return reply_error(StatusCode::BAD_REQUEST, "refused by the stand-in");
    }
    state
        .seen
        .lock()
        .expect("seen")
        .push(json!({"auth": auth, "model": model, "body": body.clone()}));
    let mut text = String::new();
    if let Some(messages) = body.get("messages").and_then(Value::as_array) {
        for message in messages {
            match message.get("content") {
                Some(Value::String(s)) => {
                    text.push_str(s);
                    text.push('\n');
                }
                Some(Value::Array(parts)) => {
                    for part in parts {
                        if part.get("type").and_then(Value::as_str) == Some("text")
                            && let Some(t) = part.get("text").and_then(Value::as_str)
                        {
                            text.push_str(t);
                            text.push('\n');
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let content = if text.contains("You read receipts") {
        json!({
            "vendor": "Example Shop",
            "date": "2026-03-02",
            "total": "42.50",
            "tax": 8.50,
            "subtotal": "34.00",
            "currency": "eur",
            "items": [
                {"description": "Bread", "amount": "3.50"},
                {"description": "Cheese", "amount": 8.00}
            ]
        })
        .to_string()
    } else if text.contains("You summarize timesheets") {
        "Weekly summary: 2 entries.".to_owned()
    } else if text.contains("Return ONLY a JSON array") {
        r#"[{"project_id":1,"task_id":null,"notes":"Draft the annex","tags":"draft","billable":true},{"project_id":999,"task_id":null,"notes":"Wrong project","tags":"","billable":true}]"#.to_owned()
    } else if text.contains("Say Time Will Bill AI helper is connected.") {
        "Connected.".to_owned()
    } else {
        "Here is what I found.\n```json\n{\"actions\":[{\"type\":\"start_timer\",\"label\":\"Start timer on Acme\",\"payload\":{\"project_id\":1,\"notes\":\"From AI\"}},{\"type\":\"summary\",\"label\":\"Say hello\",\"payload\":{\"text\":\"All good\"}}]}\n```".to_owned()
    };
    (
        StatusCode::OK,
        AxumJson(json!({
            "id": "chatcmpl-test",
            "object": "chat.completion",
            "created": 1741569952,
            "model": model,
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": content},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
        })),
    )
}

async fn stand_in(app: &TestApp, auth: Option<&str>) -> Arc<Mutex<Vec<Value>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let state = Provider {
        seen: seen.clone(),
        auth: auth.map(str::to_owned),
    };
    let router = Router::new()
        .route("/v1/chat/completions", post(provider_reply))
        .with_state(state);
    app.stand_in(router).await;
    seen
}

#[tokio::test]
async fn the_ai_helper_is_off_until_the_office_turns_it_on() {
    let app = app().await;
    let member = app.member().await;
    let preview = member.get("/api/ai/context-preview").await;
    assert_eq!(preview.status, 503, "{}", preview.json);
    assert_eq!(preview.json["code"], "ai_disabled");
    assert_eq!(preview.json["error_code"], "ai_disabled");
    assert_eq!(preview.json["ok"], false);
    let chat = member
        .post("/api/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(chat.status, 503, "{}", chat.json);
    let confirm = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "summary", "payload": {"text": "x"}}}),
        )
        .await;
    assert_eq!(confirm.status, 503, "{}", confirm.json);
    let preview_v1 = member.get("/api/v1/ai/context-preview").await;
    assert_eq!(preview_v1.status, 503, "{}", preview_v1.json);
    assert_eq!(preview_v1.json["success"], false);
    // Deterministic suggestions and recent notes do not need the AI flag.
    let suggest = member.get("/api/ai/suggest").await;
    assert_eq!(suggest.status, 200, "{}", suggest.json);
    assert_eq!(suggest.json, json!({"ok": true, "suggestions": []}));
    let notes = member.get("/api/timer/notes-suggestions").await;
    assert_eq!(notes.status, 200, "{}", notes.json);
}

#[tokio::test]
async fn context_preview_needs_the_flag_and_shows_the_context() {
    let app = app().await;
    let member = app.member().await;
    let seed = seed_work(&app, member.user_id).await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-02",
        8,
        3600,
        "First pass",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-03",
        9,
        7200,
        "Second pass",
    )
    .await;
    configure(&app, "ollama", "", "", "").await;

    let reply = member.get("/api/ai/context-preview").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true);
    let provider = &reply.json["provider"];
    assert_eq!(provider["enabled"], true);
    assert_eq!(provider["provider"], "ollama");
    assert_eq!(provider["model"], "llama3.1");
    assert_eq!(provider["base_url"], "http://127.0.0.1:11434");
    assert_eq!(provider["api_key_set"], false);
    assert_eq!(provider["timeout_seconds"], 30);
    assert_eq!(provider["context_limit"], 40);
    assert_eq!(provider["routing_strategy"], Value::Null);
    let context = &reply.json["context"];
    assert_eq!(context["summary"]["recent_entry_count"], 2);
    assert_eq!(context["summary"]["recent_total_hours"], json!(3));
    assert_eq!(context["summary"]["open_task_count"], 1);
    assert_eq!(context["recent_entries"].as_array().unwrap().len(), 2);
    assert_eq!(context["recent_entries"][0]["duration_hours"], json!(2));
    assert_eq!(context["recent_entries"][0]["tags"], json!(["tag"]));
    assert_eq!(context["assigned_tasks"][0]["name"], "Design");
    assert_eq!(context["assigned_tasks"][0]["project_name"], "Acme work");
    assert_eq!(context["projects"][0]["client"], "Acme");
    assert_eq!(context["projects"][0]["actual_hours"], json!(3));
    // The full context has the deterministic suggestions; the preview keeps eight of each list.
    let built = app
        .read(move |r| {
            let user = twb_core::User::load(r, member.user_id)?
                .ok_or_else(|| twb_core::Error::not_found("no user"))?;
            twb_ai::context::build(r, &user, None, 40)
        })
        .await;
    assert_eq!(built.deterministic_suggestions.len(), 1);
    assert_eq!(built.deterministic_suggestions[0].kind, "pattern");
    assert_eq!(built.user.username, member.username);

    let key = app.api_key(&member, &["read:ai"]).await;
    let v1 = key.get("/api/v1/ai/context-preview").await;
    assert_eq!(v1.status, 200, "{}", v1.json);
    assert_eq!(v1.json["success"], true);
    let wrong_key = app.api_key(&member, &["read:users"]).await;
    let refused = wrong_key.get("/api/v1/ai/context-preview").await;
    assert_eq!(refused.status, 403, "{}", refused.json);
}

#[tokio::test]
async fn test_connection_and_chat_call_the_provider_with_the_old_request() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    configure(
        &app,
        "openai",
        "https://api.example.test",
        "gpt-test",
        "sk-test",
    )
    .await;
    let seen = stand_in(&app, Some("Bearer sk-test")).await;

    let tested = admin.post("/api/ai/test", json!({})).await;
    assert_eq!(tested.status, 200, "{}", tested.json);
    assert_eq!(tested.json["ok"], true);
    assert_eq!(tested.json["reply"], "Connected.");
    assert_eq!(tested.json["provider"]["provider"], "openai");
    // A member may not test the provider from settings.
    let refused = member.post("/api/ai/test", json!({})).await;
    assert_eq!(refused.status, 403, "{}", refused.json);

    let chat = member
        .post(
            "/api/ai/chat",
            json!({"prompt": "What next?", "history": [{"role": "user", "content": "hi"}]}),
        )
        .await;
    assert_eq!(chat.status, 200, "{}", chat.json);
    assert_eq!(chat.json["ok"], true);
    assert!(
        chat.json["reply"]
            .as_str()
            .unwrap()
            .contains("Here is what I found")
    );
    let actions = chat.json["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0]["type"], "start_timer");
    assert_eq!(actions[0]["label"], "Start timer on Acme");
    assert_eq!(actions[0]["payload"]["project_id"], 1);
    assert_eq!(
        chat.json["context_preview"]["summary"]["open_task_count"],
        0
    );
    assert_eq!(chat.json["provider"]["model"], "gpt-test");

    let calls = seen.lock().expect("seen").clone();
    assert!(calls.len() >= 2);
    let call = calls.last().unwrap();
    assert_eq!(call["auth"], "Bearer sk-test");
    assert_eq!(call["body"]["model"], "gpt-test");
    let messages = call["body"]["messages"].as_array().unwrap();
    assert!(messages.len() >= 4);
    assert!(
        messages[0]["content"]
            .as_str()
            .unwrap()
            .contains("Supported action types are create_time_entry")
    );
    assert!(
        messages[1]["content"]
            .as_str()
            .unwrap()
            .starts_with("Time Will Bill context:")
    );
    assert_eq!(messages[2], json!({"role": "user", "content": "hi"}));
    assert_eq!(messages.last().unwrap()["content"], "What next?");
    assert_eq!(call["body"]["max_tokens"], 700);
    assert_eq!(call["body"]["temperature"], json!(0.2));

    let key = app.api_key(&member, &["write:ai"]).await;
    let v1 = key
        .post("/api/v1/ai/chat", json!({"prompt": "What next?"}))
        .await;
    assert_eq!(v1.status, 200, "{}", v1.json);
    assert_eq!(v1.json["success"], true);
    let read_only = app.api_key(&member, &["read:ai"]).await;
    let refused_chat = read_only
        .post("/api/v1/ai/chat", json!({"prompt": "What next?"}))
        .await;
    assert_eq!(refused_chat.status, 403, "{}", refused_chat.json);
}

#[tokio::test]
async fn provider_errors_keep_their_status_and_codes() {
    let app = app().await;
    let member = app.member().await;
    configure(
        &app,
        "openai",
        "https://api.example.test",
        "error-401",
        "sk-test",
    )
    .await;
    let _seen = stand_in(&app, Some("Bearer sk-test")).await;
    let reply = member
        .post("/api/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(reply.status, 401, "{}", reply.json);
    assert_eq!(reply.json["code"], "ai_provider_error");
    assert_eq!(reply.json["error_code"], "ai_provider_error");

    configure(
        &app,
        "openai",
        "https://api.example.test",
        "error-429",
        "sk-test",
    )
    .await;
    let reply = member
        .post("/api/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(reply.status, 429, "{}", reply.json);
    assert_eq!(reply.json["code"], "ai_provider_error");

    configure(
        &app,
        "openai",
        "https://api.example.test",
        "slow",
        "sk-test",
    )
    .await;
    app.write(|tx| tx.set_setting("ai_timeout_seconds", "1"))
        .await;
    let reply = member
        .post("/api/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(reply.status, 504, "{}", reply.json);
    assert_eq!(reply.json["code"], "ai_timeout");
}

#[tokio::test]
async fn litellm_is_an_openai_compatible_address() {
    let app = app().await;
    let admin = app.admin().await;
    // No SDK: the office enters the proxy address and the model string it serves.
    configure(&app, "litellm", "", "", "").await;
    let missing = admin.post("/api/ai/test", json!({})).await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(missing.json["code"], "ai_not_configured");

    configure(
        &app,
        "litellm",
        "https://ai.example.test",
        "openai/gpt-4o-mini",
        "",
    )
    .await;
    let seen = stand_in(&app, None).await;
    let tested = admin.post("/api/ai/test", json!({})).await;
    assert_eq!(tested.status, 200, "{}", tested.json);
    assert_eq!(tested.json["reply"], "Connected.");
    assert_eq!(tested.json["provider"]["provider"], "litellm");
    let calls = seen.lock().expect("seen").clone();
    assert_eq!(calls[0]["body"]["model"], "openai/gpt-4o-mini");
    assert_eq!(calls[0]["auth"], Value::Null);
}

#[tokio::test]
async fn an_empty_prompt_and_a_missing_key_are_refused() {
    let app = app().await;
    let member = app.member().await;
    configure(&app, "openai", "https://api.example.test", "gpt-test", "").await;
    let no_key = member
        .post("/api/ai/chat", json!({"prompt": "Hello"}))
        .await;
    assert_eq!(no_key.status, 400, "{}", no_key.json);
    assert_eq!(no_key.json["code"], "ai_missing_api_key");

    configure(
        &app,
        "openai",
        "https://api.example.test",
        "gpt-test",
        "sk-test",
    )
    .await;
    let _seen = stand_in(&app, Some("Bearer sk-test")).await;
    let empty = member.post("/api/ai/chat", json!({"prompt": "   "})).await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert_eq!(empty.json["code"], "validation_error");
}

#[tokio::test]
async fn a_local_model_needs_the_private_addresses_setting() {
    let app = app().await;
    let admin = app.admin().await;
    configure(&app, "ollama", "", "", "").await;
    // The AI area's own call surfaces the private-address refusal; the chat area's door
    // reports the same refusal as an unreachable provider.
    let reply = admin.post("/api/ai/test", json!({})).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["code"], "private_address");
}

#[tokio::test]
async fn confirmed_actions_start_a_timer_and_create_an_entry() {
    let app = app().await;
    let member = app.member().await;
    seed_work(&app, member.user_id).await;
    configure(&app, "ollama", "", "", "").await;

    let created = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "create_time_entry", "payload": {
                "project_id": 1, "task_id": 1,
                "start_time": "2026-03-04T08:00:00Z", "end_time": "2026-03-04T09:30:00Z",
                "notes": "Manual from AI", "tags": "a,b", "billable": false
            }}}),
        )
        .await;
    assert_eq!(created.status, 200, "{}", created.json);
    assert_eq!(created.json["ok"], true);
    assert_eq!(created.json["type"], "create_time_entry");
    let entry = &created.json["entry"];
    assert_eq!(entry["project_id"], 1);
    assert_eq!(entry["task_id"], 1);
    assert_eq!(entry["duration_hours"], json!(1.5));
    assert_eq!(entry["notes"], "Manual from AI");
    assert_eq!(entry["tags"], json!(["a", "b"]));
    assert_eq!(entry["billable"], false);
    assert_eq!(entry["active"], false);

    let started = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "start_timer", "payload": {
                "project_id": 1, "task_id": 1, "notes": "From AI"
            }}}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["ok"], true);
    assert_eq!(started.json["type"], "start_timer");
    assert_eq!(started.json["timer"]["active"], true);
    assert_eq!(started.json["timer"]["project_id"], 1);
    let active: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND end_time IS NULL",
                [member.user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(active, 1);

    let summary = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "summary", "payload": {"text": "All good"}}}),
        )
        .await;
    assert_eq!(summary.status, 200, "{}", summary.json);
    assert_eq!(summary.json["summary"], "All good");
    // The API-key door adds success and keeps the old result.
    let key = app.api_key(&member, &["write:ai"]).await;
    let v1_summary = key
        .post(
            "/api/v1/ai/actions/confirm",
            json!({"action": {"type": "summary", "payload": {"text": "All good"}}}),
        )
        .await;
    assert_eq!(v1_summary.status, 200, "{}", v1_summary.json);
    assert_eq!(v1_summary.json["success"], true);
    assert_eq!(v1_summary.json["summary"], "All good");

    let unsupported = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "delete_everything"}}),
        )
        .await;
    assert_eq!(unsupported.status, 400, "{}", unsupported.json);
    assert_eq!(unsupported.json["code"], "unsupported_action");

    let no_project = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "start_timer", "payload": {}}}),
        )
        .await;
    assert_eq!(no_project.status, 400, "{}", no_project.json);
    assert_eq!(no_project.json["code"], "validation_error");

    let backwards = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "create_time_entry", "payload": {
                "project_id": 1, "start_time": "2026-03-04T10:00:00Z", "end_time": "2026-03-04T09:00:00Z"
            }}}),
        )
        .await;
    assert_eq!(backwards.status, 400, "{}", backwards.json);
    assert_eq!(
        backwards.json["error"],
        "End time must be after start time."
    );
}

#[tokio::test]
async fn confirmed_actions_need_access_to_the_project() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    seed_work(&app, member.user_id).await;
    configure(&app, "ollama", "", "", "").await;
    // The project has a member list that does not hold this person.
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO project_members (project_id, user_id, role) VALUES (1, ?1, 'member')",
            [admin.user_id],
        )?;
        Ok(())
    })
    .await;
    let refused = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "start_timer", "payload": {"project_id": 1}}}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    assert_eq!(refused.json["code"], "forbidden");
    let refused = member
        .post(
            "/api/ai/actions/confirm",
            json!({"action": {"type": "create_time_entry", "payload": {"project_id": 1}}}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
}

#[tokio::test]
async fn summarize_entries_checks_the_range_and_permission() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let seed = seed_work(&app, member.user_id).await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-02",
        8,
        7200,
        "Work A",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-03",
        9,
        3600,
        "Work B",
    )
    .await;
    configure(
        &app,
        "openai",
        "https://api.example.test",
        "gpt-test",
        "sk-test",
    )
    .await;
    let seen = stand_in(&app, Some("Bearer sk-test")).await;
    let key = app.api_key(&member, &["read:ai"]).await;

    let range = json!({"start": "2026-03-01T00:00:00Z", "end": "2026-03-04T23:59:59Z"});
    let reply = key
        .post(
            "/api/v1/ai/summarize-entries",
            json!({"date_range": range, "user_id": member.user_id}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["summary"], "Weekly summary: 2 entries.");
    assert_eq!(reply.json["entry_count"], 2);
    assert_eq!(reply.json["total_hours"], json!(3));
    assert_eq!(reply.json["user_id"], member.user_id);
    assert_eq!(reply.json["date_range"]["start"], "2026-03-01T00:00:00Z");
    assert_eq!(reply.json["date_range"]["end"], "2026-03-04T23:59:59Z");
    let calls = seen.lock().expect("seen").clone();
    let prompt = calls.last().unwrap()["body"]["messages"][1]["content"]
        .as_str()
        .unwrap();
    assert!(prompt.contains("Total hours: 3"));
    assert!(prompt.contains("- 2026-03-02: Acme work / Design, 2h — Work A"));
    assert!(prompt.contains("- 2026-03-03: Acme work / Design, 1h — Work B"));

    // Another person's entries need an administrator.
    let other = admin.user_id;
    let refused = key
        .post(
            "/api/v1/ai/summarize-entries",
            json!({"date_range": range, "user_id": other}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    assert_eq!(
        refused.json["error"],
        "You cannot summarize another user's entries."
    );
    let admin_key = app.api_key(&admin, &["read:ai"]).await;
    let allowed = admin_key
        .post(
            "/api/v1/ai/summarize-entries",
            json!({"date_range": range, "user_id": member.user_id}),
        )
        .await;
    assert_eq!(allowed.status, 200, "{}", allowed.json);
    assert_eq!(allowed.json["user_id"], member.user_id);

    let missing_end = key
        .post(
            "/api/v1/ai/summarize-entries",
            json!({"date_range": {"start": "2026-03-01T00:00:00Z"}}),
        )
        .await;
    assert_eq!(missing_end.status, 400, "{}", missing_end.json);
    assert_eq!(
        missing_end.json["error"],
        "date_range.start and date_range.end must be ISO datetimes."
    );
    let backwards = key
        .post(
            "/api/v1/ai/summarize-entries",
            json!({"date_range": {"start": "2026-03-05T00:00:00Z", "end": "2026-03-01T00:00:00Z"}}),
        )
        .await;
    assert_eq!(backwards.status, 400, "{}", backwards.json);
    let too_long = key
        .post(
            "/api/v1/ai/summarize-entries",
            json!({"date_range": {"start": "2025-01-01T00:00:00Z", "end": "2026-03-01T00:00:00Z"}}),
        )
        .await;
    assert_eq!(too_long.status, 400, "{}", too_long.json);
    assert_eq!(too_long.json["error"], "date_range cannot exceed 366 days.");
    let not_object = key
        .post("/api/v1/ai/summarize-entries", json!({"date_range": []}))
        .await;
    assert_eq!(not_object.status, 400, "{}", not_object.json);
    assert_eq!(
        not_object.json["error"],
        "date_range with start and end is required."
    );
}

#[tokio::test]
async fn suggest_returns_deterministic_and_rich_items() {
    let app = app().await;
    let member = app.member().await;
    let seed = seed_work(&app, member.user_id).await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-02",
        8,
        3600,
        "Write docs",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-03",
        9,
        7200,
        "Write docs more",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-04",
        8,
        1800,
        "Write docs today",
    )
    .await;
    configure(
        &app,
        "openai",
        "https://api.example.test",
        "gpt-test",
        "sk-test",
    )
    .await;
    let _seen = stand_in(&app, Some("Bearer sk-test")).await;

    let reply = member.get("/api/ai/suggest").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true);
    let items = reply.json["suggestions"].as_array().unwrap();
    let deterministic: Vec<&Value> = items
        .iter()
        .filter(|i| i["source"] == "deterministic")
        .collect();
    assert_eq!(deterministic.len(), 1);
    assert_eq!(deterministic[0]["project_id"], 1);
    assert_eq!(deterministic[0]["project_name"], "Acme work");
    assert_eq!(deterministic[0]["task_id"], 1);
    assert_eq!(deterministic[0]["task_name"], "Design");
    assert_eq!(deterministic[0]["notes"], "Write docs today");
    assert_eq!(deterministic[0]["tags"], "tag");
    assert_eq!(deterministic[0]["billable"], true);
    assert_eq!(deterministic[0]["confidence"], "low");

    let q = member.get("/api/ai/suggest?q=docs").await;
    assert_eq!(q.json["suggestions"].as_array().unwrap().len(), 1);
    let none = member.get("/api/ai/suggest?q=nothing-here").await;
    assert_eq!(none.json["suggestions"].as_array().unwrap().len(), 0);

    let rich = member.get("/api/ai/suggest?rich=yes").await;
    assert_eq!(rich.status, 200, "{}", rich.json);
    let items = rich.json["suggestions"].as_array().unwrap();
    let ai_item = items
        .iter()
        .find(|i| i["source"] == "ai")
        .expect("rich item");
    assert_eq!(ai_item["project_id"], 1);
    assert_eq!(ai_item["project_name"], "Acme work");
    assert_eq!(ai_item["task_id"], Value::Null);
    assert_eq!(ai_item["notes"], "Draft the annex");
    assert_eq!(ai_item["tags"], "draft");
    assert_eq!(ai_item["confidence"], "medium");
    // The project 999 item of the model was refused.
    assert!(!items.iter().any(|i| i["project_id"] == 999));

    // A provider error leaves the deterministic suggestions in place, as before.
    configure(
        &app,
        "openai",
        "https://api.example.test",
        "error-401",
        "sk-test",
    )
    .await;
    let fallback = member.get("/api/ai/suggest?rich=1").await;
    assert_eq!(fallback.status, 200, "{}", fallback.json);
    assert!(
        fallback.json["suggestions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["source"] == "deterministic")
    );
}

#[tokio::test]
async fn suggestions_cover_deadlines_time_of_day_and_project_keywords() {
    let app = app().await;
    let member = app.member().await;
    let seed = seed_work(&app, member.user_id).await;
    // A task due tomorrow and logged today: active_task leaves it out. Three busier pairs fill
    // the top three patterns, so the deadline is not deduplicated away.
    app.write(move |tx| {
        let now = tx.now();
        for (id, name) in [(3, "Busy three"), (4, "Busy four")] {
            tx.execute(
                "INSERT INTO tasks (id, project_id, name, status, priority, estimated_hours, due_date, created_by, created_at, updated_at)
                 VALUES (?1, 1, ?2, 'todo', 'medium', 10000, NULL, ?3, ?4, ?4)",
                params![id, name, member.user_id, now],
            )?;
        }
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, estimated_hours, due_date, created_by, created_at, updated_at)
             VALUES (2, 1, 'Urgent report', 'in_progress', 'urgent', 40000, '2026-03-05', ?1, ?2, ?2)",
            params![member.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (2, ?1, ?2)",
            params![member.user_id, now],
        )?;
        Ok(())
    })
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(2),
        "2026-03-04",
        10,
        3600,
        "Started the report",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-03",
        8,
        3600,
        "Design work",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-02",
        8,
        3600,
        "Design work two",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(3),
        "2026-03-02",
        9,
        3600,
        "Busy three work",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(3),
        "2026-03-03",
        9,
        3600,
        "Busy three more",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(4),
        "2026-03-02",
        17,
        3600,
        "Busy four work",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(4),
        "2026-03-03",
        17,
        3600,
        "Busy four more",
    )
    .await;

    let suggestions = app
        .read(move |r| twb_ai::suggest::get_time_entry_suggestions(r, member.user_id, 10))
        .await;
    let deadline = suggestions
        .iter()
        .find(|s| s.kind == "deadline")
        .expect("deadline");
    assert_eq!(deadline.task_id, Some(2));
    assert_eq!(deadline.urgency.as_deref(), Some("high"));
    assert_eq!(deadline.confidence, twb_core::Dec4::parse("0.9").unwrap());
    assert_eq!(deadline.reason, "Deadline in 1 days");
    assert_eq!(
        deadline.suggested_duration,
        twb_core::Dec4::from_int(4).unwrap()
    );
    let pattern = suggestions
        .iter()
        .find(|s| s.kind == "pattern" && s.task_id == Some(seed.task))
        .expect("pattern");
    assert_eq!(pattern.task_id, Some(seed.task));
    assert_eq!(pattern.confidence, twb_core::Dec4::parse("0.2").unwrap());
    assert_eq!(pattern.reason, "You've logged time here 2 times recently");
    assert_eq!(
        pattern.suggested_duration,
        twb_core::Dec4::from_int(1).unwrap()
    );
    // The entry at 10:00 UTC matches the 10:00 office hour.
    let time_pattern = suggestions
        .iter()
        .find(|s| s.kind == "time_pattern")
        .expect("time pattern");
    assert_eq!(
        time_pattern.reason,
        "You usually work on Acme work around this time"
    );

    let project = app
        .read(move |r| {
            twb_ai::suggest::get_project_suggestion(r, "Please rebuild the website", member.user_id)
        })
        .await
        .expect("project guess");
    assert_eq!(project.project_id, 1);
    assert_eq!(project.project_name, "Acme work");
    assert_eq!(project.confidence, twb_core::Dec4::parse("0.4").unwrap());
    assert_eq!(
        project.reason,
        "Keyword match with project name/description"
    );
    let none = app
        .read(move |r| twb_ai::suggest::get_project_suggestion(r, "zzzz qqqq", member.user_id))
        .await;
    assert!(none.is_none());
}

#[tokio::test]
async fn notes_suggestions_are_recent_unique_and_scoped_to_a_project() {
    let app = app().await;
    let member = app.member().await;
    let seed = seed_work(&app, member.user_id).await;
    entry(
        &app,
        member.user_id,
        seed.project,
        None,
        "2026-03-02",
        8,
        3600,
        "First pass through the annexes",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        None,
        "2026-03-03",
        9,
        3600,
        "first pass through the annexes",
    )
    .await;
    entry(
        &app,
        member.user_id,
        seed.project,
        None,
        "2026-03-03",
        10,
        3600,
        "  ",
    )
    .await;
    let reply = member
        .get("/api/timer/notes-suggestions?project_id=1")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true);
    assert_eq!(
        reply.json["suggestions"],
        json!(["first pass through the annexes"])
    );
    let all = member.get("/api/timer/notes-suggestions").await;
    assert_eq!(all.json["suggestions"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_receipt_is_read_by_the_chosen_ai_and_nothing_is_saved() {
    let app = app().await;
    let member = app.member().await;
    configure(
        &app,
        "openai",
        "https://api.example.test",
        "gpt-test",
        "sk-test",
    )
    .await;
    let seen = stand_in(&app, Some("Bearer sk-test")).await;

    let reply = member
        .post(
            "/api/v1/ai/read-receipt",
            json!({"text": "Example Shop\nBread 3.50\nCheese 8.00\nTOTAL 42.50"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["source"], "ai");
    let data = &reply.json["receipt_data"];
    assert_eq!(data["vendor"], "Example Shop");
    assert_eq!(data["date"], "2026-03-02");
    assert_eq!(data["total"], json!(42.5));
    assert_eq!(data["tax"], json!(8.5));
    assert_eq!(data["subtotal"], json!(34));
    assert_eq!(data["currency"], "EUR");
    assert_eq!(data["items"].as_array().unwrap().len(), 2);
    assert_eq!(data["items"][0]["description"], "Bread");
    assert_eq!(data["items"][0]["amount"], json!(3.5));
    let suggestions = &reply.json["suggestions"];
    assert_eq!(suggestions["vendor"], "Example Shop");
    assert_eq!(suggestions["title"], "Receipt from Example Shop");
    assert_eq!(suggestions["amount"], json!(42.5));
    assert_eq!(suggestions["tax_amount"], json!(8.5));
    assert_eq!(suggestions["expense_date"], "2026-03-02");
    assert_eq!(suggestions["currency_code"], "EUR");

    // A picture goes as an image data URL to the provider.
    let boundary = "----twbaiboundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"receipt_file\"; filename=\"receipt.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(b"\x89PNG\r\n\x1a\nfake-receipt");
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let image = member
        .send(
            twb_core::axum::http::Method::POST,
            "/api/v1/ai/read-receipt",
            &format!("multipart/form-data; boundary={boundary}"),
            body.clone(),
        )
        .await;
    assert_eq!(image.status, 200, "{}", image.json);
    let calls = seen.lock().expect("seen").clone();
    let last = calls.last().unwrap();
    let content = last["body"]["messages"][1]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "text");
    let url = content[1]["image_url"]["url"].as_str().unwrap();
    assert!(url.starts_with("data:image/png;base64,"));

    // A PDF cannot be sent as a picture.
    let pdf = member
        .send(
            twb_core::axum::http::Method::POST,
            "/api/v1/ai/read-receipt",
            &format!("multipart/form-data; boundary={boundary}"),
            {
                let mut b = Vec::new();
                b.extend_from_slice(
                    format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"receipt_file\"; filename=\"receipt.pdf\"\r\nContent-Type: application/pdf\r\n\r\n"
                    )
                    .as_bytes(),
                );
                b.extend_from_slice(b"%PDF-1.4 fake");
                b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
                b
            },
        )
        .await;
    assert_eq!(pdf.status, 400, "{}", pdf.json);

    let empty = member
        .post("/api/v1/ai/read-receipt", json!({"text": " "}))
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);

    // Nothing was saved by reading.
    let expenses: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM expenses", [], |x| x.get(0))?))
        .await;
    assert_eq!(expenses, 0);
}

#[tokio::test]
async fn receipt_reading_needs_the_ai_helper() {
    let app = app().await;
    let member = app.member().await;
    let reply = member
        .post("/api/v1/ai/read-receipt", json!({"text": "Shop"}))
        .await;
    assert_eq!(reply.status, 503, "{}", reply.json);
    assert_eq!(reply.json["code"], "ai_disabled");
}

#[tokio::test]
async fn the_categorizer_and_reply_parsers_keep_the_old_rules() {
    let text = twb_ai::categorize::categorize_time_entry(
        Some("Fix code bug in the API"),
        Some("Website"),
        None,
    );
    assert_eq!(text.category, "development");
    assert_eq!(text.confidence, twb_core::Dec4::parse("1").unwrap());
    assert!(text.all_matches["development"] >= 3);

    let none = twb_ai::categorize::categorize_time_entry(Some("xyz"), None, None);
    assert_eq!(none.category, "uncategorized");
    assert_eq!(none.confidence, twb_core::Dec4::ZERO);

    let batch = twb_ai::categorize::auto_categorize_batch(&[
        twb_ai::categorize::EntryText {
            entry_id: 7,
            notes: Some("Write the docs".into()),
            ..Default::default()
        },
        twb_ai::categorize::EntryText {
            entry_id: 8,
            notes: Some("Support ticket from client".into()),
            ..Default::default()
        },
    ]);
    assert_eq!(batch[&7].category, "documentation");
    assert_eq!(batch[&8].category, "support");

    let score =
        twb_ai::categorize::calculate_match_score("design review", "Design review", None).unwrap();
    assert_eq!(score, twb_core::Dec4::parse("1").unwrap());
    let zero = twb_ai::categorize::calculate_match_score("write docs", "Website", None).unwrap();
    assert_eq!(zero, twb_core::Dec4::ZERO);

    let actions = twb_ai::llm::extract_actions(
        "Here.\n```json\n{\"actions\":[{\"type\":\"create_time_entry\",\"label\":\"Add\",\"payload\":{\"project_id\":2}}]}\n```",
    );
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].kind, "create_time_entry");
    assert_eq!(actions[0].label.as_deref(), Some("Add"));
    assert!(twb_ai::llm::extract_actions("no actions here").is_empty());

    let items = twb_ai::llm::parse_suggestion_array(
        "Sure: ```json\n[{\"project_id\":1,\"notes\":\"x\"}, 5]\n```",
    );
    assert_eq!(items.len(), 1);
    assert!(twb_ai::llm::parse_suggestion_array("nothing").is_empty());

    assert_eq!(
        twb_ai::llm::event_category_for_event_name("$pageview"),
        "analytics"
    );
    assert_eq!(
        twb_ai::llm::event_category_for_event_name("timer.started"),
        "timer"
    );
    assert_eq!(
        twb_ai::llm::event_category_for_event_name("plain"),
        "general"
    );
    assert!(twb_ai::llm::parse_datetime(Some(&json!("2026-03-04T10:00:00Z"))).is_some());
    assert!(twb_ai::llm::parse_datetime(Some(&json!("2026-03-04"))).is_some());
    assert!(twb_ai::llm::parse_datetime(Some(&json!("not a date"))).is_none());
    assert_eq!(twb_ai::llm::int_or_none(Some(&json!("12"))), Some(12));
    assert_eq!(twb_ai::llm::int_or_none(Some(&json!(""))), None);
    assert_eq!(
        twb_ai::llm::extract_actions("```json\n{\"actions\": []}\n```").len(),
        0
    );
    assert_eq!(
        twb_ai::suggest::confidence_label(twb_core::Dec4::parse("0.7").unwrap()),
        "high"
    );
    assert_eq!(
        twb_ai::suggest::confidence_label(twb_core::Dec4::parse("0.4").unwrap()),
        "medium"
    );
    assert_eq!(
        twb_ai::suggest::confidence_label(twb_core::Dec4::parse("0.39").unwrap()),
        "low"
    );
}

#[tokio::test]
async fn categorization_helpers_find_projects_tasks_and_user_patterns() {
    let app = app().await;
    let member = app.member().await;
    let seed = seed_work(&app, member.user_id).await;
    entry(
        &app,
        member.user_id,
        seed.project,
        Some(seed.task),
        "2026-03-02",
        8,
        3600,
        "Fix code bug",
    )
    .await;

    let project = app
        .read(move |r| {
            twb_ai::categorize::suggest_project_for_entry(r, "website redesign", member.user_id)
        })
        .await
        .expect("project guess");
    assert_eq!(project.project_id, 1);
    assert!(project.confidence > twb_core::Dec4::parse("0.3").unwrap());

    let task = app
        .read(move |r| twb_ai::categorize::suggest_task_for_entry(r, "design review", seed.project))
        .await
        .expect("task guess");
    assert_eq!(task.task_id, 1);

    let learned = app
        .read(move |r| twb_ai::categorize::learn_from_user_patterns(r, member.user_id))
        .await;
    assert_eq!(learned.category_distribution["development"], 1);
    assert_eq!(learned.project_categories["1"], "development");
}

#[tokio::test]
async fn receipt_reply_parsing_takes_fenced_json_and_stays_a_guess() {
    let data = twb_ai::receipt::parse_reply(
        "Here is the receipt:\n```json\n{\"vendor\":\"  Café X \",\"date\":\"04/03/2026\",\"total\":\"12,50\",\"currency\":\"eur\",\"items\":[{\"description\":\"Tea\",\"amount\":2.5},{\"bad\":1}]}\n```",
    );
    assert_eq!(data.vendor.as_deref(), Some("Café X"));
    assert_eq!(
        data.date,
        Some(twb_core::Date::parse("2026-03-04").unwrap())
    );
    assert_eq!(data.total, Some(twb_core::Dec4::parse("12.5").unwrap()));
    assert_eq!(data.currency, "EUR");
    assert_eq!(data.items.len(), 1);
    assert_eq!(data.items[0].description, "Tea");
    let empty = twb_ai::receipt::parse_reply("no json");
    assert_eq!(empty.vendor, None);
    assert_eq!(empty.currency, "EUR");
}

#[tokio::test]
async fn the_ai_settings_page_is_office_only() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let admin_read = admin.get("/api/v1/settings/ai").await;
    assert_eq!(admin_read.status, 200, "{}", admin_read.json);
    assert_eq!(admin_read.json["ai_enabled"], false);
    assert!(matches!(
        admin_read.json["ai_provider"].as_str(),
        Some("") | Some("ollama")
    ));
    assert_eq!(admin_read.json["ai_api_key"], "");
    let refused = member.get("/api/v1/settings/ai").await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    let saved = admin
        .put(
            "/api/v1/settings/ai",
            json!({"ai_enabled": true, "ai_provider": "openai", "ai_api_key": "sk-sealed"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    // A secret is never sent back.
    assert_eq!(saved.json["ai_api_key"], "");
    let secret = app.read(|r| r.secret_setting("ai_api_key")).await;
    assert_eq!(secret, "sk-sealed");
}
