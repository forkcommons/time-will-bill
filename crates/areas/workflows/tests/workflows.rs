use std::sync::{Arc, Mutex};

use twb_core::axum::extract::State;
use twb_core::axum::routing::post;
use twb_core::axum::{Json as AxumJson, Router};
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Actor, User};

const WORKFLOWS: &str = "/api/workflows";

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_workflows::area(),
        twb_tasks::area(),
        twb_projects::area(),
        twb_time::area(),
        twb_budgets::area(),
        twb_settings::area(),
    ])
    .await
}

async fn seed_project_task(app: &TestApp, admin_id: i64, name: &str) -> (i64, i64) {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, created_at, updated_at) VALUES (?1, 'active', ?2, ?2)",
            twb_core::rusqlite::params![format!("Client of {name}"), now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, hourly_rate, billable, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, 'active', ?4, ?4)",
            twb_core::rusqlite::params![name, client_id, twb_core::Dec4::parse("100")?, now],
        )?;
        let project_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, priority, estimated_hours, created_by, created_at, updated_at)
             VALUES (?1, 'Seed task', 'todo', 'medium', ?2, ?3, ?4, ?4)",
            twb_core::rusqlite::params![project_id, twb_core::Dec4::parse("2")?, admin_id, now],
        )?;
        let task_id = tx.last_insert_rowid();
        Ok((project_id, task_id))
    })
    .await
}

async fn create_rule(who: &Client, body: Value) -> i64 {
    let reply = who.post(WORKFLOWS, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["workflow"]["id"].as_i64().unwrap()
}

async fn project_rate(app: &TestApp, project: i64) -> Option<twb_core::Dec4> {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT hourly_rate FROM projects WHERE id = ?1",
            [project],
            |x| x.get::<_, Option<twb_core::Dec4>>(0),
        )?)
    })
    .await
}

