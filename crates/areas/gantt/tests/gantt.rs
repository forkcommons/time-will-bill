//! The Gantt data: project and task bars, progress, colors, dependencies and who sees which projects.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

async fn world(app: &TestApp, admin_id: i64, ann_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, default_hourly_rate, status, billable, portal_enabled,
                 portal_issues_enabled, prepaid_reset_day, created_at, updated_at)
             VALUES (1, 'Acme', 1000000, 'active', 1, 1, 1, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        let projects = [
            (1, "Alpha", "#4F46E5", "active", admin_id, "2026-01-01T12:00:00Z"),
            (2, "Beta", "#12ab34", "active", admin_id, "2026-02-01T12:00:00Z"),
            (3, "Gamma", "blue", "active", admin_id, "2026-01-15T00:00:00Z"),
            (4, "Closed", "#000000", "completed", admin_id, "2026-01-01T00:00:00Z"),
            (5, "Ann's", "", "active", ann_id, "2026-02-20T00:00:00Z"),
            (6, "Time", "#111111", "active", admin_id, "2026-01-20T00:00:00Z"),
        ];
        for (id, name, color, status, created_by, created_at) in projects {
            tx.execute(
                "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, color, created_by,
                     created_at, updated_at)
                 VALUES (?1, ?2, 1, 1, 0, ?3, NULLIF(?4, ''), ?5, ?6, ?6)",
                params![id, name, status, color, created_by, created_at],
            )?;
        }
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, color, due_date, created_by,
                 created_at, updated_at)
             VALUES (1, 1, 'Design', 'done', 'medium', '#FF00aa', '2026-03-10', ?1, '2026-02-01T09:00:00Z', '2026-02-01T09:00:00Z')",
            [admin_id],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, color, due_date, created_by,
                 created_at, updated_at)
             VALUES (2, 1, 'Build', 'in_progress', 'medium', 'zzz', NULL, ?1, '2026-02-15T09:00:00Z', '2026-02-15T09:00:00Z')",
            [admin_id],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, color, due_date, created_by,
                 created_at, updated_at)
             VALUES (3, 3, 'Check', 'review', 'medium', NULL, '2026-01-20', ?1, '2026-01-10T09:00:00Z', '2026-01-10T09:00:00Z')",
            [admin_id],
        )?;
        tx.execute(
            "INSERT INTO task_dependencies (task_id, depends_on_id, dependency_type, created_at)
             VALUES (2, 1, 'finish_to_start', '2026-02-01T09:00:00Z')",
            [],
        )?;
        // Ann has a time entry on project 6, so that project is hers to see.
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 created_at, updated_at)
             VALUES (?1, 6, '2026-02-01', '2026-02-01T09:00:00Z', '2026-02-01T10:00:00Z', 3600,
                 '2026-02-01T10:00:00Z', '2026-02-01T10:00:00Z')",
            [ann_id],
        )?;
        Ok(())
    })
    .await;
}

fn item<'a>(data: &'a Value, id: &str) -> &'a Value {
    data["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap_or_else(|| panic!("no item {id} in {}", data["data"]))
}

#[tokio::test]
async fn the_chart_has_the_projects_and_tasks_with_their_dates_progress_and_colors() {
    let app = TestApp::new(vec![twb_gantt::area()]).await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id, ann.user_id).await;

    let reply = admin.get("/api/v1/gantt").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let body = &reply.json;
    assert_eq!(body["start_date"], "2025-12-04");
    assert_eq!(body["end_date"], "2026-06-02");
    let ids: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec![
            "project-1",
            "task-1",
            "task-2",
            "project-2",
            "project-3",
            "task-3",
            "project-5",
            "project-6"
        ]
    );

    let p1 = item(body, "project-1");
    assert_eq!(
        *p1,
        json!({
            "id": "project-1", "name": "Alpha", "start": "2026-02-01", "end": "2026-03-17",
            "progress": 50, "type": "project", "project_id": 1, "dependencies": [], "color": "4F46E5"
        })
    );
    let t1 = item(body, "task-1");
    assert_eq!(
        *t1,
        json!({
            "id": "task-1", "name": "Design", "start": "2026-03-03", "end": "2026-03-10",
            "progress": 100, "type": "task", "project_id": 1, "task_id": 1, "parent": "project-1",
            "dependencies": [], "status": "done", "color": "ff00aa"
        })
    );
    let t2 = item(body, "task-2");
    assert_eq!(t2["start"], "2026-02-15");
    assert_eq!(t2["end"], "2026-02-22");
    assert_eq!(t2["progress"], 50);
    assert_eq!(t2["status"], "in_progress");
    assert_eq!(t2["dependencies"], json!(["task-1"]));
    assert_eq!(t2["color"], "4F46E5");

    let p2 = item(body, "project-2");
    assert_eq!(p2["start"], "2026-02-01");
    assert_eq!(p2["end"], "2026-03-03");
    assert_eq!(p2["progress"], 0);
    assert_eq!(p2["color"], "12ab34");
    assert_eq!(p2["task_id"], Value::Null);

    let p3 = item(body, "project-3");
    assert_eq!(p3["start"], "2026-01-10");
    assert_eq!(p3["end"], "2026-01-27");
    assert_eq!(p3["progress"], 0);
    assert_eq!(p3["color"], "3b82f6");
    let t3 = item(body, "task-3");
    assert_eq!(t3["start"], "2026-01-13");
    assert_eq!(t3["end"], "2026-01-20");
    assert_eq!(t3["progress"], 75);
    assert_eq!(t3["color"], "3b82f6");

    assert_eq!(item(body, "project-5")["start"], "2026-02-20");
    assert_eq!(item(body, "project-5")["end"], "2026-03-22");
    assert_eq!(item(body, "project-5")["color"], "4F46E5");
    // The old session door gives the same answer.
    let old = admin.get("/api/gantt/data").await;
    assert_eq!(old.status, 200, "{}", old.json);
    assert_eq!(old.json, reply.json);
}

