//! Kanban columns, board templates, WIP limits and the board, through the real doors.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const NOW: &str = "2026-03-04T10:00:00Z";
const COLUMNS: &str = "/api/v1/kanban/columns";
const TEMPLATES: &str = "/api/v1/kanban/templates";

async fn app() -> TestApp {
    TestApp::new(vec![twb_tasks::area(), twb_kanban::area()]).await
}

async fn world(app: &TestApp, admin_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT OR IGNORE INTO clients (id, name, default_hourly_rate, status, billable, portal_enabled,
                 portal_issues_enabled, prepaid_reset_day, created_at, updated_at)
             VALUES (1, 'Acme', 1000000, 'active', 1, 1, 1, 1, ?1, ?1)",
            [NOW],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO projects (id, name, client_id, billable, is_fixed_fee, status, created_by,
                 created_at, updated_at)
             VALUES (1, 'Alpha', 1, 1, 0, 'active', ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO projects (id, name, client_id, billable, is_fixed_fee, status, created_by,
                 created_at, updated_at)
             VALUES (2, 'Beta', 1, 1, 0, 'active', ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO projects (id, name, client_id, billable, is_fixed_fee, status, created_by,
                 created_at, updated_at)
             VALUES (3, 'Old', 1, 1, 0, 'completed', ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        Ok(())
    })
    .await;
}

async fn add_task(
    app: &TestApp,
    id: i64,
    project_id: i64,
    name: &str,
    status: &str,
    priority: &str,
    created_by: i64,
) {
    let (name, status, priority) = (name.to_owned(), status.to_owned(), priority.to_owned());
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, description, status, priority, estimated_hours,
                 created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'Notes', ?4, ?5, 40000, ?6, '2026-02-01T09:00:00Z', '2026-02-01T09:00:00Z')",
            params![id, project_id, name, status, priority, created_by],
        )?;
        Ok(())
    })
    .await;
}

async fn set_due(app: &TestApp, id: i64, due: &str) {
    let due = due.to_owned();
    app.write(move |tx| {
        tx.execute(
            "UPDATE tasks SET due_date = ?1 WHERE id = ?2",
            params![due, id],
        )?;
        Ok(())
    })
    .await;
}

async fn assign(app: &TestApp, task_id: i64, user_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT OR IGNORE INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
            params![task_id, user_id, NOW],
        )?;
        Ok(())
    })
    .await;
}