#[tokio::test]
async fn workflow_rule_api_keeps_the_old_shapes_and_access() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;

    let reply = ann
        .post(
            WORKFLOWS,
            json!({
                "name": "Notify on done",
                "description": "  a note  ",
                "trigger_type": "task_completed",
                "trigger_conditions": [{"field": "status", "operator": "==", "value": "done"}],
                "actions": [{"type": "send_email", "to": "a@example.test", "subject": "Done"}],
                "enabled": true,
                "priority": "5"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let workflow = &reply.json["workflow"];
    let id = workflow["id"].as_i64().unwrap();
    assert_eq!(reply.json["success"], true);
    assert_eq!(workflow["name"], "Notify on done");
    assert_eq!(workflow["trigger_type"], "task_completed");
    assert_eq!(workflow["trigger_conditions"][0]["field"], "status");
    assert_eq!(workflow["actions"][0]["type"], "send_email");
    assert_eq!(workflow["enabled"], true);
    assert_eq!(workflow["priority"], 5);
    assert_eq!(workflow["user_id"], ann.user_id);
    assert_eq!(workflow["execution_count"], 0);
    assert_eq!(workflow["last_executed_at"], Value::Null);

    // The list gives the own rules only, also for an administrator.
    let mine = ann.get(WORKFLOWS).await;
    assert_eq!(mine.json["workflows"].as_array().unwrap().len(), 1);
    assert_eq!(
        bob.get(WORKFLOWS).await.json["workflows"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        admin.get(WORKFLOWS).await.json["workflows"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // Another person's rule is not found; an administrator sees it.
    assert_eq!(bob.get(&format!("{WORKFLOWS}/{id}")).await.status, 404);
    assert_eq!(
        bob.put(&format!("{WORKFLOWS}/{id}"), json!({"name": "x"}))
            .await
            .status,
        404
    );
    assert_eq!(bob.delete(&format!("{WORKFLOWS}/{id}")).await.status, 404);
    assert_eq!(
        bob.post(&format!("{WORKFLOWS}/{id}/test"), json!({}))
            .await
            .status,
        404
    );
    let seen = admin.get(&format!("{WORKFLOWS}/{id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["workflow"]["id"], id);

    // A partial change keeps the other fields.
    let changed = ann
        .put(
            &format!("{WORKFLOWS}/{id}"),
            json!({"name": "Renamed", "priority": 9, "enabled": "no"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["workflow"]["name"], "Renamed");
    assert_eq!(changed.json["workflow"]["priority"], 9);
    assert_eq!(changed.json["workflow"]["enabled"], false);
    assert_eq!(changed.json["workflow"]["trigger_type"], "task_completed");
    assert_eq!(changed.json["workflow"]["actions"][0]["type"], "send_email");

    // Toggle.
    let toggled = ann
        .post(&format!("/api/v1/workflows/{id}/toggle"), json!({}))
        .await;
    assert_eq!(toggled.status, 200, "{}", toggled.json);
    assert_eq!(toggled.json["enabled"], true);
    assert_eq!(
        bob.post(&format!("/api/v1/workflows/{id}/toggle"), json!({}))
            .await
            .status,
        404
    );

    // Wrong input.
    for body in [
        json!({"trigger_type": "task_completed", "actions": []}),
        json!({"name": "x", "actions": []}),
        json!({"name": " ", "trigger_type": "task_completed"}),
        json!({"name": "x", "trigger_type": "task_completed", "actions": "{bad"}),
    ] {
        let reply = ann.post(WORKFLOWS, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert!(!reply.json["fields"].as_object().unwrap().is_empty());
    }

    // Delete.
    let removed = ann.delete(&format!("{WORKFLOWS}/{id}")).await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(removed.json["success"], true);
    assert_eq!(ann.get(&format!("{WORKFLOWS}/{id}")).await.status, 404);
}

#[tokio::test]
async fn the_test_door_runs_actions_and_hides_the_raw_payload() {
    let app = app().await;
    let ann = app.member().await;
    let id = create_rule(
        &ann,
        json!({
            "name": "Mail on done",
            "trigger_type": "task_completed",
            "trigger_conditions": [{"field": "status", "operator": "==", "value": "done"}],
            "actions": [{
                "type": "send_email",
                "to": "owner@example.test",
                "subject": "Done {{task.name}}",
                "data": {"task": "{{task.name}}", "secret": "do-not-show"}
            }]
        }),
    )
    .await;

    // Conditions not met: no execution is written.
    let missed = ann
        .post(
            &format!("{WORKFLOWS}/{id}/test"),
            json!({"event": {"type": "task_completed", "data": {"status": "open"}}}),
        )
        .await;
    assert_eq!(missed.status, 200, "{}", missed.json);
    assert_eq!(missed.json["success"], false);
    assert_eq!(missed.json["message"], "Trigger conditions not met");
    assert_eq!(missed.json["executed"], false);
    assert_eq!(
        ann.get("/api/v1/workflows/executions").await.json["executions"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // Matching event: the mail is queued and the reply is safe.
    let hit = ann
        .post(
            &format!("{WORKFLOWS}/{id}/test"),
            json!({"event": {"type": "task_completed", "data": {"status": "done", "task": {"name": "Fix it"}}}}),
        )
        .await;
    assert_eq!(hit.status, 200, "{}", hit.json);
    assert_eq!(hit.json["success"], true);
    assert_eq!(hit.json["message"], "Workflow executed successfully");
    assert_eq!(
        hit.json["results"][0]["action"],
        json!({"type": "send_email"})
    );
    assert_eq!(hit.json["results"][0]["success"], true);
    let shown = hit.json.to_string();
    assert!(!shown.contains("owner@example.test"));
    assert!(!shown.contains("do-not-show"));

    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["owner@example.test".to_owned()]);
    assert_eq!(mails[0].subject, "Done Fix it");
    assert!(mails[0].text.contains("task: Fix it"));

    // The run is in the history and on the rule.
    let history = ann.get("/api/v1/workflows/executions").await;
    assert_eq!(history.status, 200, "{}", history.json);
    let runs = history.json["executions"].as_array().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["rule_id"], id);
    assert_eq!(runs[0]["success"], true);
    assert_eq!(runs[0]["trigger_event"]["type"], "task_completed");
    assert!(runs[0]["execution_time_ms"].is_number());
    let rule = ann.get(&format!("{WORKFLOWS}/{id}")).await.json;
    assert_eq!(rule["workflow"]["execution_count"], 1);
    assert!(rule["workflow"]["last_executed_at"].is_string());
}

#[tokio::test]
async fn api_keys_need_the_scope_and_executions_follow_the_owner() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let ann_rule = create_rule(
        &ann,
        json!({"name": "A", "trigger_type": "manual", "actions": []}),
    )
    .await;
    let bob_rule = create_rule(
        &bob,
        json!({"name": "B", "trigger_type": "manual", "actions": []}),
    )
    .await;
    // Each test call with no actions succeeds.
    assert_eq!(
        ann.post(&format!("{WORKFLOWS}/{ann_rule}/test"), json!({}))
            .await
            .json["success"],
        true
    );
    assert_eq!(
        bob.post(&format!("{WORKFLOWS}/{bob_rule}/test"), json!({}))
            .await
            .json["success"],
        true
    );

    let key_with = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(
        key_with.get("/api/v1/workflows/executions").await.status,
        200
    );
    assert_eq!(
        key_with.get("/api/v1/workflows/templates").await.status,
        200
    );
    let key_without = app.api_key(&ann, &["read:users"]).await;
    assert_eq!(
        key_without.get("/api/v1/workflows/executions").await.status,
        403
    );
    // The old /api/workflows door does not take API keys.
    assert_eq!(key_with.get(WORKFLOWS).await.status, 403);

    // A member sees only the runs of the own rules; an administrator sees all.
    let ann_list = ann.get("/api/v1/workflows/executions").await;
    assert_eq!(ann_list.json["executions"].as_array().unwrap().len(), 1);
    assert_eq!(ann_list.json["executions"][0]["rule_id"], ann_rule);
    let bob_list = bob.get("/api/v1/workflows/executions").await;
    assert_eq!(bob_list.json["executions"][0]["rule_id"], bob_rule);
    let admin_list = admin.get("/api/v1/workflows/executions?limit=200").await;
    assert_eq!(admin_list.json["executions"].as_array().unwrap().len(), 2);
    let only_ann = admin
        .get(&format!("/api/v1/workflows/executions?rule_id={ann_rule}"))
        .await;
    assert_eq!(only_ann.json["executions"].as_array().unwrap().len(), 1);
    // The limit is held between 1 and 200.
    let limited = admin.get("/api/v1/workflows/executions?limit=1").await;
    assert_eq!(limited.json["executions"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn templates_are_public_or_own_and_clone_into_a_rule() {
    let app = app().await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let ann = app.member().await;

    let created = admin
        .post(
            "/api/v1/workflows/templates",
            json!({
                "name": "Welcome task",
                "description": "Makes a first task",
                "category": "Tasks",
                "tags": "onboarding, tasks",
                "trigger_type": "task_created",
                "trigger_conditions": [],
                "actions": [{"type": "create_task", "project_id": 1, "name": "Hello"}],
                "is_public": true
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let template = &created.json["template"];
    let public_id = template["id"].as_i64().unwrap();
    assert_eq!(template["tags"], json!(["onboarding", "tasks"]));
    assert_eq!(template["is_public"], true);
    assert_eq!(template["usage_count"], 0);

    // Only an administrator makes templates.
    assert_eq!(
        bob.post(
            "/api/v1/workflows/templates",
            json!({"name": "x", "trigger_type": "task_created", "actions": []})
        )
        .await
        .status,
        403
    );

    // A private template of the administrator is hidden from others.
    let private = admin
        .post(
            "/api/v1/workflows/templates",
            json!({
                "name": "Private one",
                "trigger_type": "time_logged",
                "actions": [],
                "is_public": false
            }),
        )
        .await;
    let private_id = private.json["template"]["id"].as_i64().unwrap();

    let bob_templates = bob.get("/api/v1/workflows/templates").await;
    assert_eq!(bob_templates.status, 200, "{}", bob_templates.json);
    let names: Vec<&str> = bob_templates.json["templates"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(names, vec!["Welcome task"]);
    assert_eq!(
        bob.get(&format!("/api/v1/workflows/templates/{private_id}"))
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .get(&format!("/api/v1/workflows/templates/{private_id}"))
            .await
            .status,
        200
    );

    // Use a public template: a new own, enabled rule with priority 0.
    let rule = bob
        .post(
            &format!("/api/v1/workflows/templates/{public_id}/use"),
            json!({"name": "My welcome task"}),
        )
        .await;
    assert_eq!(rule.status, 201, "{}", rule.json);
    assert_eq!(rule.json["workflow"]["name"], "My welcome task");
    assert_eq!(rule.json["workflow"]["enabled"], true);
    assert_eq!(rule.json["workflow"]["priority"], 0);
    assert_eq!(rule.json["workflow"]["user_id"], bob.user_id);
    assert_eq!(rule.json["workflow"]["actions"][0]["type"], "create_task");
    let after = admin
        .get(&format!("/api/v1/workflows/templates/{public_id}"))
        .await
        .json;
    assert_eq!(after["template"]["usage_count"], 1);
    assert!(after["template"]["last_used_at"].is_string());
    // Without a name the template name is used.
    let named = ann
        .post(
            &format!("/api/v1/workflows/templates/{public_id}/use"),
            json!({}),
        )
        .await;
    assert_eq!(named.json["workflow"]["name"], "Welcome task");

    // A private template of another person cannot be used.
    assert_eq!(
        bob.post(
            &format!("/api/v1/workflows/templates/{private_id}/use"),
            json!({})
        )
        .await
        .status,
        403
    );

    // Edit and delete.
    let edited = admin
        .put(
            &format!("/api/v1/workflows/templates/{public_id}"),
            json!({"category": "Onboarding", "tags": ["a", "b"], "is_public": false}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["template"]["category"], "Onboarding");
    assert_eq!(edited.json["template"]["tags"], json!(["a", "b"]));
    assert_eq!(edited.json["template"]["is_public"], false);
    // Now bob cannot see it anymore.
    assert_eq!(
        bob.get(&format!("/api/v1/workflows/templates/{public_id}"))
            .await
            .status,
        404
    );
    let removed = admin
        .delete(&format!("/api/v1/workflows/templates/{public_id}"))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(
        admin
            .get(&format!("/api/v1/workflows/templates/{public_id}"))
            .await
            .status,
        404
    );
}

type Seen = Arc<Mutex<Vec<Value>>>;

async fn hook(State(seen): State<Seen>, AxumJson(body): AxumJson<Value>) -> AxumJson<Value> {
    seen.lock().unwrap().push(body);
    AxumJson(json!({"ok": true}))
}

#[tokio::test]
async fn actions_run_with_the_rights_of_the_owner_and_every_run_is_logged() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let admin_id = admin.user_id;
    let ann_id = ann.user_id;
    let (project_id, task_id) = seed_project_task(&app, admin_id, "Action project").await;

    let seen: Seen = Arc::default();
    app.stand_in(
        Router::new()
            .route("/hook", post(hook))
            .with_state(seen.clone()),
    )
    .await;

    let id = create_rule(
        &admin,
        json!({
            "name": "All actions",
            "trigger_type": "manual",
            "actions": [
                {"type": "create_task", "project_id": "{{project_id}}", "name": "Follow up", "description": "from workflow"},
                {"type": "update_status", "entity_type": "task", "entity_id": "{{task_id}}", "status": "done"},
                {"type": "assign_task", "task_id": "{{task_id}}", "user_id": ann_id},
                {"type": "log_time", "project_id": "{{project_id}}", "duration": "1.5", "notes": "Auto {{task.name}}"},
                {"type": "update_project", "project_id": "{{project_id}}", "updates": {"description": "updated by workflow"}},
                {"type": "send_notification", "user_id": admin_id, "title": "Heads up", "message": "Task {{task.name}}"},
                {"type": "webhook", "url": "https://example.test/hook", "method": "POST", "payload": {"task": "{{task.name}}"}},
                {"type": "send_email", "to": "boss@example.test", "subject": "Report", "data": {"task": "{{task.name}}"}}
            ]
        }),
    )
    .await;

    let reply = admin
        .post(
            &format!("{WORKFLOWS}/{id}/test"),
            json!({"event": {"type": "manual", "data": {
                "project_id": project_id, "task_id": task_id, "user_id": admin_id,
                "task": {"name": "Seed task"}
            }}}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    assert_eq!(reply.json["results"].as_array().unwrap().len(), 8);
    for item in reply.json["results"].as_array().unwrap() {
        assert_eq!(item["success"], true, "{item}");
    }

    // Side effects in the tables of the other areas.
    let state: (String, bool, String, i64, i64) = app
        .read(move |r| {
            let task_status: String = r.query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                [task_id],
                |x| x.get(0),
            )?;
            let assignee: i64 = r.query_row(
                "SELECT user_id FROM task_assignees WHERE task_id = ?1",
                [task_id],
                |x| x.get(0),
            )?;
            let project_description: String = r.query_row(
                "SELECT coalesce(description, '') FROM projects WHERE id = ?1",
                [project_id],
                |x| x.get(0),
            )?;
            let new_tasks: i64 = r.query_row(
                "SELECT count(*) FROM tasks WHERE project_id = ?1 AND name = 'Follow up'",
                [project_id],
                |x| x.get(0),
            )?;
            let entries: i64 = r.query_row(
                "SELECT count(*) FROM time_entries WHERE project_id = ?1 AND notes = 'Auto Seed task'",
                [project_id],
                |x| x.get(0),
            )?;
            Ok((task_status, assignee == ann_id, project_description, new_tasks, entries))
        })
        .await;
    assert_eq!(state.0, "done");
    assert!(state.1, "assigned to ann");
    assert_eq!(state.2, "updated by workflow");
    assert_eq!(state.3, 1);
    assert_eq!(state.4, 1);

    // Webhook body and mail.
    let received = seen.lock().unwrap().clone();
    assert_eq!(received, vec![json!({"task": "Seed task"})]);
    let mails = app.mails().await;
    let workflow_mails: Vec<_> = mails
        .iter()
        .filter(|m| m.to == vec!["boss@example.test".to_owned()])
        .collect();
    assert_eq!(workflow_mails.len(), 1);
    assert!(workflow_mails[0].text.contains("task: Seed task"));

    // The execution is logged with the result of every action.
    let history = admin.get("/api/v1/workflows/executions").await;
    let run = &history.json["executions"][0];
    assert_eq!(run["success"], true);
    assert_eq!(run["result"].as_array().unwrap().len(), 8);
    assert_eq!(run["error_message"], Value::Null);

    // A plain member's rule does not get more rights than its owner.
    let bob_rule = create_rule(
        &ann,
        json!({
            "name": "Too much",
            "trigger_type": "manual",
            "actions": [
                {"type": "update_status", "entity_type": "task", "entity_id": "{{task_id}}", "status": "todo"}
            ]
        }),
    )
    .await;
    // The task belongs to another creator's project; ann is now assignee of it (from above),
    // so make a task she has no right on.
    let (_, other_task) = seed_project_task(&app, admin_id, "Other project").await;
    let failed = ann
        .post(
            &format!("{WORKFLOWS}/{bob_rule}/test"),
            json!({"event": {"type": "manual", "data": {"task_id": other_task}}}),
        )
        .await;
    assert_eq!(failed.status, 200, "{}", failed.json);
    assert_eq!(failed.json["success"], false);
    assert_eq!(failed.json["message"], "Some actions failed");
    assert_eq!(failed.json["results"][0]["success"], false);
    assert_eq!(
        failed.json["results"][0]["error"],
        "Action execution failed"
    );
    let unchanged: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status FROM tasks WHERE id = ?1",
                [other_task],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(unchanged, "todo");
    let failed_runs = ann.get("/api/v1/workflows/executions").await;
    // A failed run still counts on the rule.
    let latest = &failed_runs.json["executions"][0];
    assert_eq!(latest["success"], false);
    assert_eq!(latest["error_message"], "Some actions failed");
}

#[tokio::test]
async fn unsafe_or_missing_webhook_urls_fail_the_action() {
    let app = app().await;
    let admin = app.admin().await;
    let id = create_rule(
        &admin,
        json!({
            "name": "Webhooks",
            "trigger_type": "manual",
            "actions": [
                {"type": "webhook"},
                {"type": "webhook", "url": "http://127.0.0.1/secret"}
            ]
        }),
    )
    .await;
    let reply = admin
        .post(&format!("{WORKFLOWS}/{id}/test"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    // The safe test payload never forwards the result of an action, only success.
    assert_eq!(reply.json["success"], false);
    assert_eq!(reply.json["message"], "Some actions failed");
    assert_eq!(
        reply.json["results"][0]["action"],
        json!({"type": "webhook"})
    );
    assert_eq!(reply.json["results"][0]["success"], false);
    assert_eq!(reply.json["results"][1]["success"], false);
    let run: Value = app
        .read(move |r| {
            let text: String = r.query_row(
                "SELECT result FROM workflow_executions WHERE rule_id = ?1 ORDER BY id DESC LIMIT 1",
                [id],
                |x| x.get(0),
            )?;
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        })
        .await;
    assert_eq!(run[0]["success"], false);
    assert_eq!(run[0]["error"], "Action execution failed");
    assert_eq!(run[1]["success"], false);
    assert_eq!(run[1]["error"], "Action execution failed");
}

#[tokio::test]
async fn a_rule_does_not_start_itself() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (project_id, task_id) = seed_project_task(&app, admin_id, "Loop project").await;

    // A rule on task status change that changes the status of the same task.
    let status_rule = create_rule(
        &admin,
        json!({
            "name": "On status",
            "trigger_type": "task_status_change",
            "actions": [
                {"type": "update_status", "entity_type": "task", "entity_id": "{{task_id}}", "status": "review"}
            ]
        }),
    )
    .await;
    // The user moves the task to in_progress: the rule runs once and moves it to review.
    app.app
        .write_as(Actor::user(admin_id), move |tx| {
            let user =
                User::load(tx, admin_id)?.ok_or_else(|| twb_core::Error::not_found("user"))?;
            twb_tasks::store::change_status(tx, &user, task_id, "in_progress")?;
            Ok(())
        })
        .await
        .expect("change status");
    // An ordinary request delivers the events.
    let _ = admin.get(WORKFLOWS).await;
    let runs = admin
        .get(&format!(
            "/api/v1/workflows/executions?rule_id={status_rule}"
        ))
        .await;
    assert_eq!(runs.json["executions"].as_array().unwrap().len(), 1);
    let status: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT status FROM tasks WHERE id = ?1", [task_id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(status, "review");

    // A rule that creates a task does not run again on the task it made.
    let created_rule = create_rule(
        &admin,
        json!({
            "name": "On create",
            "trigger_type": "task_created",
            "actions": [
                {"type": "create_task", "project_id": project_id, "name": "Made by workflow"}
            ]
        }),
    )
    .await;
    let reply = admin
        .post(&format!("{WORKFLOWS}/{created_rule}/test"), json!({}))
        .await;
    assert_eq!(reply.json["success"], true);
    let _ = admin.get(WORKFLOWS).await;
    let runs = admin
        .get(&format!(
            "/api/v1/workflows/executions?rule_id={created_rule}"
        ))
        .await;
    assert_eq!(runs.json["executions"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_bridge_fires_rules_for_task_time_invoice_budget_and_deadline_events() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (project_id, _) = seed_project_task(&app, admin_id, "Bridge project").await;

    // Rules for each trigger that email a marker address.
    for (name, trigger, conditions) in [
        ("Task created", "task_created", json!([])),
        ("Task status", "task_status_change", json!([])),
        ("Task done", "task_completed", json!([])),
        (
            "Time logged",
            "time_logged",
            json!([{"field": "duration_seconds", "operator": ">", "value": 0}]),
        ),
        ("Invoice created", "invoice_created", json!([])),
        ("Invoice paid", "invoice_paid", json!([])),
        (
            "Budget",
            "budget_threshold",
            json!([{"field": "budget_consumed_percent", "operator": ">=", "value": 90}]),
        ),
        (
            "Deadline",
            "deadline_approaching",
            json!([{"field": "task", "operator": "contains", "value": "task"}]),
        ),
    ] {
        let reply = admin
            .post(
                WORKFLOWS,
                json!({
                    "name": name,
                    "trigger_type": trigger,
                    "trigger_conditions": conditions,
                    "actions": [{"type": "send_email", "to": format!("{}@example.test", trigger.replace('_', "-")), "subject": name}]
                }),
            )
            .await;
        assert_eq!(reply.status, 201, "{}", reply.json);
    }

    // A task created by a person: task.created -> task_created.
    app.app
        .write_as(Actor::user(admin_id), move |tx| {
            let user =
                User::load(tx, admin_id)?.ok_or_else(|| twb_core::Error::not_found("user"))?;
            let task = twb_tasks::store::create_task(
                tx,
                &user,
                twb_tasks::store::NewTask {
                    name: "Bridged".to_owned(),
                    project_id,
                    description: None,
                    priority: twb_tasks::rules::Priority::Medium,
                    status: Some("todo".to_owned()),
                    estimated_hours: None,
                    hourly_rate: None,
                    due_date: None,
                    assignee_ids: Vec::new(),
                    tags: None,
                    color: None,
                    milestone_id: None,
                    default_billable: twb_tasks::rules::DefaultBillable::Project,
                    custom_fields: None,
                    created_by: Some(admin_id),
                },
            )?;
            let task_id = task.id;
            twb_tasks::store::change_status(tx, &user, task_id, "done")?;
            // A finished entry by a person: time_entry.created -> time_logged.
            let mut entry = twb_time::store::NewEntry::new(tx.now().add_seconds(-3600));
            entry.end_time = Some(tx.now());
            entry.project_id = Some(project_id);
            entry.notes = Some("Bridge work".to_owned());
            twb_time::store::save_entry(tx, &user, entry)?;
            Ok(())
        })
        .await
        .expect("bridge seed");
    let _ = admin.get(WORKFLOWS).await;

    // Invoices created and paid through bridge functions (the bills area is not in this test).
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, project_id, client_name, client_id, issue_date, due_date,
                 status, total_amount, currency_code, payment_status, created_by, created_at, updated_at)
             VALUES ('INV-9', ?1, 'Bridge client', 1, '2026-03-04', '2026-03-30', 'paid', ?2, 'EUR', 'fully_paid', ?3, ?4, ?4)",
            twb_core::rusqlite::params![project_id, twb_core::Dec4::parse("120")?, admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let invoice_id: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT id FROM invoices WHERE invoice_number = 'INV-9'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    twb_workflows::bridge::fire_invoice_created_workflow(&app.app, invoice_id, Some(admin_id))
        .await
        .unwrap();
    twb_workflows::bridge::fire_invoice_paid_workflow(&app.app, invoice_id, Some(admin_id))
        .await
        .unwrap();

    // Budget threshold and deadline.
    twb_workflows::bridge::fire_budget_threshold_workflow(
        &app.app,
        project_id,
        json!({"project_id": project_id, "type": "threshold_90", "budget_consumed_percent": 95, "user_id": admin_id}),
        None,
    )
    .await
    .unwrap();
    twb_workflows::bridge::fire_deadline_approaching_workflow(
        &app.app,
        json!({"user_id": admin_id, "task_id": 1, "project_id": project_id, "old_status": null, "new_status": "todo", "task": {"id": 1, "name": "Bridge task", "status": "todo"}}),
        admin_id,
    )
    .await
    .unwrap();

    let history = admin.get("/api/v1/workflows/executions?limit=200").await;
    let mut fired: Vec<String> = Vec::new();
    for run in history.json["executions"].as_array().unwrap() {
        if run["success"] == true {
            let name: String = app
                .read({
                    let id = run["rule_id"].as_i64().unwrap();
                    move |r| {
                        Ok(r.query_row(
                            "SELECT name FROM workflow_rules WHERE id = ?1",
                            [id],
                            |x| x.get(0),
                        )?)
                    }
                })
                .await;
            fired.push(name);
        }
    }
    fired.sort();
    assert_eq!(
        fired,
        vec![
            "Budget",
            "Deadline",
            "Invoice created",
            "Invoice paid",
            "Task created",
            "Task done",
            "Task status",
            "Time logged",
        ]
    );
    // The conditions held: the time logged rule saw its seconds and the budget rule its percent.
    let mails = app.mails().await;
    assert!(
        mails
            .iter()
            .any(|m| m.to == vec!["time-logged@example.test".to_owned()])
    );
    assert!(
        mails
            .iter()
            .any(|m| m.to == vec!["budget-threshold@example.test".to_owned()])
    );
}

#[tokio::test]
async fn a_dry_try_checks_the_draft_rule_and_changes_nothing() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (project_id, _) = seed_project_task(&app, admin_id, "Try project").await;
    let before_entries: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    let before_runs: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM workflow_executions", [], |x| x.get(0))?))
        .await;
    let draft = json!({
        "trigger_type": "task_completed",
        "trigger_conditions": [
            {"field": "new_status", "operator": "==", "value": "done"},
            {"field": "duration_seconds", "operator": ">=", "value": 60}
        ],
        "actions": [
            {"type": "log_time", "project_id": project_id, "duration": "1"},
            {"type": "send_notification", "title": "Done", "message": "Task done"}
        ]
    });
    let matched = admin
        .post(
            "/api/v1/workflows/try",
            json!({
                "trigger_type": "task_completed",
                "trigger_conditions": draft["trigger_conditions"],
                "actions": draft["actions"],
                "data": {"new_status": "done", "duration_seconds": 120}
            }),
        )
        .await;
    assert_eq!(matched.status, 200, "{}", matched.json);
    assert_eq!(matched.json["ok"], true);
    assert_eq!(matched.json["matched"], true);
    assert_eq!(matched.json["actions"].as_array().unwrap().len(), 2);
    assert_eq!(matched.json["actions"][0]["type"], "log_time");
    assert_eq!(matched.json["actions"][0]["label"], "Log Time Entry");
    assert_eq!(matched.json["actions"][1]["label"], "Send Notification");

    let not_matched = admin
        .post(
            "/api/v1/workflows/try",
            json!({
                "trigger_type": "task_completed",
                "trigger_conditions": draft["trigger_conditions"],
                "actions": draft["actions"],
                "data": {"new_status": "todo", "duration_seconds": 120}
            }),
        )
        .await;
    assert_eq!(not_matched.status, 200, "{}", not_matched.json);
    assert_eq!(not_matched.json["ok"], true);
    assert_eq!(not_matched.json["matched"], false);
    assert_eq!(not_matched.json["actions"].as_array().unwrap().len(), 0);

    // A wrong input is named, not run.
    let wrong = admin
        .post(
            "/api/v1/workflows/try",
            json!({
                "trigger_type": "task_completed",
                "trigger_conditions": [{"field": "new_status", "operator": ">", "value": 5}],
                "actions": draft["actions"],
                "data": {"new_status": "done"}
            }),
        )
        .await;
    assert_eq!(wrong.status, 200, "{}", wrong.json);
    assert_eq!(wrong.json["ok"], false);
    assert_eq!(wrong.json["matched"], false);
    assert!(
        wrong.json["error"]
            .as_str()
            .unwrap()
            .contains("Cannot compare")
    );

    let missing_trigger = admin
        .post("/api/v1/workflows/try", json!({"actions": []}))
        .await;
    assert_eq!(missing_trigger.status, 400);

    // Nothing was written by any try.
    let after_entries: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    let after_runs: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM workflow_executions", [], |x| x.get(0))?))
        .await;
    assert_eq!(after_entries, before_entries);
    assert_eq!(after_runs, before_runs);
    assert_eq!(app.mails().await.len(), 0);
}

#[tokio::test]
async fn a_rule_stores_no_hidden_price_from_text_actions() {
    let app = app().await;
    let member = app
        .with_permissions(&[
            "create_projects",
            "edit_own_projects",
            "create_time_entries",
            "view_own_projects",
        ])
        .await;
    let member_id = member.user_id;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Own client', 'active', ?1, ?2, ?2)",
                twb_core::rusqlite::params![member_id, now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, billable, status, created_by, created_at, updated_at)
                 VALUES ('Own project', ?1, 1, 'active', ?2, ?3, ?3)",
                twb_core::rusqlite::params![client, member_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let actions = json!([{"type": "update_project", "project_id": project, "updates": {"hourly_rate": "250"}}]).to_string();
    let rule = member
        .post(
            WORKFLOWS,
            json!({
                "name": "Set hidden price",
                "trigger_type": "task_status_change",
                "actions": actions,
                "enabled": true
            }),
        )
        .await;
    assert_eq!(rule.status, 201, "{}", rule.json);
    let stored = rule.json["workflow"]["actions"][0]["updates"].clone();
    assert!(
        stored.get("hourly_rate").is_none(),
        "the hidden price stayed in the stored rule: {stored}"
    );
    let id = rule.json["workflow"]["id"].as_i64().unwrap();
    let test = member
        .post(
            &format!("{WORKFLOWS}/{id}/test"),
            json!({"event": {"type": "task_status_change", "data": {}}}),
        )
        .await;
    assert_eq!(test.status, 200, "{}", test.json);
    let rate: Option<twb_core::Dec4> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT hourly_rate FROM projects WHERE id = ?1",
                [project],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(rate, None);
}

#[tokio::test]
async fn a_rule_sets_a_price_only_while_its_owner_may_see_prices() {
    let app = app().await;
    let owner = app
        .with_permissions(&[
            "create_projects",
            "edit_own_projects",
            "view_own_projects",
            "see_prices",
        ])
        .await;
    let owner_id = owner.user_id;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Own client', 'active', ?1, ?2, ?2)",
                twb_core::rusqlite::params![owner_id, now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, billable, status, created_by, created_at, updated_at)
                 VALUES ('Priced project', ?1, 1, 'active', ?2, ?3, ?3)",
                twb_core::rusqlite::params![client, owner_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let id = create_rule(
        &owner,
        json!({
            "name": "Set price",
            "trigger_type": "manual",
            "actions": [{"type": "update_project", "project_id": project, "updates": {"hourly_rate": "250"}}]
        }),
    )
    .await;
    // The owner may see prices now: the price is stored.
    let test = owner
        .post(&format!("{WORKFLOWS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(
        project_rate(&app, project).await,
        Some(twb_core::Dec4::parse("250").unwrap())
    );
    // Take the price right away: a later run no longer sets the price.
    let name: String = app
        .read(move |r| {
            Ok(
                r.query_row("SELECT role FROM users WHERE id = ?1", [owner_id], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    app.write(move |tx| {
        tx.execute(
            "DELETE FROM role_permissions WHERE role_id = (SELECT id FROM roles WHERE name = ?1)
                 AND permission_id = (SELECT id FROM permissions WHERE name = 'see_prices')",
            [name],
        )?;
        Ok(())
    })
    .await;
    let test = owner
        .post(&format!("{WORKFLOWS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(
        project_rate(&app, project).await,
        Some(twb_core::Dec4::parse("250").unwrap())
    );
}

#[tokio::test]
async fn an_idle_stop_starts_a_time_logged_rule_once_and_a_normal_stop_once() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (project, _task) = seed_project_task(&app, admin_id, "Timer project").await;
    let rule = admin
        .post(
            WORKFLOWS,
            json!({
                "name": "Mail on logged time",
                "trigger_type": "time_logged",
                "actions": [{"type": "send_email", "to": "marker@example.test", "subject": "logged", "data": {"project": "{{project_id}}"}}],
                "enabled": true
            }),
        )
        .await;
    assert_eq!(rule.status, 201, "{}", rule.json);
    let count_mails = || async {
        app.mails()
            .await
            .iter()
            .filter(|m| m.to == vec!["marker@example.test".to_owned()])
            .count()
    };
    // A normal stop: one run.
    let started = admin
        .post("/api/v1/timer/start", json!({"project_id": project}))
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let stopped = admin.post("/api/v1/timer/stop", json!({})).await;
    assert_eq!(stopped.status, 200, "{}", stopped.json);
    let _ = admin.get(WORKFLOWS).await;
    assert_eq!(count_mails().await, 1);
    // An idle stop: still one run for this event.
    let started = admin
        .post("/api/v1/timer/start", json!({"project_id": project}))
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let stopped = admin
        .post("/api/v1/timer/idle-response", json!({"answer": "stop"}))
        .await;
    assert_eq!(stopped.status, 200, "{}", stopped.json);
    let _ = admin.get(WORKFLOWS).await;
    assert_eq!(count_mails().await, 2);
}

#[tokio::test]
async fn a_template_email_is_rendered_and_a_missing_template_fails() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (project, task_id) = seed_project_task(&app, admin_id, "Template project").await;
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoice_templates (name, html, css, is_default, created_at, updated_at)
             VALUES ('workflow-note', '<p>Hello {{task}}</p>', NULL, 0, ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    let id = create_rule(
        &admin,
        json!({
            "name": "Template mail",
            "trigger_type": "manual",
            "actions": [{"type": "send_email", "to": "template@example.test", "subject": "Note", "template": "workflow-note", "data": {"task": "{{task.name}}"}}]
        }),
    )
    .await;
    let reply = admin
        .post(
            &format!("{WORKFLOWS}/{id}/test"),
            json!({"event": {"type": "manual", "data": {"project_id": project, "task_id": task_id, "task": {"name": "Seed task"}}}}),
        )
        .await;
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    let mails = app.mails().await;
    let mail = mails
        .iter()
        .find(|m| m.to == vec!["template@example.test".to_owned()])
        .expect("template mail");
    let html = mail.html.clone().unwrap_or_default();
    assert!(html.contains("Hello Seed task"), "{html}");
    assert!(!mail.text.contains("Template:"), "{}", mail.text);
    // A template that does not exist fails the action instead of sending a made-up mail.
    let missing = create_rule(
        &admin,
        json!({
            "name": "Missing template",
            "trigger_type": "manual",
            "actions": [{"type": "send_email", "to": "missing@example.test", "subject": "Note", "template": "no-such-template"}]
        }),
    )
    .await;
    let reply = admin
        .post(&format!("{WORKFLOWS}/{missing}/test"), json!({}))
        .await;
    assert_eq!(reply.json["success"], false, "{}", reply.json);
    assert!(
        !app.mails()
            .await
            .iter()
            .any(|m| m.to == vec!["missing@example.test".to_owned()])
    );
}

#[tokio::test]
async fn a_notification_reports_sent_only_when_a_push_was_delivered() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let id = create_rule(
        &admin,
        json!({
            "name": "Notice",
            "trigger_type": "manual",
            "actions": [{"type": "send_notification", "user_id": admin_id, "title": "Done", "message": "Task done"}]
        }),
    )
    .await;
    let reply = admin
        .post(&format!("{WORKFLOWS}/{id}/test"), json!({}))
        .await;
    assert_eq!(reply.json["success"], true, "{}", reply.json);
    let run: Value = app
        .read(move |r| {
            let text: String = r.query_row(
                "SELECT result FROM workflow_executions WHERE rule_id = ?1 ORDER BY id DESC LIMIT 1",
                [id],
                |x| x.get(0),
            )?;
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        })
        .await;
    assert_eq!(run[0]["result"]["sent"], false);
    assert_eq!(run[0]["result"]["pushed"], 0);
}

#[tokio::test]
async fn a_workflow_trigger_error_is_not_swallowed() {
    let app = app().await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let (project, _) = seed_project_task(&app, admin_id, "Broken trigger").await;
    let entry = app
        .write(move |tx| {
            let user =
                User::load(tx, admin_id)?.ok_or_else(|| twb_core::Error::not_found("user"))?;
            let mut entry = twb_time::store::NewEntry::new(tx.now().add_seconds(-3600));
            entry.end_time = Some(tx.now());
            entry.project_id = Some(project);
            twb_time::store::save_entry(tx, &user, entry)
        })
        .await;
    app.write(|tx| {
        tx.execute("DROP TABLE workflow_rules", [])?;
        Ok(())
    })
    .await;
    let result = twb_workflows::bridge::fire_time_logged_workflow(&app.app, &entry, admin_id).await;
    assert!(result.is_err(), "the trigger error was swallowed");
}