#[tokio::test]
async fn the_range_clamps_the_bars_and_bad_dates_are_refused() {
    let app = TestApp::new(vec![twb_gantt::area()]).await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id, ann.user_id).await;

    let reply = admin
        .get("/api/v1/gantt?start_date=2026-02-10&end_date=2026-02-20")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["start_date"], "2026-02-10");
    assert_eq!(reply.json["end_date"], "2026-02-20");
    let p2 = item(&reply.json, "project-2");
    assert_eq!(p2["start"], "2026-02-10");
    assert_eq!(p2["end"], "2026-02-20");
    let t2 = item(&reply.json, "task-2");
    assert_eq!(t2["start"], "2026-02-15");
    assert_eq!(t2["end"], "2026-02-20");
    let p5 = item(&reply.json, "project-5");
    assert_eq!(p5["start"], "2026-02-20");
    assert_eq!(p5["end"], "2026-02-20");

    for query in ["start_date=nextweek", "end_date=2026-13-01"] {
        let bad = admin.get(&format!("/api/v1/gantt?{query}")).await;
        assert_eq!(bad.status, 400, "{query}: {}", bad.json);
        assert_eq!(bad.json["code"], "validation_error");
    }
}

#[tokio::test]
async fn a_project_filter_shows_only_that_project_and_its_tasks() {
    let app = TestApp::new(vec![twb_gantt::area()]).await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id, ann.user_id).await;

    let reply = admin.get("/api/v1/gantt?project_id=1").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let ids: Vec<&str> = reply.json["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["project-1", "task-1", "task-2"]);

    let closed = admin.get("/api/v1/gantt?project_id=4").await;
    assert_eq!(closed.json["data"], json!([]));
}

#[tokio::test]
async fn a_person_without_view_projects_sees_own_and_logged_projects() {
    let app = TestApp::new(vec![twb_gantt::area()]).await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let manager = app.manager().await;
    world(&app, admin.user_id, ann.user_id).await;

    let mine = ann.get("/api/v1/gantt").await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    let project_ids: Vec<i64> = mine.json["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["type"] == "project")
        .map(|x| x["project_id"].as_i64().unwrap())
        .collect();
    assert_eq!(project_ids, vec![5, 6]);

    // A manager with view_projects sees them all.
    let all = manager.get("/api/v1/gantt").await;
    assert_eq!(all.status, 200, "{}", all.json);
    let project_ids: Vec<i64> = all.json["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["type"] == "project")
        .map(|x| x["project_id"].as_i64().unwrap())
        .collect();
    assert_eq!(project_ids, vec![1, 2, 3, 5, 6]);
}

#[tokio::test]
async fn the_api_key_needs_read_projects() {
    let app = TestApp::new(vec![twb_gantt::area()]).await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id, ann.user_id).await;
    let read = app.api_key(&admin, &["read:projects"]).await;
    let wrong = app.api_key(&admin, &["write:projects"]).await;
    let empty = app.api_key(&admin, &[]).await;

    assert_eq!(read.get("/api/v1/gantt").await.status, 200);
    assert_eq!(wrong.get("/api/v1/gantt").await.status, 403);
    assert_eq!(empty.get("/api/v1/gantt").await.status, 403);
    assert_eq!(app.anonymous().get("/api/v1/gantt").await.status, 401);
    assert_eq!(app.anonymous().get("/api/gantt/data").await.status, 401);
}

#[tokio::test]
async fn the_gantt_key_door_takes_read_projects_or_read_tasks() {
    let app = TestApp::new(vec![twb_gantt::area()]).await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id, ann.user_id).await;
    // The old route `@require_api_token(("read:projects", "read:tasks"))`: either scope opens it.
    let tasks = app.api_key(&admin, &["read:tasks"]).await;
    let both = app.api_key(&admin, &["read:tasks", "read:projects"]).await;
    let other = app.api_key(&admin, &["read:users"]).await;
    assert_eq!(tasks.get("/api/v1/gantt").await.status, 200);
    assert_eq!(both.get("/api/v1/gantt").await.status, 200);
    assert_eq!(other.get("/api/v1/gantt").await.status, 403);
}
