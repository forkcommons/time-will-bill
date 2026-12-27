use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const API: &str = "/api/v1/tasks";

struct World {
    app: TestApp,
    ann: Client,
    bob: Client,
    boss: Client,
    admin: Client,
    project: i64,
    other_project: i64,
}

async fn world() -> World {
    let app = TestApp::new(vec![twb_tasks::area()]).await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.manager().await;
    let admin = app.admin().await;
    let owner = ann.user_id;
    let (project, other_project) = app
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
                (client, owner, now),
            )?;
            let project = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Pier works', ?1, 'active', ?2, ?3, ?3)",
                (client, owner, now),
            )?;
            let other_project = tx.last_insert_rowid();
            Ok((project, other_project))
        })
        .await;
    World {
        app,
        ann,
        bob,
        boss,
        admin,
        project,
        other_project,
    }
}

async fn make_task(who: &Client, project: i64, body: Value) -> i64 {
    let mut body = body;
    body["project_id"] = json!(project);
    let reply = who.post(API, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["task"]["id"].as_i64().unwrap()
}

async fn hours(
    app: &TestApp,
    user: i64,
    task: i64,
    project: i64,
    date: &'static str,
    seconds: i64,
    billable: bool,
) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                 duration_seconds, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4 || 'T08:00:00Z', ?4 || 'T09:00:00Z', ?5, ?6, ?7, ?7)",
            twb_core::rusqlite::params![user, project, task, date, seconds, billable, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn a_task_keeps_its_fields_checklist_dependencies_and_assignees() {
    let w = world().await;
    let (ann, bob) = (w.ann.clone(), w.bob.clone());
    let reply = ann
        .post(
            API,
            json!({
                "name": "  Review annexes  ",
                "project_id": w.project,
                "description": " Read the schedule first ",
                "priority": "high",
                "due_date": "2026-03-06",
                "estimated_hours": "4",
                "tags": "bug, lease",
                "color": "#3b82f6",
                "assignee_ids": [bob.user_id, bob.user_id],
                "default_billable": "yes",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let task = &reply.json["task"];
    let id = task["id"].as_i64().unwrap();
    assert_eq!(task["name"], "Review annexes");
    assert_eq!(task["description"], "Read the schedule first");
    assert_eq!(task["status"], "todo");
    assert_eq!(task["status_display"], "To Do");
    assert_eq!(task["priority"], "high");
    assert_eq!(task["priority_display"], "High");
    assert_eq!(task["estimated_hours"], json!(4));
    assert_eq!(task["due_date"], "2026-03-06");
    assert_eq!(task["tags"], "bug, lease");
    assert_eq!(task["tag_list"], json!(["bug", "lease"]));
    assert_eq!(task["assignee_ids"], json!([bob.user_id]));
    assert_eq!(task["assignees"][0]["username"], bob.username);
    assert_eq!(task["assigned_to"], bob.user_id);
    assert_eq!(task["default_billable"], "yes");
    assert_eq!(task["project_name"], "Harbour lease");
    assert_eq!(task["project_code"], "HARB");
    assert_eq!(task["is_active"], true);
    assert_eq!(task["is_blocked"], false);
    assert_eq!(task["is_overdue"], false);

    // Checklist: add, toggle, edit, reorder, delete.
    let first = ann
        .post(
            &format!("{API}/{id}/checklist"),
            json!({"text": "  Read it "}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    let item1 = first.json["item"]["id"].as_i64().unwrap();
    assert_eq!(first.json["item"]["text"], "Read it");
    assert_eq!(first.json["checklist"]["total"], 1);
    let second = ann
        .post(
            &format!("{API}/{id}/checklist"),
            json!({"text": "Call client"}),
        )
        .await;
    let item2 = second.json["item"]["id"].as_i64().unwrap();
    let toggled = ann
        .post(&format!("{API}/checklist/{item1}/toggle"), json!({}))
        .await;
    assert_eq!(toggled.json["item"]["is_done"], true);
    assert_eq!(toggled.json["checklist"]["done"], 1);
    assert_eq!(toggled.json["checklist"]["progress"], 50);
    let edited = ann
        .post(
            &format!("{API}/checklist/{item2}/edit"),
            json!({"text": "Call the client"}),
        )
        .await;
    assert_eq!(edited.json["item"]["text"], "Call the client");
    let reordered = ann
        .post(
            &format!("{API}/{id}/checklist/reorder"),
            json!({"item_ids": [item2, item1]}),
        )
        .await;
    assert_eq!(reordered.json["checklist"]["items"][0]["id"], item2);
    assert_eq!(reordered.json["checklist"]["items"][0]["position"], 0);

    // Dependencies: another task of the same project blocks this one.
    let blocker = make_task(&bob, w.project, json!({"name": "Check lease"})).await;
    let added = ann
        .post(
            &format!("{API}/{id}/dependencies"),
            json!({"depends_on_id": blocker}),
        )
        .await;
    assert_eq!(added.status, 200, "{}", added.json);
    assert_eq!(added.json["blocked_by"][0]["depends_on_id"], blocker);
    assert_eq!(
        added.json["blocked_by"][0]["depends_on_name"],
        "Check lease"
    );
    assert_eq!(
        added.json["blocked_by"][0]["dependency_type"],
        "finish_to_start"
    );
    let dep_id = added.json["blocked_by"][0]["id"].as_i64().unwrap();
    // Twice, itself and a cycle are refused.
    let twice = ann
        .post(
            &format!("{API}/{id}/dependencies"),
            json!({"depends_on_id": blocker}),
        )
        .await;
    assert_eq!(twice.status, 409, "{}", twice.json);
    let itself = ann
        .post(
            &format!("{API}/{id}/dependencies"),
            json!({"depends_on_id": id}),
        )
        .await;
    assert_eq!(itself.status, 400, "{}", itself.json);
    let cycle = bob
        .post(
            &format!("{API}/{blocker}/dependencies"),
            json!({"depends_on_id": id}),
        )
        .await;
    assert_eq!(cycle.status, 400, "{}", cycle.json);
    assert_eq!(
        cycle.json["fields"]["depends_on_id"],
        "That dependency would create a cycle"
    );
    let elsewhere = make_task(&ann, w.other_project, json!({"name": "Elsewhere"})).await;
    let wrong_project = ann
        .post(
            &format!("{API}/{id}/dependencies"),
            json!({"depends_on_id": elsewhere}),
        )
        .await;
    assert_eq!(wrong_project.status, 400);

    // Hours count towards tracked, billable and progress.
    hours(
        &w.app,
        bob.user_id,
        id,
        w.project,
        "2026-03-03",
        2 * 3600,
        true,
    )
    .await;
    hours(
        &w.app,
        bob.user_id,
        id,
        w.project,
        "2026-03-04",
        90 * 60,
        false,
    )
    .await;
    let detail = ann.get(&format!("{API}/{id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    let d = &detail.json;
    assert_eq!(d["task"]["total_hours"], json!(3.5));
    assert_eq!(d["task"]["total_billable_hours"], json!(2));
    assert_eq!(d["task"]["progress_percentage"], json!(87.5));
    assert_eq!(d["task"]["is_blocked"], true);
    assert_eq!(d["task"]["blocker_ids"], json!([blocker]));
    assert_eq!(d["checklist"]["total"], 2);
    assert_eq!(d["blocked_by"].as_array().unwrap().len(), 1);
    assert_eq!(d["time_entries"].as_array().unwrap().len(), 2);
    assert_eq!(d["siblings"].as_array().unwrap().len(), 1);
    assert_eq!(d["history"].as_array().unwrap().len(), 1);
    assert_eq!(d["history"][0]["action"], "created");
    assert_eq!(d["permissions"]["edit"], true);
    assert_eq!(d["permissions"]["delete"], true);
    let blocker_detail = bob.get(&format!("{API}/{blocker}")).await;
    assert_eq!(blocker_detail.json["blocks"][0]["task_id"], id);

    // Remove the dependency and the checklist item.
    let removed = ann
        .delete(&format!("{API}/{id}/dependencies/{dep_id}"))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    let gone = ann
        .post(&format!("{API}/checklist/{item1}/delete"), json!({}))
        .await;
    assert_eq!(gone.json["checklist"]["total"], 1);
}

#[tokio::test]
async fn the_list_filters_sorts_and_counts() {
    let w = world().await;
    let (ann, bob) = (w.ann.clone(), w.bob.clone());
    let a = make_task(
        &ann,
        w.project,
        json!({"name": "Alpha", "status": "todo", "priority": "low", "tags": "bug", "due_date": "2026-03-01", "assignee_ids": [bob.user_id]}),
    )
    .await;
    let _b = make_task(
        &ann,
        w.project,
        json!({"name": "Beta", "status": "review", "priority": "urgent", "tags": "ops", "due_date": "2026-03-10"}),
    )
    .await;
    let c = make_task(
        &bob,
        w.other_project,
        json!({"name": "Gamma", "status": "done", "priority": "high", "description": "find me"}),
    )
    .await;
    let list = ann.get(API).await;
    assert_eq!(list.status, 200, "{}", list.json);
    // ann sees own tasks only: Alpha and Beta, not Bob's Gamma.
    assert_eq!(list.json["total"], 2);
    assert_eq!(list.json["tasks"], list.json["items"]);
    let names: Vec<&str> = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Beta", "Alpha"]); // urgent before low
    assert_eq!(list.json["pagination"]["total"], 2);
    assert_eq!(list.json["pagination"]["per_page"], 50);
    assert_eq!(list.json["counts"]["todo"], 1);
    assert_eq!(list.json["counts"]["review"], 1);

    // The manager sees all three.
    let all = w.boss.get(API).await;
    assert_eq!(all.json["total"], 3);
    assert_eq!(all.json["per_page"], 50);

    let statuses = w.boss.get(&format!("{API}?status=todo,review")).await;
    assert_eq!(statuses.json["total"], 2);
    let active = w.boss.get(&format!("{API}?status=active")).await;
    assert_eq!(active.json["total"], 2);
    let single = w.boss.get(&format!("{API}?status=done")).await;
    assert_eq!(single.json["total"], 1);
    let by_priority = w.boss.get(&format!("{API}?priority=urgent")).await;
    assert_eq!(by_priority.json["total"], 1);
    let by_project = w
        .boss
        .get(&format!("{API}?project_id={}", w.other_project))
        .await;
    assert_eq!(by_project.json["total"], 1);
    assert_eq!(by_project.json["items"][0]["id"], c);
    let by_projects = w
        .boss
        .get(&format!(
            "{API}?project_ids={},{}",
            w.project, w.other_project
        ))
        .await;
    assert_eq!(by_projects.json["total"], 3);
    let by_assignee = w
        .boss
        .get(&format!("{API}?assigned_to_ids={}", bob.user_id))
        .await;
    assert_eq!(by_assignee.json["total"], 1);
    assert_eq!(by_assignee.json["items"][0]["id"], a);
    let by_tag = w.boss.get(&format!("{API}?tags=bug,ops")).await;
    assert_eq!(by_tag.json["total"], 2);
    let by_search = w.boss.get(&format!("{API}?q=find")).await;
    assert_eq!(by_search.json["total"], 1, "{}", by_search.json);
    assert_eq!(by_search.json["items"][0]["id"], c);
    let by_search_param = w.boss.get(&format!("{API}?search=Alpha")).await;
    assert_eq!(by_search_param.json["total"], 1);
    let overdue = w.boss.get(&format!("{API}?overdue=1")).await;
    assert_eq!(overdue.json["total"], 1);
    assert_eq!(overdue.json["items"][0]["id"], a);

    // My tasks: assigned or created by me.
    let mine = ann.get(&format!("{API}?mine=1")).await;
    assert_eq!(mine.json["total"], 2);
    let assigned = ann.get(&format!("{API}?mine=1&task_type=assigned")).await;
    assert_eq!(assigned.json["total"], 0);
    let created = ann.get(&format!("{API}?mine=1&task_type=created")).await;
    assert_eq!(created.json["total"], 2);
    let bob_assigned = bob.get(&format!("{API}?task_type=assigned")).await;
    assert_eq!(bob_assigned.json["total"], 1); // Only the task assigned to Bob; Gamma is his own creation
    assert_eq!(bob_assigned.json["items"][0]["id"], a);
    let bob_created = bob.get(&format!("{API}?task_type=created")).await;
    assert_eq!(bob_created.json["total"], 1);
    assert_eq!(bob_created.json["items"][0]["id"], c);

    // Sorting and paging.
    let sorted = w.boss.get(&format!("{API}?sort=name")).await;
    let names: Vec<&str> = sorted.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Alpha", "Beta", "Gamma"]);
    let paged = w
        .boss
        .get(&format!("{API}?sort=-name&per_page=2&page=2"))
        .await;
    assert_eq!(paged.json["total"], 3);
    assert_eq!(paged.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(paged.json["items"][0]["name"], "Alpha");
    assert_eq!(paged.json["pagination"]["has_prev"], true);
    assert_eq!(paged.json["pagination"]["next_page"], Value::Null);
    let bad_sort = w.boss.get(&format!("{API}?sort=secret")).await;
    assert_eq!(bad_sort.status, 400);
}

#[tokio::test]
async fn only_own_tasks_are_seen_and_another_row_is_not_found() {
    let w = world().await;
    let id = make_task(&w.ann, w.project, json!({"name": "Private"})).await;
    let path = format!("{API}/{id}");
    // Bob is neither creator nor assignee nor manager.
    assert_eq!(w.bob.get(&path).await.status, 404);
    assert_eq!(
        w.bob.put(&path, json!({"name": "Mine now"})).await.status,
        404
    );
    assert_eq!(w.bob.delete(&path).await.status, 404);
    assert_eq!(
        w.bob
            .post(&format!("{path}/status"), json!({"status": "in_progress"}))
            .await
            .status,
        404
    );
    assert_eq!(w.bob.get(API).await.json["total"], 0);
    // The manager may see and edit it.
    assert_eq!(w.boss.get(&path).await.status, 200);
    assert_eq!(w.boss.get(API).await.json["total"], 1);
    // An assignee sees it but a viewer cannot create.
    w.ann
        .post(
            &format!("{path}/assign"),
            json!({"assignee_ids": [w.bob.user_id]}),
        )
        .await;
    assert_eq!(w.bob.get(&path).await.status, 200);
    let viewer = w.app.role("viewer").await;
    let refused = viewer
        .post(API, json!({"name": "No", "project_id": w.project}))
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    let viewer_list = viewer.get(API).await;
    assert_eq!(viewer_list.status, 200);
    assert_eq!(viewer_list.json["total"], 0);
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let w = world().await;
    let ann = &w.ann;
    let _other = make_task(ann, w.other_project, json!({"name": "Other"})).await;
    for (body, field) in [
        (json!({"project_id": w.project}), "name"),
        (json!({"name": "  ", "project_id": w.project}), "name"),
        (
            json!({"name": "x".repeat(201), "project_id": w.project}),
            "name",
        ),
        (json!({"name": "No project"}), "project_id"),
        (
            json!({"name": "Bad priority", "project_id": w.project, "priority": "huge"}),
            "",
        ),
        (
            json!({"name": "Bad date", "project_id": w.project, "due_date": "tomorrow"}),
            "",
        ),
        (
            json!({"name": "Bad color", "project_id": w.project, "color": "blue"}),
            "color",
        ),
        (
            json!({"name": "Bad hours", "project_id": w.project, "estimated_hours": -1}),
            "estimated_hours",
        ),
        (
            json!({"name": "Bad billable", "project_id": w.project, "default_billable": "maybe"}),
            "",
        ),
    ] {
        let reply = ann.post(API, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
        if !field.is_empty() {
            assert!(
                reply.json["fields"][field].is_string(),
                "{body}: {}",
                reply.json
            );
        }
    }
    // A milestone of another project is refused too.
    let foreign = add_milestone(&w, w.other_project).await;
    let bad_rate = w
        .boss
        .post(
            API,
            json!({"name": "Bad rate", "project_id": w.project, "hourly_rate": -2}),
        )
        .await;
    assert_eq!(bad_rate.status, 400, "{}", bad_rate.json);
    assert_eq!(
        bad_rate.json["fields"]["hourly_rate"],
        "Invalid hourly rate format"
    );
    let foreign_milestone = ann
        .post(
            API,
            json!({"name": "Foreign milestone", "project_id": w.project, "milestone_id": 999}),
        )
        .await;
    assert_eq!(foreign_milestone.status, 400);
    assert_eq!(foreign_milestone.json["code"], "invalid_milestone");
    assert!(foreign_milestone.json["fields"]["milestone_id"].is_string());
    let bad = ann
        .post(
            API,
            json!({"name": "Wrong milestone", "project_id": w.project, "milestone_id": foreign}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert_eq!(bad.json["code"], "invalid_milestone");

    let id = make_task(ann, w.project, json!({"name": "Good"})).await;
    let path = format!("{API}/{id}");
    assert_eq!(ann.put(&path, json!({"name": ""})).await.status, 400);
    assert_eq!(
        ann.put(&path, json!({"priority": "mega"})).await.status,
        400
    );
    assert_eq!(
        ann.put(&path, json!({"status": "nowhere"})).await.status,
        400
    );
    assert_eq!(
        ann.put(&path, json!({"due_date": "next week"}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.put(&path, json!({"assignee_ids": [99999]}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.post(&format!("{path}/status"), json!({"status": "nowhere"}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.post(&format!("{path}/priority"), json!({"priority": "mega"}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.post(&format!("{path}/checklist"), json!({"text": "  "}))
            .await
            .status,
        400
    );
    assert_eq!(ann.get(&format!("{API}/not-a-number")).await.status, 404);
    assert_eq!(ann.get(&format!("{API}/99999")).await.status, 404);
    assert_eq!(
        ann.post(API, json!({"name": "No project id"})).await.status,
        400
    );
    let missing_project = ann
        .post(API, json!({"name": "Ghost", "project_id": 99999}))
        .await;
    assert_eq!(missing_project.status, 404);
}

async fn add_milestone(w: &World, project: i64) -> i64 {
    let reply = w
        .boss
        .post(
            &format!("/api/v1/projects/{project}/milestones"),
            json!({"name": "Opening"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["milestone"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn status_changes_follow_the_rules_and_announce_events() {
    let w = world().await;
    let ann = &w.ann;
    let id = make_task(ann, w.project, json!({"name": "Flow"})).await;
    let path = format!("{API}/{id}/status");

    let started = ann.post(&path, json!({"status": "in_progress"})).await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["task"]["status"], "in_progress");
    assert!(started.json["task"]["started_at"].is_string());
    let paused = ann.post(&path, json!({"status": "todo"})).await;
    assert_eq!(paused.json["task"]["status"], "todo");
    let review = ann.post(&path, json!({"status": "review"})).await;
    assert_eq!(review.json["task"]["status"], "review");
    let done = ann.post(&path, json!({"status": "done"})).await;
    assert_eq!(done.json["task"]["status"], "done");
    assert!(done.json["task"]["completed_at"].is_string());
    // A completed task cannot be cancelled, but it can be reopened.
    let cancel = ann.post(&path, json!({"status": "cancelled"})).await;
    assert_eq!(cancel.status, 400, "{}", cancel.json);
    let reopen = ann.post(&path, json!({"status": "in_progress"})).await;
    assert_eq!(reopen.status, 200, "{}", reopen.json);
    assert_eq!(reopen.json["task"]["status"], "in_progress");
    assert_eq!(reopen.json["task"]["completed_at"], Value::Null);
    let cancelled = ann.post(&path, json!({"status": "cancelled"})).await;
    assert_eq!(cancelled.json["task"]["status"], "cancelled");
    let complete = ann.post(&path, json!({"status": "done"})).await;
    assert_eq!(complete.status, 400, "{}", complete.json);

    // Blocked tasks cannot start.
    let first = make_task(ann, w.project, json!({"name": "Waiting"})).await;
    let blocker = make_task(ann, w.project, json!({"name": "Blocker"})).await;
    ann.post(
        &format!("{API}/{first}/dependencies"),
        json!({"depends_on_id": blocker}),
    )
    .await;
    let blocked = ann
        .post(
            &format!("{API}/{first}/status"),
            json!({"status": "in_progress"}),
        )
        .await;
    assert_eq!(blocked.status, 400, "{}", blocked.json);
    assert!(
        blocked.json["error"]
            .as_str()
            .unwrap()
            .contains("Waiting on: Blocker")
    );
    ann.post(
        &format!("{API}/{blocker}/status"),
        json!({"status": "done"}),
    )
    .await;
    let now_ok = ann
        .post(
            &format!("{API}/{first}/status"),
            json!({"status": "in_progress"}),
        )
        .await;
    assert_eq!(now_ok.status, 200, "{}", now_ok.json);

    // WIP limit from a Kanban column.
    w.app
        .write(|tx| {
            let now = tx.now();
            for (key, label, pos, wip) in [
                ("todo", "To Do", 0, None),
                ("in_progress", "In Progress", 1, None),
                ("review", "Review", 2, Some(1)),
                ("done", "Done", 3, None),
                ("cancelled", "Cancelled", 4, None),
            ] {
                tx.execute(
                    "INSERT INTO kanban_columns (project_id, \"key\", label, position, is_active, wip_limit, created_at, updated_at)
                     VALUES (NULL, ?1, ?2, ?3, 1, ?4, ?5, ?5)",
                    twb_core::rusqlite::params![key, label, pos, wip, now],
                )?;
            }
            Ok(())
        })
        .await;
    let one = make_task(ann, w.project, json!({"name": "One"})).await;
    let two = make_task(ann, w.project, json!({"name": "Two"})).await;
    assert_eq!(
        ann.post(&format!("{API}/{one}/status"), json!({"status": "review"}))
            .await
            .status,
        200
    );
    let wip = ann
        .post(&format!("{API}/{two}/status"), json!({"status": "review"}))
        .await;
    assert_eq!(wip.status, 409, "{}", wip.json);
    assert_eq!(wip.json["code"], "WIP_LIMIT");
    // Moving the task that is already in review does not trip the limit.
    assert_eq!(
        ann.post(&format!("{API}/{one}/status"), json!({"status": "review"}))
            .await
            .status,
        200
    );

    let events = w.app.events().await;
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"task.status_changed"));
    assert!(names.contains(&"task.completed"));
    let completed = events.iter().find(|(n, _)| n == "task.completed").unwrap();
    assert_eq!(completed.1["new_status"], "done");
    assert_eq!(completed.1["task"]["id"], id);
    assert_eq!(completed.1["task_id"], id);
}

#[tokio::test]
async fn editing_replaces_assignees_merges_custom_fields_and_clears_values() {
    let w = world().await;
    let ann = &w.ann;
    let owner = ann.user_id;
    w.app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO custom_field_definitions (field_key, entity_type, label, is_mandatory, is_active, \"order\", created_by, created_at, updated_at)
                 VALUES ('area', 'task', 'Area', 1, 1, 0, ?1, ?2, ?2)",
                (owner, tx.now()),
            )?;
            Ok(())
        })
        .await;
    let missing = ann
        .post(
            API,
            json!({"name": "Needs field", "project_id": w.project, "custom_fields": {}}),
        )
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert!(
        missing.json["fields"]["custom_field_area"]
            .as_str()
            .unwrap()
            .contains("Area")
    );

    let created = ann
        .post(
            API,
            json!({
                "name": "With fields",
                "project_id": w.project,
                "custom_fields": {"area": "North"},
                "due_date": "2026-03-10",
                "description": "First",
                "tags": "a",
                "color": "#112233",
                "assignee_ids": [w.bob.user_id],
                "milestone_id": null,
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["task"]["id"].as_i64().unwrap();
    assert_eq!(
        created.json["task"]["custom_fields"],
        json!({"area": "North"})
    );
    let path = format!("{API}/{id}");

    let updated = ann
        .put(
            &path,
            json!({
                "name": "With fields 2",
                "description": null,
                "due_date": null,
                "tags": "",
                "color": "",
                "custom_fields": {"extra": "x"},
                "estimate": null,
                "assignee_ids": [w.ann.user_id, w.boss.user_id],
            }),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    let task = &updated.json["task"];
    assert_eq!(task["name"], "With fields 2");
    assert_eq!(task["description"], Value::Null);
    assert_eq!(task["due_date"], Value::Null);
    assert_eq!(task["tags"], Value::Null);
    assert_eq!(task["color"], Value::Null);
    assert_eq!(
        task["custom_fields"],
        json!({"area": "North", "extra": "x"})
    );
    assert_eq!(task["assignee_ids"], json!([w.ann.user_id, w.boss.user_id]));

    // The single-assignee legacy field replaces the set.
    let one = ann
        .patch(&path, json!({"assignee_id": w.bob.user_id}))
        .await;
    assert_eq!(one.json["task"]["assignee_ids"], json!([w.bob.user_id]));

    // Clearing hours with null works; a wrong custom field value is refused.
    let est = ann.put(&path, json!({"estimated_hours": "2.5"})).await;
    assert_eq!(est.json["task"]["estimated_hours"], json!(2.5));
    let cleared = ann.put(&path, json!({"estimated_hours": null})).await;
    assert_eq!(cleared.json["task"]["estimated_hours"], Value::Null);
    let empty_field = ann
        .patch(&path, json!({"custom_fields": {"area": ""}}))
        .await;
    assert_eq!(empty_field.status, 400, "{}", empty_field.json);
    // A mandatory field is not enforced when the change does not touch custom fields.
    assert_eq!(
        ann.patch(&path, json!({"priority": "low"})).await.status,
        200
    );
}

#[tokio::test]
async fn hidden_prices_stay_hidden_and_only_project_editors_set_rates() {
    let w = world().await;
    // The manager edits project rates and sees prices.
    let reply = w
        .boss
        .post(
            API,
            json!({"name": "Priced", "project_id": w.project, "hourly_rate": "123.456", "assignee_ids": [w.ann.user_id]}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["task"]["hourly_rate"], json!(123.46));
    let id = reply.json["task"]["id"].as_i64().unwrap();
    // Ann is an assignee, so she sees the task but not its price.
    let mine = w.ann.get(&format!("{API}/{id}")).await;
    assert_eq!(mine.status, 200);
    assert_eq!(mine.json["task"]["hourly_rate"], Value::Null);
    let list = w.ann.get(API).await;
    assert_eq!(list.json["items"][0]["hourly_rate"], Value::Null);
    // Ann may not set a rate on a task: the door refuses it with a clear message, not a silent drop.
    let refused = w
        .ann
        .post(
            API,
            json!({"name": "Priced by Ann", "project_id": w.project, "hourly_rate": "50"}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    assert_eq!(
        refused.json["code"], "price_not_allowed",
        "{}",
        refused.json
    );
    let own = make_task(&w.ann, w.project, json!({"name": "Own"})).await;
    let own_detail = w.ann.get(&format!("{API}/{own}")).await;
    assert_eq!(own_detail.json["task"]["hourly_rate"], Value::Null);
    let patch_refused = w
        .ann
        .patch(&format!("{API}/{own}"), json!({"hourly_rate": "50"}))
        .await;
    assert_eq!(patch_refused.status, 403, "{}", patch_refused.json);
    assert_eq!(
        patch_refused.json["code"], "price_not_allowed",
        "{}",
        patch_refused.json
    );
    assert_eq!(
        w.boss.get(&format!("{API}/{own}")).await.json["task"]["hourly_rate"],
        Value::Null
    );
    // The manager sees the price of the first task and can set one.
    let seen = w.boss.get(&format!("{API}/{id}")).await;
    assert_eq!(seen.json["task"]["hourly_rate"], json!(123.46));
    w.boss
        .patch(&format!("{API}/{own}"), json!({"hourly_rate": "75"}))
        .await;
    assert_eq!(
        w.boss.get(&format!("{API}/{own}")).await.json["task"]["hourly_rate"],
        json!(75)
    );
    // A person who lacks see_prices may send the value that is already saved back; a different
    // value is refused and never written.
    let editor = w
        .app
        .with_permissions(&[
            "view_all_tasks",
            "edit_all_tasks",
            "edit_projects",
            "view_all_projects",
            "view_clients",
            "view_all_clients",
        ])
        .await;
    let same = editor
        .patch(&format!("{API}/{id}"), json!({"hourly_rate": "123.46"}))
        .await;
    assert_eq!(same.status, 200, "{}", same.json);
    let other = editor
        .patch(&format!("{API}/{id}"), json!({"hourly_rate": "99"}))
        .await;
    assert_eq!(other.status, 403, "{}", other.json);
    assert_eq!(other.json["code"], "price_not_allowed", "{}", other.json);
    assert_eq!(
        w.boss.get(&format!("{API}/{id}")).await.json["task"]["hourly_rate"],
        json!(123.46)
    );
    // The CSV has no price column at all.
    let csv = w.boss.get(&format!("{API}/export")).await;
    let text = csv.text();
    assert!(
        !text.contains("123.46") && !text.contains("hourly_rate"),
        "{text}"
    );
}

#[tokio::test]
async fn bulk_actions_update_skip_and_count() {
    let w = world().await;
    let ann = &w.ann;
    let a = make_task(ann, w.project, json!({"name": "Bulk A"})).await;
    let b = make_task(ann, w.project, json!({"name": "Bulk B"})).await;
    let bobs = make_task(&w.bob, w.project, json!({"name": "Bob's"})).await;

    // Give Bob's task an hour so it cannot be deleted.
    hours(
        &w.app,
        w.bob.user_id,
        bobs,
        w.project,
        "2026-03-03",
        3600,
        true,
    )
    .await;

    let status = ann
        .post(
            &format!("{API}/bulk-status"),
            json!({"task_ids": [a, b, bobs], "status": "review"}),
        )
        .await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["success"], true);
    assert_eq!(status.json["updated"], 2);
    assert_eq!(status.json["skipped"], 0); // a task this person cannot see is left alone
    assert_eq!(
        ann.get(&format!("{API}/{a}")).await.json["task"]["status"],
        "review"
    );
    assert_eq!(
        w.bob.get(&format!("{API}/{bobs}")).await.json["task"]["status"],
        "todo"
    );

    let priority = ann
        .post(
            &format!("{API}/bulk-priority"),
            json!({"task_ids[]": [a, b], "priority": "urgent"}),
        )
        .await;
    assert_eq!(priority.json["updated"], 2, "{}", priority.json);
    assert_eq!(
        ann.get(&format!("{API}/{a}")).await.json["task"]["priority"],
        "urgent"
    );
    let bad_priority = ann
        .post(
            &format!("{API}/bulk-priority"),
            json!({"task_ids": [a], "priority": "mega"}),
        )
        .await;
    assert_eq!(bad_priority.status, 400);

    let due = ann
        .post(
            &format!("{API}/bulk-due-date"),
            json!({"task_ids": [a, b], "due_date": "2026-03-20"}),
        )
        .await;
    assert_eq!(due.json["updated"], 2, "{}", due.json);
    assert_eq!(
        ann.get(&format!("{API}/{b}")).await.json["task"]["due_date"],
        "2026-03-20"
    );
    let no_date = ann
        .post(&format!("{API}/bulk-due-date"), json!({"task_ids": [a]}))
        .await;
    assert_eq!(no_date.status, 400);

    let assigned = ann
        .post(
            &format!("{API}/bulk-assign"),
            json!({"task_ids": [a, b], "assignee_ids": [w.bob.user_id]}),
        )
        .await;
    assert_eq!(assigned.json["updated"], 2, "{}", assigned.json);
    assert_eq!(
        ann.get(&format!("{API}/{a}")).await.json["task"]["assignee_ids"],
        json!([w.bob.user_id])
    );
    let nobody = ann
        .post(&format!("{API}/bulk-assign"), json!({"task_ids": [a]}))
        .await;
    assert_eq!(nobody.status, 400);

    let moved = ann
        .post(
            &format!("{API}/bulk-move-project"),
            json!({"task_ids": [a, b], "project_id": w.other_project}),
        )
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    assert_eq!(moved.json["updated"], 2);
    assert_eq!(moved.json["entries_left"], 0);
    assert_eq!(
        ann.get(&format!("{API}/{a}")).await.json["task"]["project_id"],
        w.other_project
    );
    let no_project = ann
        .post(
            &format!("{API}/bulk-move-project"),
            json!({"task_ids": [a]}),
        )
        .await;
    assert_eq!(no_project.status, 400);

    let deleted = ann
        .post(
            &format!("{API}/bulk-delete"),
            json!({"task_ids": [a, b, bobs]}),
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["updated"], 2);
    assert_eq!(deleted.json["skipped"], 0);
    assert_eq!(ann.get(&format!("{API}/{a}")).await.status, 404);
    assert_eq!(w.bob.get(&format!("{API}/{bobs}")).await.status, 200);
    let empty = ann
        .post(&format!("{API}/bulk-delete"), json!({"task_ids": []}))
        .await;
    assert_eq!(empty.status, 400);

    // The manager may delete Bob's task only when it has no hours; this one has hours.
    let refused = w.boss.delete(&format!("{API}/{bobs}")).await;
    assert_eq!(refused.status, 409, "{}", refused.json);
}

#[tokio::test]
async fn every_change_is_logged_and_announced() {
    let w = world().await;
    let ann = &w.ann;
    let id = make_task(ann, w.project, json!({"name": "Logged"})).await;
    ann.post(
        &format!("{API}/{id}/status"),
        json!({"status": "in_progress"}),
    )
    .await;
    ann.post(
        &format!("{API}/{id}/assign"),
        json!({"assignee_ids": [w.bob.user_id]}),
    )
    .await;
    ann.put(&format!("{API}/{id}"), json!({"name": "Logged 2"}))
        .await;
    ann.delete(&format!("{API}/{id}")).await;
    let names: Vec<String> = w.app.events().await.into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        [
            "task.created",
            "task.status_changed",
            "task.assigned",
            "task.updated",
            "task.deleted"
        ]
    );
    let user = ann.user_id;
    let (actions, before, agent): (Vec<String>, String, Option<String>) = w
        .app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'task' AND user_id = ?1 ORDER BY id",
            )?;
            let actions = q
                .query_map([user], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            let before = r.query_row(
                "SELECT full_old_state FROM audit_logs WHERE action = 'updated' AND entity_type = 'task' ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )?;
            let agent = r.query_row(
                "SELECT user_agent FROM audit_logs WHERE entity_type = 'task' ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )?;
            Ok((actions, before, agent))
        })
        .await;
    assert_eq!(
        actions,
        ["created", "updated", "updated", "updated", "deleted"]
    );
    assert!(before.contains("\"name\":\"Logged\""), "{before}");
    assert!(agent.is_none());
}

#[tokio::test]
async fn assigning_mails_only_people_who_want_it() {
    let w = world().await;
    w.app
        .write(|tx| tx.set_setting("app_base_url", "https://office.example.test"))
        .await;
    let id = make_task(
        &w.boss,
        w.project,
        json!({"name": "Mailed", "assignee_ids": [w.ann.user_id]}),
    )
    .await;
    let mails = w.app.mails().await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].to.len(), 1);
    assert!(mails[0].to[0].ends_with("@example.test"));
    assert!(mails[0].subject.contains("Mailed"));
    assert!(mails[0].text.contains("Harbour lease"));
    assert!(
        mails[0]
            .text
            .contains(&format!("https://office.example.test/tasks/{id}")),
        "{}",
        mails[0].text
    );
    assert!(mails[0].html.is_some());

    // Ann turns the notification off.
    let settings = w
        .ann
        .put(
            "/api/v1/settings/tasks",
            json!({
                "notification_task_assigned": false,
                "notification_task_comments": true,
            }),
        )
        .await;
    assert_eq!(settings.status, 200, "{}", settings.json);
    assert_eq!(settings.json["notification_task_assigned"], false);
    let id2 = make_task(
        &w.boss,
        w.project,
        json!({"name": "Quiet", "assignee_ids": [w.ann.user_id]}),
    )
    .await;
    let mails = w.app.mails().await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_ne!(id, id2);
    // Assigning yourself does not mail you.
    make_task(
        &w.boss,
        w.project,
        json!({"name": "Self", "assignee_ids": [w.boss.user_id]}),
    )
    .await;
    assert_eq!(w.app.mails().await.len(), 1);
}

#[tokio::test]
async fn the_deadline_job_warns_once_a_day_and_upcoming_lists_near_deadlines() {
    let w = world().await;
    // Today is Wed 2026-03-04. Tomorrow is 2026-03-05.
    let due_tomorrow = make_task(
        &w.ann,
        w.project,
        json!({"name": "Due tomorrow", "due_date": "2026-03-05", "assignee_ids": [w.ann.user_id]}),
    )
    .await;
    let _later = make_task(
        &w.ann,
        w.project,
        json!({"name": "Due next week", "due_date": "2026-03-12"}),
    )
    .await;
    let done = make_task(
        &w.ann,
        w.project,
        json!({"name": "Done", "due_date": "2026-03-05"}),
    )
    .await;
    w.ann
        .post(&format!("{API}/{done}/status"), json!({"status": "done"}))
        .await;
    w.app.run_job("check_task_deadlines").await;
    let warnings: Vec<Value> = w
        .app
        .events()
        .await
        .into_iter()
        .filter(|(n, _)| n == "task.deadline_approaching")
        .map(|(_, p)| p)
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0]["task_id"], due_tomorrow);
    assert_eq!(warnings[0]["user_id"], w.ann.user_id);
    assert_eq!(warnings[0]["task"]["name"], "Due tomorrow");
    // Running the job again the same day adds nothing.
    w.app.run_job("check_task_deadlines").await;
    let again: Vec<_> = w
        .app
        .events()
        .await
        .into_iter()
        .filter(|(n, _)| n == "task.deadline_approaching")
        .collect();
    assert_eq!(again.len(), 1);

    let upcoming = w.ann.get(&format!("{API}/deadlines")).await;
    assert_eq!(upcoming.status, 200, "{}", upcoming.json);
    let list = upcoming.json.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["task_id"], due_tomorrow);
    assert_eq!(list[0]["due_date"], "2026-03-05T23:59:59Z");
    assert_eq!(list[0]["project_name"], "Harbour lease");
    // Bob has no task of his own due soon.
    let none = w.bob.get(&format!("{API}/deadlines")).await;
    assert_eq!(none.json.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn milestones_follow_tasks_and_edit_rights() {
    let w = world().await;
    // Ann may see milestones of her project but not create them (no edit_projects).
    let denied = w
        .ann
        .post(
            &format!("/api/v1/projects/{}/milestones", w.project),
            json!({"name": "Denied"}),
        )
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    // The manager creates them.
    let create = w
        .boss
        .post(
            &format!("/api/v1/projects/{}/milestones", w.project),
            json!({"name": "  Opening  ", "description": " First phase ", "due_date": "2026-04-01", "status": "upcoming"}),
        )
        .await;
    assert_eq!(create.status, 201, "{}", create.json);
    let milestone = &create.json["milestone"];
    let id = milestone["id"].as_i64().unwrap();
    assert_eq!(milestone["name"], "Opening");
    assert_eq!(milestone["description"], "First phase");
    assert_eq!(milestone["due_date"], "2026-04-01");
    assert_eq!(milestone["status"], "upcoming");
    assert_eq!(milestone["task_count"], 0);
    assert_eq!(milestone["progress_percentage"], 0);
    assert_eq!(milestone["is_overdue"], false);
    let missed = w
        .boss
        .post(
            &format!("/api/v1/projects/{}/milestones", w.project),
            json!({"name": "Late", "due_date": "2026-01-01"}),
        )
        .await;
    let missed_id = missed.json["milestone"]["id"].as_i64().unwrap();

    // A task linked to the milestone moves it to in_progress, then completed.
    let task = make_task(
        &w.ann,
        w.project,
        json!({"name": "Phase work", "milestone_id": id}),
    )
    .await;
    let list = w
        .ann
        .get(&format!("/api/v1/projects/{}/milestones", w.project))
        .await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["project"]["name"], "Harbour lease");
    assert_eq!(list.json["can_edit"], false);
    let by_id = |list: &Value, want: i64| -> Value {
        list["milestones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == want)
            .cloned()
            .unwrap()
    };
    assert_eq!(by_id(&list.json, id)["status"], "in_progress");
    assert_eq!(by_id(&list.json, id)["task_count"], 1);
    assert_eq!(by_id(&list.json, missed_id)["status"], "missed");
    assert_eq!(by_id(&list.json, missed_id)["is_overdue"], true);
    w.ann
        .post(&format!("{API}/{task}/status"), json!({"status": "done"}))
        .await;
    let list = w
        .ann
        .get(&format!("/api/v1/projects/{}/milestones", w.project))
        .await;
    assert_eq!(by_id(&list.json, id)["status"], "completed");
    assert_eq!(by_id(&list.json, id)["progress_percentage"], 100);
    assert_eq!(by_id(&list.json, id)["completed_task_count"], 1);

    // Edit as manager; a wrong date or empty name is refused.
    let detail = w.ann.get(&format!("/api/v1/milestones/{id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["can_edit"], false);
    assert_eq!(detail.json["project"]["id"], w.project);
    let updated = w
        .boss
        .put(
            &format!("/api/v1/milestones/{id}"),
            json!({"name": "Opening 2", "description": "", "due_date": "2026-05-01", "status": "upcoming"}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["milestone"]["name"], "Opening 2");
    assert_eq!(updated.json["milestone"]["description"], Value::Null);
    assert_eq!(updated.json["milestone"]["due_date"], "2026-05-01");
    assert_eq!(updated.json["milestone"]["status"], "upcoming");
    assert_eq!(
        w.boss
            .put(&format!("/api/v1/milestones/{id}"), json!({"name": "  "}))
            .await
            .status,
        400
    );
    assert_eq!(
        w.boss
            .post(
                &format!("/api/v1/projects/{}/milestones", w.project),
                json!({"name": "Bad", "due_date": "soon"}),
            )
            .await
            .status,
        400
    );
    assert_eq!(
        w.ann
            .delete(&format!("/api/v1/milestones/{id}"))
            .await
            .status,
        403
    );
    // Delete unlinks tasks.
    let deleted = w.boss.delete(&format!("/api/v1/milestones/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(
        w.ann.get(&format!("/api/v1/milestones/{id}")).await.status,
        404
    );
    assert_eq!(
        w.ann.get(&format!("{API}/{task}")).await.json["task"]["milestone_id"],
        Value::Null
    );
    // Bob cannot see the milestones of a project that is not his.
    assert_eq!(
        w.bob
            .get(&format!("/api/v1/projects/{}/milestones", w.project))
            .await
            .status,
        404
    );
    assert_eq!(
        w.bob
            .get(&format!("/api/v1/milestones/{missed_id}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn the_old_json_doors_keep_their_shapes() {
    let w = world().await;
    let ann = &w.ann;
    let id = make_task(
        ann,
        w.project,
        json!({"name": "Old door", "due_date": "2026-03-05"}),
    )
    .await;
    let done = make_task(ann, w.project, json!({"name": "Finished"})).await;
    ann.post(&format!("{API}/{done}/status"), json!({"status": "done"}))
        .await;

    // GET /api/tasks?project_id= (active tasks by default, or a status)
    let active = ann
        .get(&format!("/api/tasks?project_id={}", w.project))
        .await;
    assert_eq!(active.status, 200, "{}", active.json);
    let tasks = active.json["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["id"], id);
    assert_eq!(tasks[0]["name"], "Old door");
    assert!(tasks[0].get("description").is_none());
    let with_done = ann
        .get(&format!("/api/tasks?project_id={}&status=done", w.project))
        .await;
    assert_eq!(with_done.json["tasks"][0]["id"], done);
    let missing_project = ann.get("/api/tasks").await;
    assert_eq!(missing_project.status, 400);
    assert!(
        missing_project.json["error"]
            .as_str()
            .unwrap()
            .contains("project_id")
    );
    let unknown_project = ann.get("/api/tasks?project_id=99999").await;
    assert_eq!(unknown_project.status, 400);
    assert_eq!(unknown_project.json["error"], "Invalid project");

    // GET /api/projects/{id}/tasks: all statuses by name.
    let project_tasks = ann.get(&format!("/api/projects/{}/tasks", w.project)).await;
    assert_eq!(project_tasks.status, 200, "{}", project_tasks.json);
    assert_eq!(project_tasks.json["success"], true);
    let rows = project_tasks.json["tasks"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], "Finished");
    assert!(rows[0].get("description").is_some());
    assert_eq!(ann.get("/api/projects/99999/tasks").await.status, 404);

    // GET /api/tasks/{id}: the task at the top level, 403 for a stranger.
    let one = ann.get(&format!("/api/tasks/{id}")).await;
    assert_eq!(one.status, 200, "{}", one.json);
    assert_eq!(one.json["id"], id);
    assert_eq!(one.json["name"], "Old door");
    let stranger = w.bob.get(&format!("/api/tasks/{id}")).await;
    assert_eq!(stranger.status, 403);
    assert_eq!(stranger.json["error"], "Access denied");
    assert_eq!(ann.get("/api/tasks/99999").await.status, 404);

    // PUT /api/tasks/{id}/status
    let started = ann
        .put(
            &format!("/api/tasks/{id}/status"),
            json!({"status": "in_progress"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true);
    assert_eq!(started.json["task"]["status"], "in_progress");
    assert_eq!(
        ann.put(
            &format!("/api/tasks/{id}/status"),
            json!({"status": "bogus"})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        w.bob
            .put(
                &format!("/api/tasks/{id}/status"),
                json!({"status": "done"})
            )
            .await
            .status,
        403
    );

    // POST /api/tasks/create assigns the task to the person who made it.
    let inline = ann
        .post(
            "/api/tasks/create",
            json!({"name": "  Inline  ", "project_id": w.project}),
        )
        .await;
    assert_eq!(inline.status, 201, "{}", inline.json);
    assert_eq!(inline.json["success"], true);
    assert_eq!(inline.json["name"], "Inline");
    assert_eq!(inline.json["task"]["assignee_ids"], json!([ann.user_id]));
    assert_eq!(
        ann.post("/api/tasks/create", json!({"name": "No project"}))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.post(
            "/api/tasks/create",
            json!({"name": "Ghost", "project_id": 99999})
        )
        .await
        .status,
        404
    );

    // GET /api/deadlines/upcoming is a plain array.
    let deadlines = ann.get("/api/deadlines/upcoming").await;
    assert_eq!(deadlines.status, 200, "{}", deadlines.json);
    assert_eq!(deadlines.json.as_array().unwrap().len(), 1);
    assert_eq!(deadlines.json[0]["task_id"], id);
}

#[tokio::test]
async fn the_doors_are_closed_without_sign_in_key_scope_or_module() {
    let w = world().await;
    let ann = &w.ann;
    assert_eq!(w.app.anonymous().get(API).await.status, 401);
    let reader = w.app.api_key(ann, &["read:tasks"]).await;
    assert_eq!(reader.get(API).await.status, 200);
    assert_eq!(reader.get(&format!("{API}/options")).await.status, 403);
    assert_eq!(
        reader
            .post(API, json!({"name": "Keyed", "project_id": w.project}))
            .await
            .status,
        403
    );
    let writer = w.app.api_key(ann, &["write:tasks"]).await;
    assert_eq!(writer.get(API).await.status, 403);
    let created = writer
        .post(API, json!({"name": "Keyed", "project_id": w.project}))
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert_eq!(
        ann.clone()
            .without_header("x-twb")
            .post(API, json!({"name": "Forged", "project_id": w.project}))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn the_csv_export_uses_the_filters() {
    let w = world().await;
    let id = make_task(
        &w.boss,
        w.project,
        json!({"name": "Exported", "tags": "alpha", "estimated_hours": "2", "assignee_ids": [w.ann.user_id], "due_date": "2026-03-09", "hourly_rate": "99.99"}),
    )
    .await;
    hours(
        &w.app,
        w.ann.user_id,
        id,
        w.project,
        "2026-03-04",
        5400,
        true,
    )
    .await;
    make_task(
        &w.boss,
        w.project,
        json!({"name": "Hidden by filter", "tags": "beta"}),
    )
    .await;
    let reply = w.boss.get(&format!("{API}/export?tags=alpha")).await;
    assert_eq!(reply.status, 200);
    assert!(
        reply
            .headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/csv")
    );
    let text = reply.text();
    assert!(text.starts_with('\u{feff}'), "BOM");
    assert!(text.contains("ID,Name,Description,Project,Status,Priority,Tags,Assigned To,Created By,Due Date,Estimated Hours,Tracked Hours,Created At,Updated At"), "{text}");
    assert!(text.contains("Exported"), "{text}");
    assert!(text.contains(",1.5,"), "{text}");
    assert!(!text.contains("Hidden by filter"), "{text}");
    assert!(!text.contains("99.99"), "{text}");
}

#[tokio::test]
async fn the_options_list_projects_users_columns_fields_and_tags() {
    let w = world().await;
    make_task(
        &w.ann,
        w.project,
        json!({"name": "Tagged", "tags": "lease, urgent"}),
    )
    .await;
    let owner = w.ann.user_id;
    w.app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO custom_field_definitions (field_key, entity_type, label, description, is_mandatory, is_active, \"order\", created_by, created_at, updated_at)
                 VALUES ('region', 'task', 'Region', 'Where the work is', 1, 1, 0, ?1, ?2, ?2)",
                (owner, tx.now()),
            )?;
            Ok(())
        })
        .await;
    let options = w.ann.get(&format!("{API}/options")).await;
    assert_eq!(options.status, 200, "{}", options.json);
    let projects = options.json["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    let harbour = projects.iter().find(|p| p["id"] == w.project).unwrap();
    assert_eq!(harbour["name"], "Harbour lease");
    assert_eq!(harbour["code"], "HARB");
    assert_eq!(harbour["client_name"], "Example Client");
    assert_eq!(harbour["can_edit_rates"], false);
    let boss_options = w.boss.get(&format!("{API}/options")).await;
    let boss_harbour = boss_options.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == w.project)
        .unwrap()
        .clone();
    assert_eq!(boss_harbour["can_edit_rates"], true);
    let users = options.json["users"].as_array().unwrap();
    assert!(
        users
            .iter()
            .any(|u| u["id"] == w.ann.user_id && u["username"] == w.ann.username)
    );
    assert_eq!(options.json["custom_fields"][0]["field_key"], "region");
    assert_eq!(options.json["custom_fields"][0]["is_mandatory"], true);
    assert_eq!(options.json["tags"], json!(["lease", "urgent"]));
    assert!(options.json["kanban_columns"].is_array());
    assert!(options.json["milestones"].is_array());
    // Bob is not limited, so he sees the projects too; a stranger's view stays clean.
    let bob_options = w.bob.get(&format!("{API}/options")).await;
    assert_eq!(bob_options.json["projects"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn saving_through_the_public_api_creates_and_updates_a_task() {
    let w = world().await;
    let ann_id = w.ann.user_id;
    let project = w.project;
    let (created, updated, system_made) = w
        .app
        .write(move |tx| {
            let user = twb_core::User::load(tx, ann_id)?.unwrap();
            let created = twb_tasks::save_task(
                tx,
                Some(&user),
                twb_tasks::store::TaskSave {
                    name: Some("From Kanban".into()),
                    project_id: Some(project),
                    description: Some("Made by another area".into()),
                    default_billable: Some(twb_tasks::rules::DefaultBillable::No),
                    assignee_ids: Some(vec![ann_id]),
                    ..Default::default()
                },
            )?;
            let updated = twb_tasks::save_task(
                tx,
                Some(&user),
                twb_tasks::store::TaskSave {
                    id: Some(created.id),
                    name: Some("Renamed".into()),
                    status: Some("in_progress".into()),
                    ..Default::default()
                },
            )?;
            let system_made = twb_tasks::save_task(
                tx,
                None,
                twb_tasks::store::TaskSave {
                    name: Some("From a job".into()),
                    project_id: Some(project),
                    created_by: Some(ann_id),
                    ..Default::default()
                },
            )?;
            Ok((created, updated, system_made))
        })
        .await;
    assert_eq!(created.name, "From Kanban");
    assert_eq!(created.description.as_deref(), Some("Made by another area"));
    assert_eq!(
        created.default_billable,
        twb_tasks::rules::DefaultBillable::No
    );
    assert_eq!(created.assignee_ids, vec![ann_id]);
    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.status, "in_progress");
    assert_eq!(
        updated.default_billable,
        twb_tasks::rules::DefaultBillable::No
    );
    assert_eq!(system_made.name, "From a job");
    assert_eq!(system_made.created_by, ann_id);
    // The new column defaults to "as the project".
    let task = make_task(&w.ann, w.project, json!({"name": "Default billable"})).await;
    let detail = w.ann.get(&format!("{API}/{task}")).await;
    assert_eq!(detail.json["task"]["default_billable"], "project");
    let changed = w
        .ann
        .patch(&format!("{API}/{task}"), json!({"default_billable": "no"}))
        .await;
    assert_eq!(changed.json["task"]["default_billable"], "no");
    let stored: String = w
        .app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT default_billable FROM tasks WHERE id = ?1",
                [task],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored, "no");

    // The admin door of the area sees the admin's own tasks.
    assert_eq!(w.admin.get(API).await.status, 200);
}

#[tokio::test]
async fn a_project_change_checks_the_status_of_the_new_project() {
    let w = world().await;
    let other = w.other_project;
    w.app
        .write(move |tx| {
            let now = tx.now();
            for (key, label, pos) in [("backlog", "Backlog", 0), ("doing", "Doing", 1), ("done", "Done", 2)] {
                tx.execute(
                    "INSERT INTO kanban_columns (project_id, \"key\", label, position, is_active, is_complete_state, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?6)",
                    twb_core::rusqlite::params![other, key, label, pos, key == "done", now],
                )?;
            }
            Ok(())
        })
        .await;
    let id = make_task(&w.ann, w.project, json!({"name": "Moves"})).await;
    let moved = w
        .ann
        .put(
            &format!("{API}/{id}"),
            json!({"project_id": other, "status": "backlog"}),
        )
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    assert_eq!(moved.json["task"]["project_id"], other);
    assert_eq!(moved.json["task"]["status"], "backlog");
    assert_eq!(moved.json["task"]["status_display"], "Backlog");
    // A status of the old project is refused in the new one.
    let wrong = w
        .ann
        .put(&format!("{API}/{id}"), json!({"status": "review"}))
        .await;
    assert_eq!(wrong.status, 400, "{}", wrong.json);
}

#[tokio::test]
async fn a_person_who_cannot_see_prices_keeps_the_rate_as_it_is() {
    let w = world().await;
    let id = make_task(&w.boss, w.project, json!({"name": "Priced again"})).await;
    w.boss
        .patch(&format!("{API}/{id}"), json!({"hourly_rate": "75"}))
        .await;
    // A custom role that edits projects and tasks but has no see_prices.
    let editor = w
        .app
        .with_permissions(&[
            "view_all_tasks",
            "edit_all_tasks",
            "edit_projects",
            "view_all_projects",
            "view_all_clients",
        ])
        .await;
    let seen = editor.get(&format!("{API}/{id}")).await;
    assert_eq!(seen.status, 200);
    assert_eq!(seen.json["task"]["hourly_rate"], Value::Null);
    let options = editor.get(&format!("{API}/options")).await;
    let harbour = options.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == w.project)
        .unwrap()
        .clone();
    assert_eq!(harbour["can_edit_rates"], false);
    // Editing another field, with the form's usual empty price, does not clear the price.
    let edited = editor
        .put(
            &format!("{API}/{id}"),
            json!({"description": "Changed", "hourly_rate": null}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["task"]["hourly_rate"], Value::Null);
    assert_eq!(
        w.boss.get(&format!("{API}/{id}")).await.json["task"]["hourly_rate"],
        json!(75)
    );
}

#[tokio::test]
async fn a_task_with_comments_is_skipped_by_bulk_delete_not_stopping_the_rest() {
    let w = world().await;
    let a = make_task(&w.ann, w.project, json!({"name": "Clean"})).await;
    let b = make_task(&w.ann, w.project, json!({"name": "Commented"})).await;
    let owner = w.ann.user_id;
    let commented = b;
    w.app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO comments (content, task_id, user_id, created_at, updated_at) VALUES ('A note', ?1, ?2, ?3, ?3)",
                twb_core::rusqlite::params![commented, owner, tx.now()],
            )?;
            Ok(())
        })
        .await;
    let reply = w
        .ann
        .post(&format!("{API}/bulk-delete"), json!({"task_ids": [a, b]}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 1);
    assert_eq!(reply.json["skipped"], 1);
    assert_eq!(w.ann.get(&format!("{API}/{a}")).await.status, 404);
    assert_eq!(w.ann.get(&format!("{API}/{b}")).await.status, 200);
    let single = w.ann.delete(&format!("{API}/{b}")).await;
    assert_eq!(single.status, 409, "{}", single.json);
}

#[tokio::test]
async fn moving_a_task_moves_its_open_hours_reprices_them_and_says_how_many_stayed() {
    let w = world().await;
    let ann = &w.ann;
    let id = make_task(ann, w.project, json!({"name": "Moving"})).await;
    let project = w.project;
    let other = w.other_project;
    let ann_id = ann.user_id;
    w.app
        .write(move |tx| {
            tx.execute(
                "UPDATE projects SET hourly_rate = 1000000 WHERE id = ?1",
                [project],
            )?;
            tx.execute(
                "UPDATE projects SET hourly_rate = 1500000 WHERE id = ?1",
                [other],
            )?;
            Ok(())
        })
        .await;
    let open = {
        let app = &w.app;
        let entry = |date: &'static str, start: &'static str, end: &'static str| async move {
            app.write(move |tx| {
                tx.execute(
                    "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                         duration_seconds, billable, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 3600, 1, ?7, ?7)",
                    twb_core::rusqlite::params![
                        ann_id,
                        project,
                        id,
                        date,
                        format!("{date}T{start}:00Z"),
                        format!("{date}T{end}:00Z"),
                        tx.now()
                    ],
                )?;
                Ok(tx.last_insert_rowid())
            })
            .await
        };
        let open = entry("2026-03-04", "09:00", "10:00").await;
        let billed = entry("2026-03-04", "11:00", "12:00").await;
        let closed = entry("2026-03-11", "09:00", "10:00").await;
        (open, billed, closed)
    };
    let (_open_id, billed_id, closed_id) = open;
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO invoices (invoice_number, project_id, client_name, client_id, status, issue_date, due_date, created_by, created_at, updated_at)
                 VALUES ('2026-010', ?1, 'Example Client', (SELECT client_id FROM projects WHERE id = ?1), 'sent', '2026-03-04', '2026-04-04', ?2, ?3, ?3)",
                twb_core::rusqlite::params![project, ann_id, now],
            )?;
            let invoice = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at) VALUES (?1, ?2, 10000, ?3)",
                twb_core::rusqlite::params![billed_id, invoice, now],
            )?;
            tx.execute(
                "INSERT INTO timesheet_periods (user_id, period_type, period_start, period_end, status, created_at, updated_at)
                 VALUES (?1, 'weekly', '2026-03-09', '2026-03-15', 'closed', ?2, ?2)",
                twb_core::rusqlite::params![ann_id, now],
            )?;
            Ok(())
        })
        .await;
    let changed = ann
        .put(&format!("{API}/{id}"), json!({"project_id": other}))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["task"]["project_id"], other);
    assert_eq!(changed.json["entries_moved"], 1);
    assert_eq!(changed.json["entries_stayed"], 2);
    let (open_project, open_rate, billed_project, closed_project): (i64, Option<i64>, i64, i64) = w
        .app
        .read({
            let ids = (open.0, billed_id, closed_id);
            move |r| {
                let one = |entry_id: i64| -> twb_core::Result<(i64, Option<i64>)> {
                    Ok(r.query_row(
                        "SELECT project_id, billable_rate FROM time_entries WHERE id = ?1",
                        [entry_id],
                        |x| Ok((x.get(0)?, x.get(1)?)),
                    )?)
                };
                let (project, rate) = one(ids.0)?;
                let billed = one(ids.1)?.0;
                let closed = one(ids.2)?.0;
                Ok((project, rate, billed, closed))
            }
        })
        .await;
    assert_eq!(open_project, other);
    assert_eq!(open_rate, Some(1_500_000));
    assert_eq!(billed_project, w.project);
    assert_eq!(closed_project, w.project);

    // The bulk door reports the same counts.
    let second = make_task(ann, w.project, json!({"name": "Bulk moving"})).await;
    w.app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                     duration_seconds, billable, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-03-04', '2026-03-04T13:00:00Z', '2026-03-04T14:00:00Z',
                     3600, 1, ?4, ?4)",
                twb_core::rusqlite::params![ann_id, project, second, tx.now()],
            )?;
            Ok(())
        })
        .await;
    let bulk = ann
        .post(
            &format!("{API}/bulk-move-project"),
            json!({"task_ids": [second], "project_id": other}),
        )
        .await;
    assert_eq!(bulk.status, 200, "{}", bulk.json);
    assert_eq!(bulk.json["entries_moved"], 1);
    assert_eq!(bulk.json["entries_stayed"], 0);
}

#[tokio::test]
async fn deleting_a_task_detaches_optional_links_and_names_what_stops_it() {
    let w = world().await;
    let ann = &w.ann;
    let id = make_task(ann, w.project, json!({"name": "Linked"})).await;
    let owner = ann.user_id;
    let project = w.project;
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO calendar_events (user_id, title, start_time, end_time, task_id, created_at, updated_at)
                 VALUES (?1, 'Review', '2026-03-04T09:00:00Z', '2026-03-04T10:00:00Z', ?2, ?3, ?3)",
                twb_core::rusqlite::params![owner, id, now],
            )?;
            tx.execute(
                "INSERT INTO issues (client_id, task_id, title, created_at, updated_at)
                 VALUES ((SELECT client_id FROM projects WHERE id = ?1), ?2, 'Issue', ?3, ?3)",
                twb_core::rusqlite::params![project, id, now],
            )?;
            tx.execute(
                "INSERT INTO focus_sessions (user_id, task_id, started_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?3, ?3)",
                twb_core::rusqlite::params![owner, id, now],
            )?;
            tx.execute(
                "INSERT INTO time_entry_templates (user_id, name, task_id, created_at, updated_at)
                 VALUES (?1, 'Template', ?2, ?3, ?3)",
                twb_core::rusqlite::params![owner, id, now],
            )?;
            tx.execute(
                "INSERT INTO recurring_blocks (user_id, project_id, task_id, name, start_time_local, end_time_local, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'Block', '09:00', '10:00', ?4, ?4)",
                twb_core::rusqlite::params![owner, project, id, now],
            )?;
            tx.execute(
                "INSERT INTO activitywatch_rules (user_id, name, pattern_value, task_id, created_at, updated_at)
                 VALUES (?1, 'Rule', 'Code', ?2, ?3, ?3)",
                twb_core::rusqlite::params![owner, id, now],
            )?;
            tx.execute(
                "INSERT INTO pending_activities (user_id, started_at, suggested_task_id, created_at)
                 VALUES (?1, ?2, ?3, ?2)",
                twb_core::rusqlite::params![owner, now, id],
            )?;
            tx.execute(
                "INSERT INTO task_activities (task_id, event, created_at) VALUES (?1, 'created', ?2)",
                twb_core::rusqlite::params![id, now],
            )?;
            Ok(())
        })
        .await;
    let deleted = ann.delete(&format!("{API}/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    let linked: (i64, i64, i64, i64, i64, i64, i64, i64) = w
        .app
        .read(move |r| {
            let count =
                |sql: &str| -> twb_core::Result<i64> { Ok(r.query_row(sql, [id], |x| x.get(0))?) };
            Ok((
                count("SELECT count(*) FROM calendar_events WHERE task_id = ?1")?,
                count("SELECT count(*) FROM issues WHERE task_id = ?1")?,
                count("SELECT count(*) FROM focus_sessions WHERE task_id = ?1")?,
                count("SELECT count(*) FROM time_entry_templates WHERE task_id = ?1")?,
                count("SELECT count(*) FROM recurring_blocks WHERE task_id = ?1")?,
                count("SELECT count(*) FROM activitywatch_rules WHERE task_id = ?1")?,
                count("SELECT count(*) FROM pending_activities WHERE suggested_task_id = ?1")?,
                count("SELECT count(*) FROM task_activities WHERE task_id = ?1")?,
            ))
        })
        .await;
    assert_eq!(linked, (0, 0, 0, 0, 0, 0, 0, 0));
    // The rows themselves still exist.
    let kept: (i64, i64, i64, i64, i64, i64, i64) = w
        .app
        .read(move |r| {
            let count =
                |sql: &str| -> twb_core::Result<i64> { Ok(r.query_row(sql, [], |x| x.get(0))?) };
            Ok((
                count("SELECT count(*) FROM calendar_events WHERE title = 'Review'")?,
                count("SELECT count(*) FROM issues WHERE title = 'Issue'")?,
                count("SELECT count(*) FROM focus_sessions")?,
                count("SELECT count(*) FROM time_entry_templates WHERE name = 'Template'")?,
                count("SELECT count(*) FROM recurring_blocks WHERE name = 'Block'")?,
                count("SELECT count(*) FROM activitywatch_rules WHERE name = 'Rule'")?,
                count("SELECT count(*) FROM pending_activities")?,
            ))
        })
        .await;
    assert_eq!(kept, (1, 1, 1, 1, 1, 1, 1));

    // Hours stop the delete with a clear text.
    let with_hours = make_task(ann, w.project, json!({"name": "Has hours"})).await;
    hours(
        &w.app,
        owner,
        with_hours,
        w.project,
        "2026-03-04",
        3600,
        true,
    )
    .await;
    let refused = ann.delete(&format!("{API}/{with_hours}")).await;
    assert_eq!(refused.status, 409, "{}", refused.json);
    let message = refused.json["error"].as_str().unwrap_or("");
    assert!(message.contains("time entries"), "{message}");
    assert!(message.contains("Move or delete"), "{message}");
}