async fn create_column(who: &Client, body: Value) -> Value {
    let reply = who.post(COLUMNS, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["column"].clone()
}

#[tokio::test]
async fn the_default_columns_are_made_once_and_only_when_there_are_none() {
    let app = app().await;
    let ann = app.member().await;
    let reply = ann.get("/api/v1/kanban/board").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let columns = reply.json["columns"].as_array().unwrap();
    assert_eq!(columns.len(), 4);
    let keys: Vec<&str> = columns.iter().map(|c| c["key"].as_str().unwrap()).collect();
    assert_eq!(keys, vec!["todo", "in_progress", "review", "done"]);
    assert_eq!(columns[0]["label"], "To Do");
    assert_eq!(columns[0]["is_system"], true);
    assert_eq!(columns[2]["is_system"], false);
    assert_eq!(columns[3]["is_complete_state"], true);
    assert_eq!(columns[0]["icon"], "fas fa-list-check");
    assert_eq!(columns[1]["color"], "warning");
    assert_eq!(columns[0]["wip_limit"], Value::Null);

    // A second look does not make them again.
    let again = ann.get("/api/v1/kanban/board").await;
    assert_eq!(again.json["columns"].as_array().unwrap().len(), 4);
    let old = ann.get("/api/kanban/columns").await;
    assert_eq!(old.status, 200, "{}", old.json);
    assert_eq!(old.json["columns"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn creating_a_column_normalises_the_key_and_keeps_keys_unique_in_a_scope() {
    let app = app().await;
    world(&app, app.admin().await.user_id).await;
    let admin = app.admin().await;
    let column = create_column(
        &admin,
        json!({"key": "  In Review ", "label": "In Review", "project_id": 1, "wip_limit": 3}),
    )
    .await;
    assert_eq!(column["key"], "in_review");
    assert_eq!(column["label"], "In Review");
    assert_eq!(column["icon"], "fas fa-circle");
    assert_eq!(column["color"], "secondary");
    assert_eq!(column["position"], 0);
    assert_eq!(column["wip_limit"], 3);
    assert_eq!(column["is_active"], true);
    assert_eq!(column["is_system"], false);
    assert_eq!(column["is_complete_state"], false);
    let id = column["id"].as_i64().unwrap();

    // Another column at the end.
    let second = create_column(
        &admin,
        json!({"key": "blocked", "label": "Blocked", "project_id": 1}),
    )
    .await;
    assert_eq!(second["position"], 1);
    assert_eq!(second["wip_limit"], Value::Null);

    // Same key in another scope is fine; in the same scope it is a conflict.
    assert_eq!(
        admin
            .post(
                COLUMNS,
                json!({"key": "blocked", "label": "Blocked", "project_id": 2})
            )
            .await
            .status,
        201
    );
    let dup = admin
        .post(
            COLUMNS,
            json!({"key": "BLOCKED", "label": "Again", "project_id": 1}),
        )
        .await;
    assert_eq!(dup.status, 409, "{}", dup.json);
    assert!(
        dup.json["error"]
            .as_str()
            .unwrap()
            .contains("already exists")
    );

    // A zero or negative limit is no limit; explicit position is kept.
    let zero = create_column(
        &admin,
        json!({"key": "zero", "label": "Zero", "wip_limit": 0, "position": 7}),
    )
    .await;
    assert_eq!(zero["wip_limit"], Value::Null);
    assert_eq!(zero["position"], 7);

    for body in [
        json!({"key": "", "label": "No key"}),
        json!({"key": "n", "label": "  "}),
        json!({"key": "x", "label": "Bad project", "project_id": 999}),
    ] {
        let reply = admin.post(COLUMNS, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
    }
    assert_eq!(
        admin
            .patch(&format!("{COLUMNS}/{id}"), json!({"label": "  "}))
            .await
            .status,
        400
    );
    let dup_change = admin
        .patch(&format!("{COLUMNS}/{id}"), json!({"key": "blocked"}))
        .await;
    assert_eq!(dup_change.status, 409, "{}", dup_change.json);
    assert_eq!(
        admin
            .patch(&format!("{COLUMNS}/9999"), json!({"label": "x"}))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn editing_toggling_and_deleting_a_column() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let column = create_column(
        &admin,
        json!({"key": "blocked", "label": "Blocked", "project_id": 1, "wip_limit": 2}),
    )
    .await;
    let id = column["id"].as_i64().unwrap();

    // Partial change: the other fields stay.
    let reply = admin
        .patch(
            &format!("{COLUMNS}/{id}"),
            json!({"label": "On hold", "is_complete_state": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["message"], "Column updated successfully");
    let col = &reply.json["column"];
    assert_eq!(col["label"], "On hold");
    assert_eq!(col["key"], "blocked");
    assert_eq!(col["wip_limit"], 2);
    assert_eq!(col["is_complete_state"], true);
    assert_eq!(col["is_active"], true);

    // null clears the WIP limit; put works too.
    let reply = admin
        .put(
            &format!("{COLUMNS}/{id}"),
            json!({"wip_limit": null, "color": "danger", "icon": "fas fa-ban"}),
        )
        .await;
    assert_eq!(reply.json["column"]["wip_limit"], Value::Null);
    assert_eq!(reply.json["column"]["color"], "danger");
    assert_eq!(reply.json["column"]["icon"], "fas fa-ban");
    let reply = admin
        .patch(&format!("{COLUMNS}/{id}"), json!({"wip_limit": 4}))
        .await;
    assert_eq!(reply.json["column"]["wip_limit"], 4);
    let reply = admin
        .patch(&format!("{COLUMNS}/{id}"), json!({"wip_limit": 0}))
        .await;
    assert_eq!(reply.json["column"]["wip_limit"], Value::Null);

    let toggled = admin
        .post(&format!("{COLUMNS}/{id}/toggle"), json!({}))
        .await;
    assert_eq!(toggled.status, 200, "{}", toggled.json);
    assert_eq!(toggled.json["is_active"], false);
    assert_eq!(toggled.json["column"]["is_active"], false);
    let list = admin.get(&format!("{COLUMNS}?project_id=1")).await;
    assert_eq!(list.json["columns"][0]["is_active"], false);
    // The old active list falls back to the global columns (and makes their defaults).
    let active = admin.get("/api/kanban/columns?project_id=1").await;
    assert_eq!(active.json["columns"].as_array().unwrap().len(), 4);

    assert_eq!(admin.delete(&format!("{COLUMNS}/{id}")).await.status, 200);
    assert_eq!(admin.delete(&format!("{COLUMNS}/{id}")).await.status, 404);
    assert_eq!(
        admin
            .post(&format!("{COLUMNS}/{id}/toggle"), json!({}))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn system_columns_and_columns_with_tasks_cannot_be_deleted() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    // Global defaults: todo, in_progress, review, done.
    let reply = admin
        .post(
            COLUMNS,
            json!({"key": "review", "label": "Review", "is_system": false}),
        )
        .await;
    // There is no global review yet, so this one is custom.
    assert_eq!(reply.status, 201, "{}", reply.json);
    let review = reply.json["column"]["id"].as_i64().unwrap();
    let system = create_column(
        &admin,
        json!({"key": "done", "label": "Done", "is_system": true}),
    )
    .await;
    let system_id = system["id"].as_i64().unwrap();
    let refused = admin.delete(&format!("{COLUMNS}/{system_id}")).await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    assert_eq!(refused.json["error"], "Cannot delete system column");

    // A column with a task in its status cannot go.
    add_task(&app, 1, 1, "Draw", "review", "medium", admin.user_id).await;
    let blocked = admin.delete(&format!("{COLUMNS}/{review}")).await;
    assert_eq!(blocked.status, 409, "{}", blocked.json);
    assert!(
        blocked.json["error"]
            .as_str()
            .unwrap()
            .contains("1 task(s)")
    );
    // A project column only counts the tasks of its project; a global one counts all.
    let global_todo = create_column(&admin, json!({"key": "todo", "label": "To Do"})).await;
    add_task(&app, 2, 1, "Build", "todo", "medium", admin.user_id).await;
    assert_eq!(
        admin
            .delete(&format!("{COLUMNS}/{}", global_todo["id"]))
            .await
            .status,
        409
    );
    // Nothing left in a free column: it goes.
    let free = create_column(&admin, json!({"key": "free", "label": "Free"})).await;
    assert_eq!(
        admin
            .delete(&format!("{COLUMNS}/{}", free["id"]))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn reordering_columns_keeps_only_the_columns_of_that_scope() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let a = create_column(&admin, json!({"key": "a", "label": "A", "position": 0})).await;
    let b = create_column(&admin, json!({"key": "b", "label": "B", "position": 1})).await;
    let c = create_column(&admin, json!({"key": "c", "label": "C", "position": 2})).await;
    let other = create_column(
        &admin,
        json!({"key": "other", "label": "Other", "project_id": 1, "position": 0}),
    )
    .await;
    let ids = vec![
        c["id"].as_i64().unwrap(),
        a["id"].as_i64().unwrap(),
        b["id"].as_i64().unwrap(),
        other["id"].as_i64().unwrap(),
    ];
    let reply = admin
        .post(
            &format!("{COLUMNS}/reorder"),
            json!({"column_ids": ids, "project_id": null}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json,
        json!({"success": true, "message": "Columns reordered successfully"})
    );
    let list = admin.get(COLUMNS).await;
    let order: Vec<&str> = list.json["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].as_str().unwrap())
        .collect();
    assert_eq!(order, vec!["c", "a", "b"]);
    // The column of the other scope did not move.
    let project = admin.get(&format!("{COLUMNS}?project_id=1")).await;
    assert_eq!(project.json["columns"][0]["position"], 0);

    let empty = admin
        .post(&format!("{COLUMNS}/reorder"), json!({"column_ids": []}))
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    let wrong = admin
        .post(&format!("{COLUMNS}/reorder"), json!({"column_ids": "x"}))
        .await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
    // The old session path of the old screen.
    let old = admin
        .post(
            "/api/kanban/columns/reorder",
            json!({"column_ids": [a["id"], c["id"]], "project_id": null}),
        )
        .await;
    assert_eq!(old.status, 200, "{}", old.json);
}

#[tokio::test]
async fn templates_save_apply_and_delete() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    // Make a project board with two columns (one with a WIP limit).
    create_column(&admin, json!({"key": "backlog", "label": "Backlog", "project_id": 1, "icon": "fas fa-inbox", "color": "info"})).await;
    create_column(&admin, json!({"key": "done", "label": "Done", "project_id": 1, "is_complete_state": true, "wip_limit": 5})).await;

    // Saving needs a name and columns.
    assert_eq!(
        admin
            .post(TEMPLATES, json!({"name": "  ", "project_id": 1}))
            .await
            .status,
        400
    );
    let none = admin
        .post(TEMPLATES, json!({"name": "Empty", "project_id": 2}))
        .await;
    assert_eq!(none.status, 400, "{}", none.json);
    assert_eq!(
        none.json["error"],
        "There are no columns to save for this board"
    );

    let reply = admin
        .post(
            TEMPLATES,
            json!({"name": "Delivery", "description": "  Standard  ", "project_id": 1}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let template = &reply.json["template"];
    assert_eq!(template["name"], "Delivery");
    assert_eq!(template["description"], "Standard");
    assert_eq!(template["column_count"], 2);
    assert_eq!(template["created_by"], json!(admin.user_id));
    assert_eq!(
        template["columns"][0],
        json!({"key": "backlog", "label": "Backlog", "icon": "fas fa-inbox", "color": "info",
               "position": 0, "is_complete_state": false, "wip_limit": null})
    );
    assert_eq!(template["columns"][1]["wip_limit"], 5);
    let template_id = template["id"].as_i64().unwrap();

    // Same name in other case is refused.
    let dup = admin
        .post(TEMPLATES, json!({"name": "delivery", "project_id": 1}))
        .await;
    assert_eq!(dup.status, 409, "{}", dup.json);

    // Apply to another project: both columns are made as custom active columns.
    let applied = admin
        .post(
            &format!("{TEMPLATES}/{template_id}/apply"),
            json!({"project_id": 2}),
        )
        .await;
    assert_eq!(applied.status, 200, "{}", applied.json);
    assert_eq!(applied.json["created"], 2);
    assert_eq!(applied.json["message"], "Applied template: 2 columns added");
    let list = admin.get(&format!("{COLUMNS}?project_id=2")).await;
    let columns = list.json["columns"].as_array().unwrap();
    assert_eq!(columns.len(), 2);
    let keys: Vec<&str> = columns.iter().map(|c| c["key"].as_str().unwrap()).collect();
    assert_eq!(keys, vec!["backlog", "done"]);
    assert_eq!(columns[0]["is_system"], false);
    assert_eq!(columns[1]["is_complete_state"], true);
    assert_eq!(columns[1]["wip_limit"], 5);

    // Again without replace: nothing new.
    let again = admin
        .post(
            &format!("{TEMPLATES}/{template_id}/apply"),
            json!({"project_id": 2}),
        )
        .await;
    assert_eq!(again.json["created"], 0);
    assert_eq!(
        again.json["message"],
        "Template applied; no new columns were needed"
    );

    // A new column exists, then replace puts the template back exactly.
    create_column(
        &admin,
        json!({"key": "extra", "label": "Extra", "project_id": 2}),
    )
    .await;
    let replaced = admin
        .post(
            &format!("{TEMPLATES}/{template_id}/apply"),
            json!({"project_id": 2, "replace": true}),
        )
        .await;
    assert_eq!(replaced.json["created"], 2);
    let list = admin.get(&format!("{COLUMNS}?project_id=2")).await;
    let keys: Vec<&str> = list.json["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, vec!["backlog", "done"]);

    let templates = admin.get(TEMPLATES).await;
    assert_eq!(templates.json["templates"].as_array().unwrap().len(), 1);
    assert_eq!(templates.json["templates"][0]["column_count"], 2);

    let deleted = admin.delete(&format!("{TEMPLATES}/{template_id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["message"], "Template \"Delivery\" deleted");
    assert_eq!(
        admin
            .delete(&format!("{TEMPLATES}/{template_id}"))
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .post(&format!("{TEMPLATES}/{template_id}/apply"), json!({}))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn only_an_admin_or_a_manager_of_columns_may_change_them() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let member = app.member().await;
    let manager = app.manager().await;
    let column_owner = app.with_permissions(&["manage_kanban"]).await;

    for who in [&member, &manager] {
        assert_eq!(
            who.post(COLUMNS, json!({"key": "x", "label": "X"}))
                .await
                .status,
            403
        );
        assert_eq!(who.get(TEMPLATES).await.status, 403);
        assert_eq!(who.post(TEMPLATES, json!({"name": "T"})).await.status, 403);
    }
    assert_eq!(
        member
            .post(&format!("{COLUMNS}/reorder"), json!({"column_ids": [1]}))
            .await
            .status,
        403
    );
    // Any signed-in person may read the columns list door and the board.
    assert_eq!(member.get(COLUMNS).await.status, 200);
    assert_eq!(member.get("/api/v1/kanban/board").await.status, 200);

    // The manage_kanban permission is enough for global columns.
    let made = column_owner
        .post(COLUMNS, json!({"key": "global_one", "label": "Global"}))
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    // A project column needs sight of the project too.
    let project_column = column_owner
        .post(
            COLUMNS,
            json!({"key": "proj_one", "label": "Project", "project_id": 1}),
        )
        .await;
    assert_eq!(project_column.status, 404, "{}", project_column.json);
    assert_eq!(
        app.anonymous().get("/api/v1/kanban/board").await.status,
        401
    );
}

#[tokio::test]
async fn an_api_key_needs_the_tasks_scope_and_the_permission() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let member = app.member().await;
    let admin_read = app.api_key(&admin, &["read:tasks"]).await;
    let admin_write = app.api_key(&admin, &["write:tasks"]).await;
    let member_write = app.api_key(&member, &["write:tasks"]).await;

    assert_eq!(admin_read.get(COLUMNS).await.status, 200);
    assert_eq!(
        admin_read
            .post(COLUMNS, json!({"key": "a", "label": "A"}))
            .await
            .status,
        403
    );
    assert_eq!(
        admin_write
            .post(COLUMNS, json!({"key": "a", "label": "A"}))
            .await
            .status,
        201
    );
    let no_manage = member_write
        .post(COLUMNS, json!({"key": "b", "label": "B"}))
        .await;
    assert_eq!(no_manage.status, 403, "{}", no_manage.json);
    assert_eq!(admin_write.get("/api/v1/kanban/board").await.status, 403);
    assert_eq!(app.anonymous().get(COLUMNS).await.status, 401);
}

#[tokio::test]
async fn a_column_with_a_wip_limit_stops_the_move_of_a_task_through_the_tasks_area() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    // Global default in_progress has no limit; the project column has a limit of one.
    create_column(
        &admin,
        json!({"key": "todo", "label": "To Do", "project_id": 1}),
    )
    .await;
    create_column(
        &admin,
        json!({"key": "in_progress", "label": "Doing", "project_id": 1, "wip_limit": 1}),
    )
    .await;
    create_column(
        &admin,
        json!({"key": "done", "label": "Done", "project_id": 1}),
    )
    .await;
    add_task(&app, 1, 1, "One", "todo", "medium", admin.user_id).await;
    add_task(&app, 2, 1, "Two", "todo", "medium", admin.user_id).await;

    let moved = admin
        .post("/api/v1/tasks/1/status", json!({"status": "in_progress"}))
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    let blocked = admin
        .post("/api/v1/tasks/2/status", json!({"status": "in_progress"}))
        .await;
    assert_eq!(blocked.status, 409, "{}", blocked.json);
    assert_eq!(blocked.json["code"], "WIP_LIMIT");
    assert_eq!(
        blocked.json["error"],
        "Column \"Doing\" has reached its work-in-progress limit (1 tasks)."
    );
    // Moving the same task again to its own column is not a violation.
    let same = admin
        .post("/api/v1/tasks/1/status", json!({"status": "in_progress"}))
        .await;
    assert_eq!(same.status, 200, "{}", same.json);
    // Out and back: the limit is free again.
    assert_eq!(
        admin
            .post("/api/v1/tasks/1/status", json!({"status": "todo"}))
            .await
            .status,
        200
    );
    assert_eq!(
        admin
            .post("/api/v1/tasks/2/status", json!({"status": "in_progress"}))
            .await
            .status,
        200
    );

    // The rule functions answer the same as the door.
    let message = app
        .read(|r| twb_kanban::store::wip_violation_message(r, 1, "in_progress", None))
        .await;
    assert_eq!(
        message,
        Some("Column \"Doing\" has reached its work-in-progress limit (1 tasks).".to_owned())
    );
    let keys = app
        .read(|r| twb_kanban::store::valid_status_keys(r, Some(1)))
        .await;
    assert_eq!(keys, vec!["todo", "in_progress", "done"]);
    // A project without columns falls back to the global ones.
    let none = app
        .read(|r| twb_kanban::store::columns_with_global_fallback(r, Some(2)))
        .await;
    assert_eq!(none.len(), 0);
    app.write(|tx| twb_kanban::store::initialize_default_columns(tx, None))
        .await;
    let global = app
        .read(|r| twb_kanban::store::columns_with_global_fallback(r, Some(2)))
        .await;
    assert_eq!(global.len(), 4);
}

#[tokio::test]
async fn the_board_shows_the_columns_and_tasks_of_the_filters_and_the_person() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let ann = app.member().await;
    let bob = app.member().await;
    // ann created 1 and 2; bob created 3 and 4; 4 is assigned to ann and 2 to bob.
    add_task(&app, 1, 1, "Low and late", "todo", "low", ann.user_id).await;
    add_task(
        &app,
        2,
        1,
        "Urgent now",
        "in_progress",
        "urgent",
        ann.user_id,
    )
    .await;
    add_task(&app, 3, 2, "Bob only", "todo", "high", bob.user_id).await;
    add_task(&app, 4, 1, "Shared", "review", "medium", bob.user_id).await;
    set_due(&app, 1, "2026-03-01").await;
    set_due(&app, 2, "2026-03-10").await;
    assign(&app, 2, bob.user_id).await;
    assign(&app, 4, ann.user_id).await;
    assign(&app, 4, bob.user_id).await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO task_checklist_items (task_id, text, is_done, position, created_at, updated_at)
             VALUES (2, 'One', 1, 0, ?1, ?1), (2, 'Two', 0, 1, ?1, ?1)",
            [NOW],
        )?;
        // Two finished hours of four estimated.
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                 duration_seconds, created_at, updated_at)
             VALUES (?1, 1, 2, '2026-03-03', '2026-03-03T09:00:00Z', '2026-03-03T11:00:00Z', 7200, ?2, ?2)",
            params![ann.user_id, NOW],
        )?;
        // A running timer on task 2.
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, created_at, updated_at)
             VALUES (?1, 1, 2, '2026-03-04', '2026-03-04T09:00:00Z', ?2, ?2)",
            params![ann.user_id, NOW],
        )?;
        Ok(())
    })
    .await;

    let reply = ann.get("/api/v1/kanban/board").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let board = &reply.json;
    assert_eq!(board["columns"].as_array().unwrap().len(), 4);
    assert_eq!(board["active_timer_task_id"], 2);
    let ids: Vec<i64> = board["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![2, 4, 1]);
    let urgent = &board["tasks"][0];
    assert_eq!(urgent["name"], "Urgent now");
    assert_eq!(urgent["project_name"], "Alpha");
    assert_eq!(urgent["project_code"], "ALPH");
    assert_eq!(urgent["status"], "in_progress");
    assert_eq!(urgent["priority"], "urgent");
    assert_eq!(urgent["priority_display"], "Urgent");
    assert_eq!(urgent["priority_class"], "priority-urgent");
    assert_eq!(urgent["description"], "Notes");
    assert_eq!(urgent["due_date"], "2026-03-10");
    assert_eq!(urgent["is_overdue"], false);
    assert_eq!(urgent["estimated_hours"], 4);
    assert_eq!(urgent["progress_percentage"], 50);
    assert_eq!(urgent["assignee_ids"], json!([bob.user_id]));
    assert_eq!(urgent["assignees"][0]["display_name"], bob.username);
    assert_eq!(urgent["checklist_total"], 2);
    assert_eq!(urgent["checklist_done"], 1);
    let late = &board["tasks"][2];
    assert_eq!(late["is_overdue"], true);

    // The admin sees the task of Bob only too.
    let all = admin.get("/api/v1/kanban/board").await;
    assert_eq!(all.json["tasks"].as_array().unwrap().len(), 4);
    // Filters: one project, two projects, one person.
    let project = admin.get("/api/v1/kanban/board?project_id=2").await;
    assert_eq!(project.json["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(project.json["tasks"][0]["id"], 3);
    let both = admin.get("/api/v1/kanban/board?project_ids=1,2").await;
    assert_eq!(both.json["tasks"].as_array().unwrap().len(), 4);
    let by_person = admin
        .get(&format!("/api/v1/kanban/board?user_id={}", bob.user_id))
        .await;
    let ids: Vec<i64> = by_person.json["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![2, 4]);

    // Active projects only, and active people only.
    let projects = all.json["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    assert!(projects.iter().all(|p| p["name"] != "Old"));
    assert!(
        all.json["users"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["id"] == json!(ann.user_id))
    );
    // A member who owns no project sees no project in the filter.
    assert_eq!(board["projects"].as_array().unwrap().len(), 0);

    // Project columns win for a single project; two projects use the global columns.
    create_column(
        &admin,
        json!({"key": "backlog", "label": "Backlog", "project_id": 1}),
    )
    .await;
    let one = admin.get("/api/v1/kanban/board?project_id=1").await;
    let keys: Vec<&str> = one.json["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, vec!["backlog"]);
    let other = admin.get("/api/v1/kanban/board?project_id=2").await;
    assert_eq!(other.json["columns"].as_array().unwrap().len(), 4);
    let both = admin.get("/api/v1/kanban/board?project_ids=1,2").await;
    assert_eq!(both.json["columns"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn the_old_session_column_door_falls_back_to_the_global_columns() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let ann = app.member().await;
    // Global defaults.
    assert_eq!(
        ann.get("/api/kanban/columns").await.json["columns"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    // Project 1 gets its own column: the door then gives that one.
    create_column(
        &admin,
        json!({"key": "proj", "label": "Proj", "project_id": 1}),
    )
    .await;
    let door = ann.get("/api/kanban/columns?project_id=1").await;
    let keys: Vec<&str> = door.json["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, vec!["proj"]);
    // Project 2 has none: global columns.
    let fallback = ann.get("/api/kanban/columns?project_id=2").await;
    assert_eq!(fallback.json["columns"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn column_changes_write_events_for_their_project() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let column = create_column(
        &admin,
        json!({"key": "proj", "label": "Proj", "project_id": 1}),
    )
    .await;
    let id = column["id"].as_i64().unwrap();
    admin
        .patch(&format!("{COLUMNS}/{id}"), json!({"label": "Changed"}))
        .await;
    admin
        .post(&format!("{COLUMNS}/{id}/toggle"), json!({}))
        .await;
    create_column(&admin, json!({"key": "global", "label": "Global"})).await;
    admin.delete(&format!("{COLUMNS}/{id}")).await;

    let events = app.events().await;
    let mine: Vec<&Value> = events
        .iter()
        .filter(|(name, _)| name == "kanban_columns_updated")
        .map(|(_, payload)| payload)
        .collect();
    assert_eq!(mine.len(), 5);
    let actions: Vec<&str> = mine.iter().map(|p| p["action"].as_str().unwrap()).collect();
    assert_eq!(
        actions,
        vec!["created", "updated", "toggled", "created", "deleted"]
    );
    let audiences: Vec<Option<String>> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT audience FROM core_events WHERE name = 'kanban_columns_updated' ORDER BY id",
            )?;
            let rows = q
                .query_map([], |row| row.get::<_, Option<String>>(0))?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await;
    assert!(
        audiences[0]
            .as_deref()
            .unwrap_or("")
            .contains("\"project_id\":1")
    );
    assert_eq!(
        audiences[1]
            .as_deref()
            .map(|s| s.contains("\"project_id\":1")),
        Some(true)
    );
    assert!(
        audiences[2]
            .as_deref()
            .unwrap_or("")
            .contains("\"project_id\":1")
    );
    // The global column event is for everybody who may use the area.
    assert_eq!(audiences[3], None);
    assert!(
        audiences[4]
            .as_deref()
            .unwrap_or("")
            .contains("\"project_id\":1")
    );
}
