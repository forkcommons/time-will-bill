//! Repairs from review rev4: accented search, bulk status rules, complete-state columns.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

async fn world() -> (TestApp, twb_core::testing::Client, i64) {
    let app = TestApp::new(vec![twb_tasks::area()]).await;
    let admin = app.admin().await;
    let owner = admin.user_id;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, created_at, updated_at) VALUES ('Example Client', ?1, ?1)",
                [now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Harbour lease', ?1, 'active', ?2, ?3, ?3)",
                params![client, owner, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    (app, admin, project)
}

#[tokio::test]
async fn search_and_tag_filter_fold_accented_letters() {
    let (_app, admin, project) = world().await;
    let created = admin
        .post(
            "/api/v1/tasks",
            json!({"name": "Écrire le rapport", "project_id": project}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let described = admin
        .post(
            "/api/v1/tasks",
            json!({
                "name": "Other work",
                "description": "Écrire aussi",
                "project_id": project,
                "tags": "Été, urgent"
            }),
        )
        .await;
    assert_eq!(described.status, 201, "{}", described.json);

    for query in ["%C3%89crire", "%C3%A9crire"] {
        let reply = admin.get(&format!("/api/v1/tasks?q={query}")).await;
        assert_eq!(reply.status, 200, "{}", reply.json);
        assert_eq!(reply.json["total"], 2, "q={query}: {}", reply.json);
    }
    let tagged = admin.get("/api/v1/tasks?tags=%C3%A9t%C3%A9").await;
    assert_eq!(tagged.status, 200, "{}", tagged.json);
    assert_eq!(tagged.json["total"], 1, "{}", tagged.json);
    assert_eq!(tagged.json["items"][0]["name"], "Other work");
}

#[tokio::test]
async fn bulk_status_refuses_what_the_single_door_refuses() {
    let (_app, admin, project) = world().await;
    let first = admin
        .post(
            "/api/v1/tasks",
            json!({"name": "Finished work", "project_id": project, "status": "todo"}),
        )
        .await;
    let first_id = first.json["task"]["id"].as_i64().unwrap();
    let second = admin
        .post(
            "/api/v1/tasks",
            json!({"name": "Other finished work", "project_id": project}),
        )
        .await;
    let second_id = second.json["task"]["id"].as_i64().unwrap();
    for id in [first_id, second_id] {
        let done = admin
            .post(
                &format!("/api/v1/tasks/{id}/status"),
                json!({"status": "done"}),
            )
            .await;
        assert_eq!(done.status, 200, "{}", done.json);
    }

    let single = admin
        .post(
            &format!("/api/v1/tasks/{first_id}/status"),
            json!({"status": "cancelled"}),
        )
        .await;
    assert_eq!(single.status, 400, "{}", single.json);

    let bulk = admin
        .post(
            "/api/v1/tasks/bulk-status",
            json!({"task_ids": [second_id], "status": "cancelled"}),
        )
        .await;
    assert_eq!(bulk.status, 200, "{}", bulk.json);
    assert_eq!(bulk.json["updated"], 0);
    assert_eq!(bulk.json["skipped"], 1);
    let errors = bulk.json["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0]
            .as_str()
            .unwrap()
            .contains("Cannot cancel a completed task"),
        "{}",
        bulk.json
    );
    let after = admin.get(&format!("/api/v1/tasks/{second_id}")).await;
    assert_eq!(after.json["task"]["status"], "done");
    let completed_at = after.json["task"]["completed_at"].clone();
    assert!(completed_at.is_string(), "{completed_at:?}");
}

#[tokio::test]
async fn a_column_marked_complete_marks_the_task_completed_and_closed() {
    let (app, admin, project) = world().await;
    app.write(move |tx| {
        let now = tx.now();
        for (key, label, pos, complete) in [
            ("todo", "To Do", 0, 0),
            ("shipped", "Shipped", 1, 1),
            ("done", "Done", 2, 1),
        ] {
            tx.execute(
                "INSERT INTO kanban_columns (project_id, \"key\", label, position, is_active,
                     is_complete_state, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?6)",
                params![project, key, label, pos, complete, now],
            )?;
        }
        Ok(())
    })
    .await;
    let created = admin
        .post(
            "/api/v1/tasks",
            json!({
                "name": "Send the boat",
                "project_id": project,
                "status": "todo",
                "due_date": "2026-03-01"
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["task"]["id"].as_i64().unwrap();

    let moved = admin
        .post(
            &format!("/api/v1/tasks/{id}/status"),
            json!({"status": "shipped"}),
        )
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    let task = &moved.json["task"];
    assert_eq!(task["status"], "shipped");
    assert!(task["completed_at"].is_string(), "{}", moved.json);
    assert_eq!(task["is_active"], false, "{}", moved.json);
    assert_eq!(task["is_overdue"], false, "{}", moved.json);
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "task.completed" && payload["new_status"] == "shipped"),
        "{events:?}"
    );

    // A completed task cannot be cancelled, also through a complete-state column.
    let cancel = admin
        .post(
            &format!("/api/v1/tasks/{id}/status"),
            json!({"status": "cancelled"}),
        )
        .await;
    assert_eq!(cancel.status, 400, "{}", cancel.json);

    // Reopened: no longer completed.
    let back = admin
        .post(
            &format!("/api/v1/tasks/{id}/status"),
            json!({"status": "todo"}),
        )
        .await;
    assert_eq!(back.status, 200, "{}", back.json);
    assert_eq!(back.json["task"]["completed_at"], Value::Null);
    assert_eq!(back.json["task"]["is_active"], true);
    assert_eq!(back.json["task"]["is_overdue"], true);
}

#[tokio::test]
async fn a_complete_state_column_counts_for_milestones_and_blocking_tasks() {
    let (app, admin, project) = world().await;
    app.write(move |tx| {
        let now = tx.now();
        for (key, label, pos, complete) in [
            ("todo", "To Do", 0, 0),
            ("in_progress", "In Progress", 1, 0),
            ("shipped", "Shipped", 2, 1),
            ("done", "Done", 3, 1),
        ] {
            tx.execute(
                "INSERT INTO kanban_columns (project_id, \"key\", label, position, is_active,
                     is_complete_state, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?6)",
                params![project, key, label, pos, complete, now],
            )?;
        }
        Ok(())
    })
    .await;
    let milestone = admin
        .post(
            &format!("/api/v1/projects/{project}/milestones"),
            json!({"name": "Launch", "due_date": "2026-12-01"}),
        )
        .await;
    assert_eq!(milestone.status, 201, "{}", milestone.json);
    let milestone_id = milestone.json["milestone"]["id"].as_i64().unwrap();
    let blocker = admin
        .post(
            "/api/v1/tasks",
            json!({"name": "Build", "project_id": project, "milestone_id": milestone_id}),
        )
        .await;
    let blocker_id = blocker.json["task"]["id"].as_i64().unwrap();
    let follower = admin
        .post(
            "/api/v1/tasks",
            json!({"name": "Deploy", "project_id": project, "milestone_id": milestone_id}),
        )
        .await;
    let follower_id = follower.json["task"]["id"].as_i64().unwrap();
    let dep = admin
        .post(
            &format!("/api/v1/tasks/{follower_id}/dependencies"),
            json!({"depends_on_id": blocker_id}),
        )
        .await;
    assert_eq!(dep.status, 200, "{}", dep.json);

    // While the blocker is only "todo", the follower is blocked and cannot start.
    let blocked = admin.get(&format!("/api/v1/tasks/{follower_id}")).await;
    assert_eq!(blocked.json["task"]["is_blocked"], true, "{}", blocked.json);
    let refused = admin
        .post(
            &format!("/api/v1/tasks/{follower_id}/status"),
            json!({"status": "in_progress"}),
        )
        .await;
    assert_eq!(refused.status, 400, "{}", refused.json);

    // The project's "shipped" column is the complete state: the blocker is done.
    let shipped = admin
        .post(
            &format!("/api/v1/tasks/{blocker_id}/status"),
            json!({"status": "shipped"}),
        )
        .await;
    assert_eq!(shipped.status, 200, "{}", shipped.json);
    let unblocked = admin.get(&format!("/api/v1/tasks/{follower_id}")).await;
    assert_eq!(
        unblocked.json["task"]["is_blocked"], false,
        "{}",
        unblocked.json
    );
    let list = admin.get("/api/v1/tasks").await;
    let follower_row = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == follower_id)
        .unwrap();
    assert_eq!(follower_row["is_blocked"], false, "{}", list.json);
    let started = admin
        .post(
            &format!("/api/v1/tasks/{follower_id}/status"),
            json!({"status": "in_progress"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);

    // One of two tasks complete: the milestone counts it and stays in progress.
    let listing = admin
        .get(&format!("/api/v1/projects/{project}/milestones"))
        .await;
    assert_eq!(listing.status, 200, "{}", listing.json);
    let row = &listing.json["milestones"][0];
    assert_eq!(row["task_count"], 2);
    assert_eq!(row["completed_task_count"], 1);
    assert_eq!(row["status"], "in_progress");

    // Both complete: the milestone completes through the complete-state rule.
    let second = admin
        .post(
            &format!("/api/v1/tasks/{follower_id}/status"),
            json!({"status": "shipped"}),
        )
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    let listing = admin
        .get(&format!("/api/v1/projects/{project}/milestones"))
        .await;
    let row = &listing.json["milestones"][0];
    assert_eq!(row["completed_task_count"], 2);
    assert_eq!(row["status"], "completed");
}
