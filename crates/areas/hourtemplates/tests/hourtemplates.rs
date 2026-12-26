use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/time-entry-templates";

async fn app() -> TestApp {
    TestApp::new(vec![twb_hourtemplates::area()]).await
}

async fn new_template(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["template"].clone()
}

/// A client, a project and a task for the tests that name them.
async fn seed_project(app: &TestApp, who: &Client) -> (i64, i64) {
    let user = who.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_at, updated_at) VALUES ('Example Client', ?1, ?1)",
            [now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, created_at, updated_at)
             VALUES ('Harbour lease', ?1, 'active', ?2, ?2)",
            params![client_id, now],
        )?;
        let project_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, created_by, created_at, updated_at)
             VALUES (?1, 'Review annexes', ?2, ?3, ?3)",
            params![project_id, user, now],
        )?;
        let task_id = tx.last_insert_rowid();
        Ok((project_id, task_id))
    })
    .await
}

#[tokio::test]
async fn a_template_keeps_its_defaults_and_hours() {
    let app = app().await;
    let ann = app.member().await;
    let (project_id, task_id) = seed_project(&app, &ann).await;
    let created = new_template(
        &ann,
        json!({
            "name": "  Daily standup  ",
            "description": " Morning call ",
            "project_id": project_id,
            "task_id": task_id,
            "default_duration_minutes": 90,
            "default_notes": "  Standup notes  ",
            "tags": "meeting, daily",
            "billable": false
        }),
    )
    .await;
    assert_eq!(created["name"], "Daily standup");
    assert_eq!(created["description"], "Morning call");
    assert_eq!(created["project_id"], project_id);
    assert_eq!(created["project_name"], "Harbour lease");
    assert_eq!(created["task_id"], task_id);
    assert_eq!(created["task_name"], "Review annexes");
    assert_eq!(created["default_duration_minutes"], 90);
    assert_eq!(created["default_duration"], json!(1.5));
    assert_eq!(created["default_notes"], "Standup notes");
    assert_eq!(created["tags"], "meeting, daily");
    assert_eq!(created["billable"], false);
    assert_eq!(created["usage_count"], 0);
    assert_eq!(created["last_used_at"], Value::Null);

    // 40 minutes is two-thirds of an hour.
    let forty = new_template(
        &ann,
        json!({"name": "Review", "default_duration_minutes": 40}),
    )
    .await;
    assert_eq!(forty["default_duration"], json!(0.6667));

    let list = ann.get(BASE).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 2);
    assert_eq!(list.json["page"], 1);
    assert_eq!(list.json["per_page"], 50);
    assert_eq!(list.json["pagination"]["total"], 2);
    assert_eq!(list.json["pagination"]["pages"], 1);
    assert_eq!(list.json["pagination"]["has_next"], false);
    assert_eq!(list.json["pagination"]["has_prev"], false);
    assert_eq!(list.json["pagination"]["next_page"], Value::Null);
    assert_eq!(list.json["templates"], list.json["items"]);
    // Newest first.
    assert_eq!(list.json["items"][0]["name"], "Review");
    assert_eq!(list.json["items"][1]["name"], "Daily standup");

    let paged = ann.get(&format!("{BASE}?per_page=1&page=2")).await;
    assert_eq!(paged.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(paged.json["pagination"]["pages"], 2);
    assert_eq!(paged.json["pagination"]["has_next"], false);
    assert_eq!(paged.json["pagination"]["has_prev"], true);
    assert_eq!(paged.json["pagination"]["prev_page"], 1);

    let searched = ann.get(&format!("{BASE}?q=STANDUP")).await;
    assert_eq!(searched.json["total"], 1);
    assert_eq!(searched.json["items"][0]["name"], "Daily standup");
}

#[tokio::test]
async fn a_template_without_a_name_is_refused() {
    let app = app().await;
    let ann = app.member().await;
    let missing = ann
        .post(BASE, json!({"default_duration_minutes": 30}))
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(missing.json["fields"]["name"], "Template name is required");
    let blank = ann.post(BASE, json!({"name": "   "})).await;
    assert_eq!(blank.status, 400);
    assert_eq!(blank.json["fields"]["name"], "Template name is required");
}

