use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const API: &str = "/api/v1/issues";

struct World {
    app: TestApp,
    ann: Client,
    bob: Client,
    boss: Client,
    admin: Client,
    client_a: i64,
    client_b: i64,
    project_a: i64,
    project_a2: i64,
    project_b: i64,
}

async fn world() -> World {
    let app = TestApp::new(vec![
        twb_issues::area(),
        twb_tasks::area(),
        twb_clients::area(),
    ])
    .await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.manager().await;
    let admin = app.admin().await;
    let owner = boss.user_id;
    let (client_a, client_b, project_a, project_a2, project_b) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Alpha', 'active', ?1, ?2, ?2)",
                (owner, now),
            )?;
            let ca = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Beta', 'active', ?1, ?2, ?2)",
                (owner, now),
            )?;
            let cb = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Harbour lease', ?1, 'active', ?2, ?3, ?3)",
                (ca, owner, now),
            )?;
            let pa = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Pier works', ?1, 'active', ?2, ?3, ?3)",
                (ca, owner, now),
            )?;
            let pa2 = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Depot', ?1, 'active', ?2, ?3, ?3)",
                (cb, owner, now),
            )?;
            let pb = tx.last_insert_rowid();
            Ok((ca, cb, pa, pa2, pb))
        })
        .await;
    World {
        app,
        ann,
        bob,
        boss,
        admin,
        client_a,
        client_b,
        project_a,
        project_a2,
        project_b,
    }
}

