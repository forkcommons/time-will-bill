use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Actor, Change};

async fn app() -> TestApp {
    TestApp::new(vec![twb_activity::area()]).await
}

/// A row as a person writes it through `tx.log`: one audit row and one activity row.
async fn log(
    app: &TestApp,
    who: &Client,
    action: &'static str,
    entity: &'static str,
    id: i64,
    name: &str,
    description: Option<&str>,
) {
    let user = who.user_id;
    let name = name.to_owned();
    let description = description.map(str::to_owned);
    app.app
        .write_as(Actor::user(user), move |tx| {
            let mut change = Change::new(action, entity, id, name);
            if let Some(text) = description {
                change = change.describe(text);
            }
            tx.log(change)
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn the_list_shows_actions_and_one_person_sees_only_their_own() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    log(
        &app,
        &ann,
        "created",
        "project",
        1,
        "Alpha",
        Some("Created Alpha"),
    )
    .await;
    log(
        &app,
        &bob,
        "created",
        "project",
        2,
        "Beta",
        Some("Created Beta"),
    )
    .await;
    app.app
        .write(|tx| tx.log(Change::created("task", 3, "Nightly")))
        .await
        .unwrap();

    let mine = ann.get("/api/v1/activities").await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    assert_eq!(mine.json["total"], 1);
    assert_eq!(mine.json["activities"].as_array().unwrap().len(), 1);
    assert_eq!(mine.json["items"], mine.json["activities"]);
    assert_eq!(mine.json["activities"][0]["entity_name"], "Alpha");
    assert_eq!(mine.json["activities"][0]["description"], "Created Alpha");
    assert_eq!(mine.json["activities"][0]["username"], ann.username);
    assert_eq!(
        mine.json["activities"][0]["created_at"],
        "2026-03-04T10:00:00Z"
    );
    assert_eq!(mine.json["page"], 1);
    assert_eq!(mine.json["per_page"], 50);
    assert_eq!(mine.json["pages"], 1);
    assert_eq!(mine.json["has_next"], false);

    let theirs = bob.get("/api/v1/activities").await;
    assert_eq!(theirs.json["total"], 1);
    assert_eq!(theirs.json["activities"][0]["entity_id"], 2);

    let all = admin.get("/api/v1/activities").await;
    assert_eq!(all.json["total"], 2);
    let filtered = admin
        .get(&format!(
            "/api/v1/activities?user_id={}&entity_type=project&action=created",
            ann.user_id
        ))
        .await;
    assert_eq!(filtered.json["total"], 1);
    assert_eq!(filtered.json["activities"][0]["entity_id"], 1);
    let paged = admin.get("/api/v1/activities?limit=1&page=2").await;
    assert_eq!(paged.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(paged.json["has_prev"], true);
    let later = admin.get("/api/v1/activities?start_date=2026-03-05").await;
    assert_eq!(later.json["total"], 0);
    let until = admin.get("/api/v1/activities?end_date=2026-03-04").await;
    assert_eq!(until.json["total"], 2);

    let key = app.api_key(&ann, &["read:reports"]).await;
    let by_key = key.get("/api/v1/activities").await;
    assert_eq!(by_key.status, 200, "{}", by_key.json);
    assert_eq!(by_key.json["total"], 1);
    let wrong_key = app.api_key(&ann, &[]).await;
    assert_eq!(wrong_key.get("/api/v1/activities").await.status, 403);
    assert_eq!(app.anonymous().get("/api/v1/activities").await.status, 401);
}

#[tokio::test]
async fn audit_logs_need_the_permission_and_show_before_and_after() {
    let app = app().await;
    let ann = app.member().await;
    let member = app.member().await;
    let admin = app.admin().await;
    let viewer = app.with_permissions(&["view_audit_logs"]).await;
    let user = ann.user_id;
    app.app
        .write_as(Actor::user(user), move |tx| {
            tx.log(
                Change::updated("project", 7, "Alpha")
                    .before(&json!({"name": "Alpha", "cost_rate": 50, "hourly_rate": 90, "password": "x"}))
                    .after(&json!({"name": "Alpha 2", "cost_rate": 60, "hourly_rate": 100})),
            )
        })
        .await
        .unwrap();

    assert_eq!(member.get("/api/v1/audit-logs").await.status, 403);
    assert_eq!(member.get("/api/v1/audit-logs/status").await.status, 403);
    assert_eq!(member.get("/api/v1/audit-logs/filters").await.status, 403);
    assert_eq!(member.get("/api/v1/audit-logs/1").await.status, 403);

    // The test program set two office settings at the start; those are audit rows too.
    let listed = viewer.get("/api/v1/audit-logs?entity_type=project").await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["total"], 1);
    assert_eq!(listed.json["count"], 1);
    assert_eq!(listed.json["audit_logs"].as_array().unwrap().len(), 1);
    let row = &listed.json["audit_logs"][0];
    assert_eq!(row["action"], "updated");
    assert_eq!(row["entity_type"], "project");
    assert_eq!(row["entity_id"], 7);
    assert_eq!(row["entity_name"], "Alpha");
    assert_eq!(row["username"], ann.username);
    assert_eq!(row["full_old_state"]["password"], "[hidden]");
    assert_eq!(row["full_old_state"]["cost_rate"], Value::Null);
    assert_eq!(row["full_old_state"]["hourly_rate"], Value::Null);
    assert_eq!(row["full_new_state"]["name"], "Alpha 2");
    assert_eq!(row["full_new_state"]["cost_rate"], Value::Null);

    let filtered = viewer
        .get(&format!(
            "/api/v1/audit-logs?entity_type=project&entity_id=7&user_id={}&action=updated&days=7",
            ann.user_id
        ))
        .await;
    assert_eq!(filtered.json["total"], 1);
    assert_eq!(filtered.json["count"], 1);
    let none = viewer.get("/api/v1/audit-logs?action=deleted").await;
    assert_eq!(none.json["total"], 0);
    assert_eq!(none.json["count"], 0);

    let id = row["id"].as_i64().unwrap();
    let one = viewer.get(&format!("/api/v1/audit-logs/{id}")).await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(one.json["audit_log"]["entity_name"], "Alpha");
    assert_eq!(one.json["audit_log"]["full_new_state"]["name"], "Alpha 2");
    assert_eq!(viewer.get("/api/v1/audit-logs/9999").await.status, 404);

    let status = viewer.get("/api/v1/audit-logs/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["table_exists"], true);
    assert_eq!(status.json["enabled"], true);
    assert_eq!(status.json["total_logs"], 3);
    assert_eq!(status.json["recent_logs"].as_array().unwrap().len(), 3);

    let choices = viewer.get("/api/v1/audit-logs/filters").await;
    assert_eq!(choices.status, 200, "{}", choices.json);
    let types = choices.json["entity_types"].as_array().unwrap();
    assert!(types.contains(&json!("project")), "{}", choices.json);
    assert_eq!(choices.json["users"].as_array().unwrap().len(), 1);
    assert_eq!(choices.json["users"][0]["id"], ann.user_id);
    let ids = choices.json["entity_ids"].as_array().unwrap();
    assert!(ids.contains(&json!(7)), "{}", choices.json);
    assert_eq!(
        choices.json["actions"],
        json!(["created", "updated", "deleted"])
    );

    let history = viewer.get("/api/v1/audit-logs/entity/project/7").await;
    assert_eq!(history.status, 200, "{}", history.json);
    assert_eq!(history.json["total"], 1);
    assert_eq!(history.json["entity_name"], "Alpha");
    assert_eq!(history.json["audit_logs"].as_array().unwrap().len(), 1);
    let empty = viewer.get("/api/v1/audit-logs/entity/project/8").await;
    assert_eq!(empty.json["total"], 0);
    assert_eq!(empty.json["entity_name"], Value::Null);

    let admin_key = app.api_key(&admin, &["admin:all"]).await;
    assert_eq!(admin_key.get("/api/v1/audit-logs").await.status, 200);
    let wrong_key = app.api_key(&admin, &["read:reports"]).await;
    assert_eq!(wrong_key.get("/api/v1/audit-logs").await.status, 403);
}

#[tokio::test]
async fn an_old_audit_row_keeps_its_decoded_values() {
    let app = app().await;
    let admin = app.admin().await;
    let id = app
        .write(|tx| {
            tx.execute(
                "INSERT INTO audit_logs (user_id, entity_type, entity_id, entity_name, action, field_name,
                     old_value, new_value, entity_metadata, created_at)
                 VALUES (NULL, 'client', 5, 'Client', 'updated', 'name', '\"Old name\"', 'plain text',
                     '{\"client_id\": 5}', '2026-03-01T09:00:00Z')",
                [],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let reply = admin.get(&format!("/api/v1/audit-logs/{id}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let row = &reply.json["audit_log"];
    assert_eq!(row["field_name"], "name");
    assert_eq!(row["old_value"], "Old name");
    assert_eq!(row["new_value"], "plain text");
    assert_eq!(row["entity_metadata"], json!({"client_id": 5}));
    assert_eq!(row["display_name"], Value::Null);
    assert_eq!(
        twb_activity::store::decode_value(Some("{\"a\": 1}".into())).unwrap(),
        json!({"a": 1})
    );
    assert_eq!(
        twb_activity::store::decode_value(Some("no json".into())).unwrap(),
        json!("no json")
    );
}

#[tokio::test]
async fn the_feed_shows_everybody_and_respects_its_module() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    log(
        &app,
        &ann,
        "created",
        "project",
        1,
        "Alpha",
        Some("Created Alpha"),
    )
    .await;
    log(&app, &bob, "updated", "task", 2, "Beta", None).await;

    let feed = ann.get("/api/v1/activity").await;
    assert_eq!(feed.status, 200, "{}", feed.json);
    assert_eq!(feed.json["activities"].as_array().unwrap().len(), 2);
    assert_eq!(feed.json["items"], feed.json["activities"]);
    assert_eq!(feed.json["pagination"]["total"], 2);
    assert_eq!(feed.json["pagination"]["page"], 1);
    assert_eq!(feed.json["pagination"]["has_next"], false);
    assert_eq!(feed.json["pagination"]["has_prev"], false);
    let only = ann
        .get("/api/v1/activity?entity_type=project&action=created&start_date=2026-03-04&end_date=2026-03-04")
        .await;
    assert_eq!(only.json["total"], 1);
    let page = ann.get("/api/v1/activity?limit=1&page=2").await;
    assert_eq!(page.json["pagination"]["per_page"], 1);
    assert_eq!(page.json["pagination"]["pages"], 2);
    assert_eq!(page.json["pagination"]["has_prev"], true);

    let bad = ann.get("/api/v1/activity?start_date=yesterday").await;
    assert_eq!(bad.status, 400, "{}", bad.json);

    let filters = ann.get("/api/v1/activity/filters").await;
    assert_eq!(filters.status, 200, "{}", filters.json);
    assert_eq!(filters.json["entity_types"], json!(["project", "task"]));
    assert_eq!(filters.json["actions"], json!(["created", "updated"]));

    app.write(|tx| tx.set_setting("disabled_module_ids", "[\"activity_feed\"]"))
        .await;
    let off = ann.get("/api/v1/activity").await;
    assert_eq!(off.status, 403, "{}", off.json);
    assert_eq!(off.json["code"], "module_disabled");
    assert_eq!(ann.get("/api/v1/activity/filters").await.status, 403);
}

#[tokio::test]
async fn stats_and_timeline_count_the_last_days() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;

    app.set_now("2026-02-20T10:00:00Z");
    log(
        &app,
        &ann,
        "created",
        "invoice",
        1,
        "INV-1",
        Some("Sent invoice"),
    )
    .await;
    app.set_now("2026-03-01T10:00:00Z");
    log(
        &app,
        &bob,
        "created",
        "project",
        2,
        "Beta",
        Some("Created Beta"),
    )
    .await;
    app.set_now("2026-03-04T10:00:00Z");
    log(&app, &ann, "created", "project", 1, "Alpha", None).await;

    let week = admin.get("/api/v1/activities/stats").await;
    assert_eq!(week.status, 200, "{}", week.json);
    assert_eq!(week.json["total_activities"], 2);
    assert_eq!(week.json["entity_counts"], json!({"project": 2}));
    assert_eq!(week.json["action_counts"], json!({"created": 2}));
    assert_eq!(week.json["period_days"], 7);
    let users = week.json["user_activity"].as_array().unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[0]["count"], 1);
    let month = admin.get("/api/v1/activities/stats?days=30").await;
    assert_eq!(month.json["total_activities"], 3);
    assert_eq!(
        month.json["entity_counts"],
        json!({"invoice": 1, "project": 2})
    );

    let mine = ann.get("/api/v1/activities/stats").await;
    assert_eq!(mine.json["total_activities"], 1);
    assert_eq!(mine.json["entity_counts"], json!({"project": 1}));
    assert_eq!(mine.json["user_activity"], json!([]));

    let timeline = admin.get("/api/v1/activities/timeline").await;
    assert_eq!(timeline.status, 200, "{}", timeline.json);
    assert_eq!(timeline.json["success"], true);
    let rows = timeline.json["activities"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["type"], "project");
    assert_eq!(rows[0]["action"], "created");
    assert_eq!(rows[0]["description"], "Activity");
    assert_eq!(rows[0]["created_at"], "2026-03-04T10:00:00Z");
    assert_eq!(rows[1]["description"], "Created Beta");
    let own = ann.get("/api/v1/activities/timeline").await;
    assert_eq!(own.json["activities"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_activity_is_announced_for_live_screens() {
    let app = TestApp::new(vec![twb_goals::area(), twb_activity::area()]).await;
    let ann = app.member().await;
    let reply = ann
        .post("/api/v1/weekly-goals", json!({"target_hours": 40}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let events = app.events().await;
    let names: Vec<&str> = events.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"weekly_goal.created"), "{names:?}");
    assert!(names.contains(&"activity.created"), "{names:?}");
    let (_, payload) = events
        .iter()
        .find(|(name, _)| name == "activity.created")
        .unwrap();
    let last: i64 = app
        .read(|r| Ok(r.query_row("SELECT max(id) FROM activities", [], |x| x.get(0))?))
        .await;
    assert_eq!(payload["id"], last);
    let before = events.len();
    let _ = ann.get("/api/v1/activities").await;
    assert_eq!(app.events().await.len(), before);
}

#[tokio::test]
async fn the_person_setting_switches_the_feed_and_the_export_has_the_rows() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let mine = ann.get("/api/v1/settings/activity").await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    assert_eq!(mine.json["ui_show_activity_feed"], true);
    let saved = ann
        .put(
            "/api/v1/settings/activity",
            json!({"ui_show_activity_feed": false}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["ui_show_activity_feed"], false);
    assert_eq!(
        ann.get("/api/v1/settings/activity").await.json["ui_show_activity_feed"],
        false
    );
    assert_eq!(
        bob.get("/api/v1/settings/activity").await.json["ui_show_activity_feed"],
        true
    );

    log(
        &app,
        &ann,
        "created",
        "project",
        1,
        "Alpha",
        Some("Created Alpha"),
    )
    .await;
    log(&app, &ann, "deleted", "task", 2, "Beta", None).await;
    log(&app, &bob, "created", "project", 3, "Gamma", None).await;
    let uid = ann.user_id;
    let exported = app
        .read(move |r| twb_activity::store::export_of_user(r, uid))
        .await;
    assert_eq!(exported.len(), 2);
    assert_eq!(exported[0].action, "created");
    assert_eq!(exported[0].details.as_deref(), Some("Created Alpha"));
    assert_eq!(exported[1].action, "deleted");
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let admin = app.admin().await;
    for path in [
        "/api/v1/activities?start_date=nope",
        "/api/v1/activities?end_date=2026-99-99",
        "/api/v1/activities?user_id=abc",
        "/api/v1/activities?page=abc",
        "/api/v1/activity?start_date=nope",
    ] {
        let reply = admin.get(path).await;
        assert_eq!(reply.status, 400, "{path}: {}", reply.json);
    }
    assert_eq!(app.anonymous().get("/api/v1/activity").await.status, 401);
    let no_perm = app.member().await;
    assert_eq!(
        no_perm
            .get("/api/v1/audit-logs/entity/project/1")
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn pending_activities_are_owned_and_reviewed_through_the_store() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    let ann_id = ann.user_id;
    let start = twb_core::Instant::parse("2026-03-04T09:00:00Z").expect("instant");
    let queued = app
        .write(move |tx| {
            let first = twb_activity::store::queue_pending(
                tx,
                twb_activity::store::NewPendingActivity {
                    user_id: ann_id,
                    aw_bucket: Some("aw-watcher-window_host".to_owned()),
                    app_name: Some("Editor".to_owned()),
                    title: Some("main.rs".to_owned()),
                    url: None,
                    started_at: start,
                    duration_seconds: 600,
                    matched_rule_id: None,
                    suggested_project_id: None,
                    suggested_task_id: None,
                    suggested_billable: true,
                    external_uid: Some("uid-1".to_owned()),
                    notes: None,
                },
            )?;
            let duplicate = twb_activity::store::queue_pending(
                tx,
                twb_activity::store::NewPendingActivity {
                    user_id: ann_id,
                    aw_bucket: Some("aw-watcher-window_host".to_owned()),
                    app_name: Some("Editor".to_owned()),
                    title: Some("main.rs".to_owned()),
                    url: None,
                    started_at: start,
                    duration_seconds: 600,
                    matched_rule_id: None,
                    suggested_project_id: None,
                    suggested_task_id: None,
                    suggested_billable: true,
                    external_uid: Some("uid-1".to_owned()),
                    notes: None,
                },
            )?;
            Ok((first, duplicate))
        })
        .await;
    assert_eq!(queued, (true, false));
    let inbox = app
        .read(move |r| twb_activity::store::pending_inbox(r, ann_id))
        .await;
    assert_eq!(inbox.len(), 1);
    let pending_id = inbox[0].id;
    let owner = app
        .read(move |r| twb_core::User::load(r, ann_id))
        .await
        .expect("user");
    let stranger = app
        .read(move |r| twb_core::User::load(r, bob.user_id))
        .await
        .expect("user");
    let refused = app
        .app
        .write(move |tx| {
            twb_activity::store::set_pending_status(tx, &stranger, pending_id, "approved")
        })
        .await;
    assert!(refused.is_err());
    let owner_for_approve = owner.clone();
    let approved = app
        .app
        .write(move |tx| {
            twb_activity::store::set_pending_status(tx, &owner_for_approve, pending_id, "approved")
        })
        .await
        .expect("approved");
    assert_eq!(approved.status, "approved");
    let again = app
        .app
        .write(move |tx| {
            twb_activity::store::set_pending_status(tx, &owner, pending_id, "discarded")
        })
        .await;
    assert!(again.is_err());
    let admin_user = app
        .read(move |r| twb_core::User::load(r, admin.user_id))
        .await
        .expect("user");
    let _ = admin_user;
    app.app
        .write(move |tx| twb_activity::store::clear_pending_rule(tx, 99))
        .await
        .expect("clear");
}