#[tokio::test]
async fn a_template_name_is_unique_for_one_person() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    new_template(&ann, json!({"name": "Standup"})).await;
    let again = ann.post(BASE, json!({"name": "Standup"})).await;
    assert_eq!(again.status, 409, "{}", again.json);
    assert_eq!(again.json["error"], "Template \"Standup\" already exists");
    // Another person may use the same name.
    let other = bob.post(BASE, json!({"name": "Standup"})).await;
    assert_eq!(other.status, 201, "{}", other.json);
}

#[tokio::test]
async fn everyone_sees_only_their_own_templates() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let made = new_template(&ann, json!({"name": "Ann's work"})).await;
    let id = made["id"].as_i64().unwrap();
    assert_eq!(bob.get(BASE).await.json["total"], 0);
    assert_eq!(bob.get("/api/templates").await.json["templates"], json!([]));
    assert_eq!(bob.get(&format!("/api/templates/{id}")).await.status, 404);
    assert_eq!(
        bob.post(&format!("/api/templates/{id}/use"), json!({}))
            .await
            .status,
        404
    );
    // The old API v1 answers 403 for the template of another person.
    let other = bob.get(&format!("{BASE}/{id}")).await;
    assert_eq!(other.status, 403, "{}", other.json);
    assert_eq!(other.json["error"], "Access denied");
    assert_eq!(bob.delete(&format!("{BASE}/{id}")).await.status, 403);
    assert_eq!(
        bob.put(&format!("{BASE}/{id}"), json!({"name": "Mine now"}))
            .await
            .status,
        403
    );
    // Ann still has it.
    assert_eq!(
        ann.get(&format!("{BASE}/{id}")).await.json["template"]["name"],
        "Ann's work"
    );
}

#[tokio::test]
async fn using_a_template_counts_it_and_sets_last_used() {
    let app = app().await;
    let ann = app.member().await;
    let first = new_template(&ann, json!({"name": "First"})).await;
    let second = new_template(&ann, json!({"name": "Second"})).await;
    let first_id = first["id"].as_i64().unwrap();
    let second_id = second["id"].as_i64().unwrap();
    assert_eq!(
        ann.get("/api/templates").await.json["templates"][0]["name"],
        "Second"
    );

    app.set_now("2026-03-04T11:00:00Z");
    let used = ann
        .post(&format!("/api/templates/{first_id}/use"), json!({}))
        .await;
    assert_eq!(used.status, 200, "{}", used.json);
    assert_eq!(used.json["success"], true);
    assert_eq!(used.json["template"]["usage_count"], 1);
    assert_eq!(
        used.json["template"]["last_used_at"],
        "2026-03-04T11:00:00Z"
    );

    app.set_now("2026-03-04T12:00:00Z");
    let used_again = ann
        .post(&format!("/api/templates/{first_id}/use"), json!({}))
        .await;
    assert_eq!(used_again.json["template"]["usage_count"], 2);
    assert_eq!(
        used_again.json["template"]["last_used_at"],
        "2026-03-04T12:00:00Z"
    );
    // Most recently used first.
    let list = ann.get("/api/templates").await;
    assert_eq!(list.json["templates"][0]["name"], "First");
    assert_eq!(list.json["templates"][1]["name"], "Second");
    // The view of the second template is unchanged.
    assert_eq!(
        ann.get(&format!("/api/templates/{second_id}")).await.json["usage_count"],
        0
    );

    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, data)| name == "time_entry_template.used"
                && data["template_id"] == first_id)
    );
}