async fn new_issue(who: &Client, body: Value) -> i64 {
    let reply = who.post(API, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["issue"]["id"].as_i64().unwrap()
}

async fn screen_issue(who: &Client, body: Value) -> i64 {
    let reply = who.post("/api/v1/issues/create", body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["issue"]["id"].as_i64().unwrap()
}

async fn hours(app: &TestApp, user: i64, project: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                 duration_seconds, billable, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04', '2026-03-04T08:00:00Z', '2026-03-04T09:00:00Z', 3600, 1, ?3, ?3)",
            (user, project, tx.now()),
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn an_issue_round_trip_through_the_api() {
    let w = world().await;
    let key = w
        .app
        .api_key(&w.admin, &["read:projects", "write:projects"])
        .await;
    let reply = key
        .post(
            API,
            json!({
                "client_id": w.client_a,
                "project_id": w.project_a,
                "title": "  Broken gate  ",
                "description": "  The gate sticks  ",
                "priority": "high",
                "assigned_to": w.bob.user_id,
                "submitted_by_client": true,
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["message"], "Issue created successfully");
    let issue = &reply.json["issue"];
    let id = issue["id"].as_i64().unwrap();
    assert_eq!(issue["title"], "Broken gate");
    assert_eq!(issue["description"], "The gate sticks");
    assert_eq!(issue["status"], "open");
    assert_eq!(issue["status_display"], "Open");
    assert_eq!(issue["priority"], "high");
    assert_eq!(issue["priority_display"], "High");
    assert_eq!(issue["priority_class"], "priority-high");
    assert_eq!(issue["client_name"], "Alpha");
    assert_eq!(issue["project_name"], "Harbour lease");
    assert_eq!(issue["assigned_to"], w.bob.user_id);
    assert_eq!(issue["assigned_user"], w.bob.username);
    assert_eq!(issue["created_by"], w.admin.user_id);
    assert_eq!(issue["creator"], w.admin.username);
    assert_eq!(issue["submitted_by_client"], true);
    assert_eq!(issue["is_open"], true);
    assert_eq!(issue["is_resolved"], false);
    assert_eq!(issue["is_closed"], false);
    assert_eq!(issue["resolved_at"], Value::Null);
    assert_eq!(issue["closed_at"], Value::Null);

    let listed = key.get(API).await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["issues"].as_array().unwrap().len(), 1);
    assert_eq!(
        listed.json["pagination"],
        json!({"page": 1, "per_page": 50, "total": 1, "pages": 1, "has_next": false,
               "has_prev": false, "next_page": null, "prev_page": null})
    );

    let one = key.get(&format!("{API}/{id}")).await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(one.json["issue"]["id"], id);

    w.app.set_now("2026-03-04T11:00:00Z");
    let changed = key
        .patch(
            &format!("{API}/{id}"),
            json!({
                "title": " Gate fixed ",
                "description": null,
                "status": "in_progress",
                "priority": "urgent",
                "project_id": w.project_a2,
                "assigned_to": null,
            }),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["message"], "Issue updated successfully");
    let issue = &changed.json["issue"];
    assert_eq!(issue["title"], "Gate fixed");
    assert_eq!(issue["description"], Value::Null);
    assert_eq!(issue["status"], "in_progress");
    assert_eq!(issue["priority"], "urgent");
    assert_eq!(issue["project_id"], w.project_a2);
    assert_eq!(issue["assigned_to"], Value::Null);
    assert_eq!(issue["updated_at"], "2026-03-04T11:00:00Z");
    assert_eq!(issue["resolved_at"], Value::Null);

    let deleted = key.delete(&format!("{API}/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["message"], "Issue deleted successfully");
    assert_eq!(key.get(&format!("{API}/{id}")).await.status, 404);
    assert_eq!(
        key.get(&format!("{API}/{id}")).await.json["error"],
        "Issue not found"
    );
}

#[tokio::test]
async fn wrong_input_is_refused() {
    let w = world().await;
    let key = w
        .app
        .api_key(&w.admin, &["read:projects", "write:projects"])
        .await;
    let missing_title = key.post(API, json!({"client_id": w.client_a})).await;
    assert_eq!(missing_title.status, 400, "{}", missing_title.json);
    assert_eq!(missing_title.json["error"], "title is required");
    let missing_client = key.post(API, json!({"title": "Broken"})).await;
    assert_eq!(missing_client.status, 400, "{}", missing_client.json);
    assert_eq!(missing_client.json["error"], "client_id is required");

    let id = new_issue(&key, json!({"client_id": w.client_a, "title": "Broken"})).await;
    let wrong_priority = w
        .boss
        .post(&format!("{API}/{id}/priority"), json!({"priority": "huge"}))
        .await;
    assert_eq!(wrong_priority.status, 400, "{}", wrong_priority.json);
    assert_eq!(
        wrong_priority.json["error"],
        "Invalid priority. Must be one of: low, medium, high, urgent"
    );
    let empty_priority = w
        .boss
        .post(&format!("{API}/{id}/priority"), json!({"priority": ""}))
        .await;
    assert_eq!(empty_priority.json["error"], "Priority is required.");
    let empty_status = w
        .boss
        .post(&format!("{API}/{id}/status"), json!({"status": ""}))
        .await;
    assert_eq!(empty_status.json["error"], "Status is required.");
    let no_task = w
        .boss
        .post(&format!("{API}/{id}/link-task"), json!({}))
        .await;
    assert_eq!(no_task.json["error"], "Please select a task.");
    let no_project = w
        .boss
        .post(&format!("{API}/{id}/create-task"), json!({}))
        .await;
    assert_eq!(no_project.json["error"], "Please select a project.");
    let no_title = w
        .boss
        .post(
            "/api/v1/issues/create",
            json!({"title": "   ", "client_id": w.client_a}),
        )
        .await;
    assert_eq!(no_title.status, 400, "{}", no_title.json);
    assert_eq!(no_title.json["error"], "Title is required.");
    let wrong_project = w
        .boss
        .post(
            "/api/v1/issues/create",
            json!({"title": "Bad", "client_id": w.client_a, "project_id": w.project_b}),
        )
        .await;
    assert_eq!(wrong_project.status, 400, "{}", wrong_project.json);
    assert_eq!(wrong_project.json["error"], "Invalid project selected.");
}

#[tokio::test]
async fn scope_hides_issues_from_people_without_access() {
    let w = world().await;
    let on_a = new_issue(
        &w.boss,
        json!({"client_id": w.client_a, "project_id": w.project_a, "title": "Alpha problem"}),
    )
    .await;
    let on_b = new_issue(
        &w.boss,
        json!({"client_id": w.client_b, "project_id": w.project_b, "title": "Beta problem"}),
    )
    .await;

    // Nobody works on the issue, its project or its client: 404, nothing in the list.
    assert_eq!(w.ann.get("/api/v1/issues/manage").await.json["total"], 0);
    assert_eq!(
        w.ann.get("/api/v1/issues/manage").await.json["stats"]["total_issues"],
        0
    );
    let hidden = w.ann.get(&format!("{API}/{on_a}/detail")).await;
    assert_eq!(hidden.status, 404, "{}", hidden.json);
    assert_eq!(
        hidden.json["error"],
        "You do not have permission to view this issue."
    );
    // The old API follows the client permissions of the person, not the time entries.
    assert_eq!(w.ann.get(API).await.json["pagination"]["total"], 0);
    assert_eq!(
        w.ann.get(&format!("{API}/{on_a}")).await.json["error"],
        "Client not found"
    );

    // Time on the project of the first issue: the screen list and view open for it only.
    hours(&w.app, w.ann.user_id, w.project_a).await;
    let listed = w.ann.get("/api/v1/issues/manage").await;
    let ids: Vec<i64> = listed.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![on_a]);
    assert_eq!(w.ann.get(&format!("{API}/{on_a}/detail")).await.status, 200);
    assert_eq!(w.ann.get(&format!("{API}/{on_b}/detail")).await.status, 404);
    assert_eq!(
        listed.json["stats"],
        json!({"total_issues": 1, "open_issues": 1, "resolved_issues": 0, "closed_issues": 0})
    );
    // The API still needs a client permission.
    assert_eq!(w.ann.get(API).await.json["pagination"]["total"], 0);
    assert_eq!(w.ann.get(&format!("{API}/{on_a}")).await.status, 404);

    // Assigned to a person without client access: the screen view opens, the API scope does not.
    let assigned = new_issue(
        &w.boss,
        json!({"client_id": w.client_b, "title": "Beta assigned", "assigned_to": w.bob.user_id}),
    )
    .await;
    assert_eq!(
        w.bob.get(&format!("{API}/{assigned}/detail")).await.status,
        200
    );
    assert_eq!(w.bob.get(&format!("{API}/{assigned}")).await.status, 404);
    assert_eq!(w.bob.get(API).await.json["pagination"]["total"], 0);
    let bob_screen = w.bob.get("/api/v1/issues/manage").await;
    assert_eq!(bob_screen.json["total"], 1);
    assert_eq!(bob_screen.json["items"][0]["id"], assigned);

    // A person with view_all_issues and view_all_clients sees everything.
    let viewer = w
        .app
        .with_permissions(&["view_all_issues", "view_all_clients", "view_all_projects"])
        .await;
    assert_eq!(viewer.get(API).await.json["pagination"]["total"], 3);
    assert_eq!(viewer.get(&format!("{API}/{on_b}")).await.status, 200);
    assert_eq!(
        viewer.get("/api/v1/issues/manage").await.json["stats"]["total_issues"],
        3
    );

    // A person who owns one client sees only its issues in the API.
    let own = w
        .app
        .with_permissions(&["view_own_clients", "view_own_projects"])
        .await;
    let own_id = own.user_id;
    let (own_client, own_project) = w
        .app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Gamma', 'active', ?1, ?2, ?2)",
                (own_id, now),
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Gamma work', ?1, 'active', ?2, ?3, ?3)",
                (client, own_id, now),
            )?;
            Ok((client, tx.last_insert_rowid()))
        })
        .await;
    let own_issue = new_issue(
        &w.boss,
        json!({"client_id": own_client, "project_id": own_project, "title": "Gamma problem"}),
    )
    .await;
    let own_list = own.get(API).await;
    assert_eq!(own_list.json["pagination"]["total"], 1);
    assert_eq!(own_list.json["issues"][0]["id"], own_issue);
    assert_eq!(own.get(&format!("{API}/{own_issue}")).await.status, 200);
    assert_eq!(own.get(&format!("{API}/{on_a}")).await.status, 404);
    assert_eq!(
        own.get(&format!("{API}?client_id={}", w.client_a))
            .await
            .json["error"],
        "Client not found"
    );
    assert_eq!(
        own.get(&format!("{API}?project_id={}", w.project_a))
            .await
            .json["error"],
        "Project not found"
    );
}

#[tokio::test]
async fn api_list_filters_scopes_and_pages() {
    let w = world().await;
    let writer = w.app.api_key(&w.admin, &["write:projects"]).await;
    let reader = w.app.api_key(&w.admin, &["read:projects"]).await;
    let mut ids = Vec::new();
    for (client, project, status, title) in [
        (w.client_a, Some(w.project_a), "open", "First"),
        (w.client_a, Some(w.project_a2), "resolved", "Second"),
        (w.client_b, Some(w.project_b), "closed", "Third"),
    ] {
        let reply = writer
            .post(
                API,
                json!({"client_id": client, "project_id": project, "title": title, "status": status}),
            )
            .await;
        assert_eq!(reply.status, 201, "{}", reply.json);
        ids.push(reply.json["issue"]["id"].as_i64().unwrap());
        w.app.set_now("2026-03-04T10:01:00Z");
    }
    w.app.set_now("2026-03-04T10:03:00Z");
    let paged = reader.get(&format!("{API}?per_page=2&page=1")).await;
    assert_eq!(paged.status, 200, "{}", paged.json);
    assert_eq!(paged.json["issues"].as_array().unwrap().len(), 2);
    assert_eq!(
        paged.json["pagination"],
        json!({"page": 1, "per_page": 2, "total": 3, "pages": 2, "has_next": true,
               "has_prev": false, "next_page": 2, "prev_page": null})
    );
    // Newest change first.
    assert_eq!(paged.json["issues"][0]["id"], ids[2]);
    let second = reader.get(&format!("{API}?per_page=2&page=2")).await;
    assert_eq!(second.json["issues"].as_array().unwrap().len(), 1);
    assert_eq!(second.json["pagination"]["has_prev"], true);
    assert_eq!(second.json["pagination"]["prev_page"], 1);

    let by_status = reader.get(&format!("{API}?status=resolved")).await;
    assert_eq!(by_status.json["pagination"]["total"], 1);
    assert_eq!(by_status.json["issues"][0]["id"], ids[1]);
    let by_client = reader.get(&format!("{API}?client_id={}", w.client_b)).await;
    assert_eq!(by_client.json["pagination"]["total"], 1);
    let by_project = reader
        .get(&format!("{API}?project_id={}", w.project_a))
        .await;
    assert_eq!(by_project.json["pagination"]["total"], 1);
    let huge = reader.get(&format!("{API}?per_page=500")).await;
    assert_eq!(huge.json["pagination"]["per_page"], 100);

    // A person with only their own clients does not see the others.
    let own = w
        .app
        .with_permissions(&["view_own_clients", "view_own_projects"])
        .await;
    assert_eq!(own.get(API).await.json["pagination"]["total"], 0);
    let denied = own.get(&format!("{API}?client_id={}", w.client_a)).await;
    assert_eq!(denied.status, 404, "{}", denied.json);
    assert_eq!(denied.json["error"], "Client not found");
    let denied_project = own.get(&format!("{API}?project_id={}", w.project_a)).await;
    assert_eq!(denied_project.status, 404, "{}", denied_project.json);
    assert_eq!(denied_project.json["error"], "Project not found");
}

#[tokio::test]
async fn screen_list_filters_starts_newest_priority_first_and_counts() {
    let w = world().await;
    let low = screen_issue(
        &w.boss,
        json!({"title": "Low one", "client_id": w.client_a, "project_id": w.project_a, "priority": "low"}),
    )
    .await;
    let urgent = screen_issue(
        &w.boss,
        json!({"title": "Urgent one", "client_id": w.client_a, "project_id": w.project_a, "priority": "urgent", "assigned_to": w.bob.user_id}),
    )
    .await;
    let other = screen_issue(
        &w.boss,
        json!({"title": "Other client", "client_id": w.client_b, "project_id": w.project_b, "priority": "medium"}),
    )
    .await;
    let closed = w
        .boss
        .post(
            &format!("{API}/{other}/status"),
            json!({"status": "closed"}),
        )
        .await;
    assert_eq!(closed.status, 200, "{}", closed.json);

    let listed = w.boss.get("/api/v1/issues/manage").await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    // Old order: priority text descending, then newest.
    let order: Vec<i64> = listed.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect();
    assert_eq!(order, vec![urgent, other, low]);
    assert_eq!(listed.json["issues"], listed.json["items"]);
    assert_eq!(
        listed.json["stats"],
        json!({"total_issues": 3, "open_issues": 2, "resolved_issues": 0, "closed_issues": 1})
    );

    let by_priority = w.boss.get("/api/v1/issues/manage?priority=urgent").await;
    assert_eq!(by_priority.json["total"], 1);
    assert_eq!(by_priority.json["items"][0]["id"], urgent);
    let by_status = w.boss.get("/api/v1/issues/manage?status=closed").await;
    assert_eq!(by_status.json["total"], 1);
    let by_client = w
        .boss
        .get(&format!("/api/v1/issues/manage?client_id={}", w.client_b))
        .await;
    assert_eq!(by_client.json["total"], 1);
    let by_project = w
        .boss
        .get(&format!("/api/v1/issues/manage?project_id={}", w.project_a))
        .await;
    assert_eq!(by_project.json["total"], 2);
    let by_person = w
        .boss
        .get(&format!(
            "/api/v1/issues/manage?assigned_to={}",
            w.bob.user_id
        ))
        .await;
    assert_eq!(by_person.json["total"], 1);
    let searched = w.boss.get("/api/v1/issues/manage?search=urgent").await;
    assert_eq!(searched.json["total"], 1);
    let q = w.boss.get("/api/v1/issues/manage?q=other").await;
    assert_eq!(q.json["total"], 1);
    let open = w.boss.get("/api/v1/issues/manage?open=1").await;
    assert_eq!(open.json["total"], 2);
    assert_eq!(open.json["items"][0]["id"], urgent);
    let sorted = w.boss.get("/api/v1/issues/manage?sort=title").await;
    assert_eq!(sorted.json["items"][0]["title"], "Low one");
    let bad_sort = w.boss.get("/api/v1/issues/manage?sort=color").await;
    assert_eq!(bad_sort.status, 400, "{}", bad_sort.json);
}

#[tokio::test]
async fn screen_actions_keep_the_rules() {
    let w = world().await;
    let id = w
        .boss
        .post(
            "/api/v1/issues/create",
            json!({
                "title": " <b>Leaking</b> roof &amp; gutter ",
                "description": " <i>Call</i> the client ",
                "client_id": w.client_a,
                "project_id": w.project_a,
                "priority": "medium",
            }),
        )
        .await;
    assert_eq!(id.status, 201, "{}", id.json);
    let issue = &id.json["issue"];
    assert_eq!(issue["title"], "Leaking roof & gutter");
    assert_eq!(issue["description"], "Call the client");
    assert_eq!(issue["submitted_by_client"], false);
    assert_eq!(issue["created_by"], Value::Null);
    let id = issue["id"].as_i64().unwrap();

    w.app.set_now("2026-03-04T10:30:00Z");
    let progress = w
        .boss
        .post(
            &format!("{API}/{id}/status"),
            json!({"status": "in_progress"}),
        )
        .await;
    assert_eq!(progress.status, 200, "{}", progress.json);
    assert_eq!(progress.json["issue"]["status"], "in_progress");
    assert_eq!(progress.json["issue"]["is_open"], true);

    w.app.set_now("2026-03-04T11:00:00Z");
    let resolved = w
        .boss
        .post(&format!("{API}/{id}/status"), json!({"status": "resolved"}))
        .await;
    assert_eq!(resolved.status, 200, "{}", resolved.json);
    assert_eq!(resolved.json["issue"]["status"], "resolved");
    assert_eq!(resolved.json["issue"]["is_resolved"], true);
    assert_eq!(resolved.json["issue"]["is_open"], false);
    assert_eq!(
        resolved.json["issue"]["resolved_at"],
        "2026-03-04T11:00:00Z"
    );

    let closed = w
        .boss
        .post(&format!("{API}/{id}/status"), json!({"status": "closed"}))
        .await;
    assert_eq!(closed.status, 200, "{}", closed.json);
    assert_eq!(closed.json["issue"]["closed_at"], "2026-03-04T11:00:00Z");
    assert_eq!(closed.json["issue"]["is_closed"], true);

    // Closed issues refuse the transitions of the old model.
    let reopen = w
        .boss
        .post(
            &format!("{API}/{id}/status"),
            json!({"status": "in_progress"}),
        )
        .await;
    assert_eq!(reopen.status, 409, "{}", reopen.json);
    assert_eq!(
        reopen.json["error"],
        "Cannot mark a closed or cancelled issue as in progress"
    );
    let resolve_closed = w
        .boss
        .post(&format!("{API}/{id}/status"), json!({"status": "resolved"}))
        .await;
    assert_eq!(resolve_closed.status, 409, "{}", resolve_closed.json);
    assert_eq!(
        resolve_closed.json["error"],
        "Cannot resolve a closed or cancelled issue"
    );
    let cancel_closed = w
        .boss
        .post(
            &format!("{API}/{id}/status"),
            json!({"status": "cancelled"}),
        )
        .await;
    assert_eq!(cancel_closed.status, 409, "{}", cancel_closed.json);
    assert_eq!(cancel_closed.json["error"], "Cannot cancel a closed issue");

    // Assign, priority and the edit form.
    let assigned = w
        .boss
        .post(
            &format!("{API}/{id}/assign"),
            json!({"user_id": w.bob.user_id}),
        )
        .await;
    assert_eq!(assigned.status, 200, "{}", assigned.json);
    assert_eq!(assigned.json["issue"]["assigned_to"], w.bob.user_id);
    let unassigned = w
        .boss
        .post(&format!("{API}/{id}/assign"), json!({"user_id": null}))
        .await;
    assert_eq!(unassigned.json["issue"]["assigned_to"], Value::Null);
    let priority = w
        .boss
        .post(
            &format!("{API}/{id}/priority"),
            json!({"priority": "urgent"}),
        )
        .await;
    assert_eq!(priority.status, 200, "{}", priority.json);
    assert_eq!(priority.json["issue"]["priority"], "urgent");

    let edited = w
        .boss
        .post(
            &format!("{API}/{id}/edit"),
            json!({
                "title": "Roof fixed",
                "description": "",
                "status": "open",
                "priority": "high",
                "project_id": w.project_a2,
                "assigned_to": w.bob.user_id,
            }),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    let issue = &edited.json["issue"];
    assert_eq!(issue["title"], "Roof fixed");
    assert_eq!(issue["description"], Value::Null);
    assert_eq!(issue["status"], "open");
    assert_eq!(issue["priority"], "high");
    assert_eq!(issue["project_id"], w.project_a2);
    assert_eq!(issue["assigned_to"], w.bob.user_id);
    // The old timestamps stay when the status comes back.
    assert_eq!(issue["resolved_at"], "2026-03-04T11:00:00Z");
    assert_eq!(issue["closed_at"], "2026-03-04T11:00:00Z");

    // A project of another client is refused on create and on edit.
    let wrong_edit = w
        .boss
        .post(
            &format!("{API}/{id}/edit"),
            json!({
                "title": "Roof fixed",
                "status": "open",
                "priority": "high",
                "project_id": w.project_b,
            }),
        )
        .await;
    assert_eq!(wrong_edit.status, 400, "{}", wrong_edit.json);
    assert_eq!(
        wrong_edit.json["error"],
        "Project must belong to the same client."
    );
}

#[tokio::test]
async fn a_task_can_be_linked_or_made_from_an_issue() {
    let w = world().await;
    let issue = screen_issue(
        &w.boss,
        json!({
            "title": "Door sticks",
            "description": "The back door.",
            "client_id": w.client_a,
            "project_id": w.project_a,
            "priority": "high",
        }),
    )
    .await;
    // A task of the same client's project.
    let same = w
        .boss
        .post(
            "/api/v1/tasks",
            json!({"name": "Fix door", "project_id": w.project_a2, "priority": "medium"}),
        )
        .await;
    assert_eq!(same.status, 201, "{}", same.json);
    let same_task = same.json["task"]["id"].as_i64().unwrap();
    let other = w
        .boss
        .post(
            "/api/v1/tasks",
            json!({"name": "Other", "project_id": w.project_b}),
        )
        .await;
    let other_task = other.json["task"]["id"].as_i64().unwrap();

    let wrong = w
        .boss
        .post(
            &format!("{API}/{issue}/link-task"),
            json!({"task_id": other_task}),
        )
        .await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
    assert_eq!(
        wrong.json["error"],
        "Task must belong to a project from the same client"
    );
    let missing = w
        .boss
        .post(
            &format!("{API}/{issue}/link-task"),
            json!({"task_id": 9999}),
        )
        .await;
    assert_eq!(missing.json["error"], "Task not found");
    let linked = w
        .boss
        .post(
            &format!("{API}/{issue}/link-task"),
            json!({"task_id": same_task}),
        )
        .await;
    assert_eq!(linked.status, 200, "{}", linked.json);
    assert_eq!(linked.json["issue"]["task_id"], same_task);
    assert_eq!(linked.json["issue"]["task_name"], "Fix door");
    let by_task = w
        .boss
        .get(&format!("/api/v1/issues/manage?task_id={same_task}"))
        .await;
    assert_eq!(by_task.json["total"], 1);
    assert_eq!(by_task.json["items"][0]["id"], issue);

    // Make a task from a second issue.
    let second = screen_issue(
        &w.boss,
        json!({"title": "Window cracked", "description": "Top floor.", "client_id": w.client_a, "priority": "urgent"}),
    )
    .await;
    let made = w
        .boss
        .post(
            &format!("{API}/{second}/create-task"),
            json!({"project_id": w.project_a, "assigned_to": w.bob.user_id}),
        )
        .await;
    assert_eq!(made.status, 200, "{}", made.json);
    assert_eq!(made.json["issue"]["task_id"], made.json["task_id"]);
    let task_id = made.json["task_id"].as_i64().unwrap();
    let task = w.boss.get(&format!("/api/v1/tasks/{task_id}")).await;
    assert_eq!(task.status, 200, "{}", task.json);
    assert_eq!(task.json["task"]["name"], "Issue: Window cracked");
    assert_eq!(
        task.json["task"]["description"],
        format!("Created from issue #{second}\n\nTop floor.")
    );
    assert_eq!(task.json["task"]["priority"], "urgent");
    assert_eq!(task.json["task"]["status"], "todo");
    assert_eq!(task.json["task"]["assigned_to"], w.bob.user_id);
    assert_eq!(task.json["task"]["creator"], w.boss.username);

    let other_project = w
        .boss
        .post(
            &format!("{API}/{second}/create-task"),
            json!({"project_id": w.project_b}),
        )
        .await;
    assert_eq!(other_project.status, 400, "{}", other_project.json);
    assert_eq!(
        other_project.json["error"],
        "Project must belong to the same client"
    );
}

#[tokio::test]
async fn only_admins_delete_and_creating_needs_the_permission() {
    let w = world().await;
    let id = new_issue(
        &w.boss,
        json!({"client_id": w.client_a, "title": "Protected"}),
    )
    .await;
    let refused = w
        .ann
        .post(
            "/api/v1/issues/create",
            json!({"title": "Mine", "client_id": w.client_a}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    assert_eq!(
        refused.json["error"],
        "You do not have permission to create issues."
    );
    let creator = w.app.with_permissions(&["create_issues"]).await;
    let created = creator
        .post(
            "/api/v1/issues/create",
            json!({"title": "Mine", "client_id": w.client_a}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);

    let key = w
        .app
        .api_key(&w.boss, &["read:projects", "write:projects"])
        .await;
    let api_delete = key.delete(&format!("{API}/{id}")).await;
    assert_eq!(api_delete.status, 403, "{}", api_delete.json);
    assert_eq!(api_delete.json["error"], "Only admins can delete issues");
    let screen_delete = w.boss.post(&format!("{API}/{id}/delete"), json!({})).await;
    assert_eq!(screen_delete.status, 403, "{}", screen_delete.json);
    assert_eq!(
        screen_delete.json["error"],
        "Only administrators can delete issues."
    );
    // Editing an issue the person has no access to is a 404.
    let edit = w
        .ann
        .post(
            &format!("{API}/{id}/edit"),
            json!({"title": "Changed", "status": "open", "priority": "low"}),
        )
        .await;
    assert_eq!(edit.status, 404, "{}", edit.json);
    assert_eq!(
        edit.json["error"],
        "You do not have permission to edit this issue."
    );
    let status = w
        .ann
        .post(&format!("{API}/{id}/status"), json!({"status": "resolved"}))
        .await;
    assert_eq!(status.status, 404, "{}", status.json);
    // The admin key deletes with the old API door.
    let admin_key = w.app.api_key(&w.admin, &["write:projects"]).await;
    assert_eq!(admin_key.delete(&format!("{API}/{id}")).await.status, 200);
}

#[tokio::test]
async fn detail_lists_tasks_projects_and_users_of_the_issue() {
    let w = world().await;
    let id = screen_issue(
        &w.boss,
        json!({"title": "Lamp out", "client_id": w.client_a, "project_id": w.project_a}),
    )
    .await;
    let first = w
        .boss
        .post(
            "/api/v1/tasks",
            json!({"name": "Old task", "project_id": w.project_a}),
        )
        .await;
    w.app.set_now("2026-03-04T10:05:00Z");
    let second = w
        .boss
        .post(
            "/api/v1/tasks",
            json!({"name": "New task", "project_id": w.project_a}),
        )
        .await;
    let detail = w.boss.get(&format!("{API}/{id}/detail")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    let tasks = detail.json["related_tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0]["name"], "New task");
    assert_eq!(tasks[0]["id"], second.json["task"]["id"]);
    assert_eq!(tasks[1]["name"], "Old task");
    assert_eq!(tasks[1]["id"], first.json["task"]["id"]);
    assert_eq!(tasks[0]["status_display"], "To Do");
    let projects = detail.json["projects"].as_array().unwrap();
    let names: Vec<&str> = projects
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"Harbour lease"));
    assert!(names.contains(&"Pier works"));
    assert!(!names.contains(&"Depot"));
    let users = detail.json["users"].as_array().unwrap();
    assert!(users.iter().any(|u| u["id"] == w.boss.user_id));

    let edit = w.boss.get(&format!("{API}/{id}/edit")).await;
    assert_eq!(edit.status, 200, "{}", edit.json);
    assert_eq!(edit.json["issue"]["id"], id);
    assert_eq!(edit.json["projects"].as_array().unwrap().len(), 2);

    let options = w.boss.get("/api/v1/issues/options").await;
    assert_eq!(options.status, 200, "{}", options.json);
    assert_eq!(options.json["clients"].as_array().unwrap().len(), 2);
    assert_eq!(options.json["projects"].as_array().unwrap().len(), 3);
    assert_eq!(options.json["locked_client"], Value::Null);
}

#[tokio::test]
async fn a_locked_client_fixes_the_client_of_a_new_issue() {
    let w = world().await;
    let client_a = w.client_a;
    w.app
        .write(move |tx| tx.set_setting("locked_client_id", &client_a.to_string()))
        .await;
    let options = w.boss.get("/api/v1/issues/options").await;
    assert_eq!(options.json["locked_client"]["name"], "Alpha");
    let wrong = w
        .boss
        .post(
            "/api/v1/issues/create",
            json!({"title": "Wrong", "client_id": w.client_b, "project_id": w.project_b}),
        )
        .await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
    assert_eq!(
        wrong.json["error"],
        "Selected project does not match the locked client."
    );
    let made = w
        .boss
        .post(
            "/api/v1/issues/create",
            json!({"title": "Fixed", "client_id": w.client_b}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["issue"]["client_id"], w.client_a);
}

#[tokio::test]
async fn changes_are_logged_and_announced_to_the_client_audience() {
    let w = world().await;
    let id = new_issue(
        &w.boss,
        json!({"client_id": w.client_a, "project_id": w.project_a, "title": "Logged"}),
    )
    .await;
    let _ = w
        .boss
        .post(&format!("{API}/{id}/priority"), json!({"priority": "high"}))
        .await;
    let key = w.app.api_key(&w.admin, &["write:projects"]).await;
    assert_eq!(key.delete(&format!("{API}/{id}")).await.status, 200);
    let events = w.app.events().await;
    let names: Vec<&str> = events
        .iter()
        .filter(|(n, _)| n.starts_with("issue."))
        .map(|(n, _)| n.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["issue.created", "issue.updated", "issue.deleted"]
    );
    for (_, payload) in events.iter().filter(|(n, _)| n.starts_with("issue.")) {
        assert_eq!(payload["id"], id);
        assert_eq!(payload["client_id"], w.client_a);
    }
    let changes: i64 = w
        .app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'issue' AND entity_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(
        changes >= 3,
        "the log has the create, the change and the delete"
    );
}