#[tokio::test]
async fn a_template_can_be_edited_and_then_deleted() {
    let app = app().await;
    let ann = app.member().await;
    let (project_id, task_id) = seed_project(&app, &ann).await;
    let made = new_template(
        &ann,
        json!({
            "name": "Daily",
            "project_id": project_id,
            "task_id": task_id,
            "default_duration_minutes": 60,
            "tags": "meeting"
        }),
    )
    .await;
    let id = made["id"].as_i64().unwrap();

    let changed = ann
        .put(
            &format!("{BASE}/{id}"),
            json!({"name": "Weekly", "default_duration_minutes": null, "tags": null, "billable": false}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["message"], "Template updated successfully");
    let template = &changed.json["template"];
    assert_eq!(template["name"], "Weekly");
    assert_eq!(template["default_duration_minutes"], Value::Null);
    assert_eq!(template["default_duration"], Value::Null);
    assert_eq!(template["tags"], Value::Null);
    assert_eq!(template["billable"], false);
    // Fields that were not sent stay.
    assert_eq!(template["project_id"], project_id);
    assert_eq!(template["task_id"], task_id);

    // PATCH works like PUT.
    let patched = ann
        .patch(
            &format!("{BASE}/{id}"),
            json!({"default_notes": "Bring notes"}),
        )
        .await;
    assert_eq!(patched.json["template"]["default_notes"], "Bring notes");

    // Another template with the same name is refused.
    new_template(&ann, json!({"name": "Standup"})).await;
    let clash = ann
        .put(&format!("{BASE}/{id}"), json!({"name": "Standup"}))
        .await;
    assert_eq!(clash.status, 409, "{}", clash.json);

    // An unknown project is refused.
    let bad = ann
        .put(&format!("{BASE}/{id}"), json!({"project_id": 999}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert_eq!(bad.json["fields"]["project_id"], "Project not found");

    let removed = ann.delete(&format!("{BASE}/{id}")).await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(removed.json["message"], "Template deleted successfully");
    assert_eq!(ann.get(&format!("{BASE}/{id}")).await.status, 404);
    assert_eq!(ann.get(BASE).await.json["total"], 1);
}

#[tokio::test]
async fn an_api_key_needs_the_time_entry_scope() {
    let app = app().await;
    let ann = app.member().await;
    let made = new_template(&ann, json!({"name": "Standup"})).await;
    let id = made["id"].as_i64().unwrap();

    let reader = app.api_key(&ann, &["read:time_entries"]).await;
    let list = reader.get(BASE).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(reader.get(&format!("{BASE}/{id}")).await.status, 200);
    let refused = reader.post(BASE, json!({"name": "Other"})).await;
    assert_eq!(refused.status, 403, "{}", refused.json);

    let writer = app.api_key(&ann, &["write:time_entries"]).await;
    let created = writer.post(BASE, json!({"name": "By key"})).await;
    assert_eq!(created.status, 201, "{}", created.json);

    // A key with another scope cannot open the door at all.
    let other = app.api_key(&ann, &["read:reports"]).await;
    assert_eq!(other.get(BASE).await.status, 403);
    // A signed-in person without a key uses the cookie door.
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
}

#[tokio::test]
async fn an_admin_may_change_the_template_of_another_person() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let made = new_template(&ann, json!({"name": "Ann's work"})).await;
    let id = made["id"].as_i64().unwrap();
    let seen = boss.get(&format!("{BASE}/{id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["template"]["name"], "Ann's work");
    let changed = boss
        .put(&format!("{BASE}/{id}"), json!({"name": "Ann's other work"}))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["template"]["user_id"], ann.user_id);
    assert_eq!(boss.delete(&format!("{BASE}/{id}")).await.status, 200);
    // The old screen door still only shows the own templates.
    assert_eq!(boss.get(&format!("/api/templates/{id}")).await.status, 404);
}

#[tokio::test]
async fn the_person_setting_hides_the_menu_switch() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let page = "/api/v1/settings/hourtemplates";
    assert_eq!(
        ann.get(page).await.json,
        json!({"ui_show_time_entry_templates": true})
    );
    let saved = ann
        .put(page, json!({"ui_show_time_entry_templates": false}))
        .await;
    assert_eq!(saved.json, json!({"ui_show_time_entry_templates": false}));
    assert_eq!(
        ann.get("/api/v1/me").await.json["settings"]["ui_show_time_entry_templates"],
        false
    );
    assert_eq!(
        bob.get(page).await.json["ui_show_time_entry_templates"],
        true
    );
}

#[tokio::test]
async fn a_switched_off_module_refuses_the_doors() {
    let app = app().await;
    let ann = app.member().await;
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["time_entry_templates"]"#))
        .await;
    let reply = ann.get(BASE).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    assert_eq!(reply.json["code"], "module_disabled");
}
