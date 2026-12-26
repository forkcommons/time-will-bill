//! Repeating task templates: rules, doors, the task they make, and who may see them.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/recurring-tasks";
const NOW: &str = "2026-03-04T10:00:00Z";

async fn app() -> TestApp {
    TestApp::new(vec![twb_tasks::area(), twb_repeattasks::area()]).await
}

async fn world(app: &TestApp) {
    app.write(|tx| {
        tx.execute(
            "INSERT OR IGNORE INTO clients (id, name, default_hourly_rate, status, billable, portal_enabled,
                 portal_issues_enabled, prepaid_reset_day, created_at, updated_at)
             VALUES (1, 'Acme', 1000000, 'active', 1, 1, 1, 1, ?1, ?1)",
            [NOW],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO projects (id, name, client_id, billable, is_fixed_fee, status, created_at, updated_at)
             VALUES (1, 'Site', 1, 1, 0, 'active', ?1, ?1)",
            [NOW],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO projects (id, name, client_id, billable, is_fixed_fee, status, created_at, updated_at)
             VALUES (2, 'Other site', 1, 1, 0, 'active', ?1, ?1)",
            [NOW],
        )?;
        Ok(())
    })
    .await;
}

async fn create(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["recurring_task"].clone()
}

fn daily(name: &str, project_id: i64, next: &str) -> Value {
    json!({
        "name": name,
        "project_id": project_id,
        "frequency": "daily",
        "interval": 1,
        "next_run_date": next,
        "task_name_template": name,
    })
}

#[tokio::test]
async fn a_recurring_task_makes_a_task_and_moves_to_its_next_run() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let bob = app.member().await;

    let task = create(
        &ann,
        json!({
            "name": "Weekly report",
            "project_id": 1,
            "frequency": "weekly",
            "interval": 1,
            "next_run_date": "2026-03-02",
            "task_name_template": "Report {{date}} {{week}} {{month}}",
            "description": "  Do it  ",
            "priority": "high",
            "estimated_hours": "2.5",
            "assignee_ids": [bob.user_id],
        }),
    )
    .await;
    assert_eq!(task["name"], "Weekly report");
    assert_eq!(task["project_id"], 1);
    assert_eq!(task["project_name"], "Site");
    assert_eq!(task["frequency"], "weekly");
    assert_eq!(task["interval"], 1);
    assert_eq!(task["next_run_date"], "2026-03-02");
    assert_eq!(task["end_date"], Value::Null);
    assert_eq!(task["priority"], "high");
    assert_eq!(task["estimated_hours"], json!(2.5));
    assert_eq!(task["assignee_ids"], json!([bob.user_id]));
    assert_eq!(task["assigned_to"], json!(bob.user_id));
    assert_eq!(task["is_active"], true);
    assert_eq!(task["auto_assign"], false);
    assert_eq!(task["created_by"], json!(ann.user_id));
    assert_eq!(task["tasks_created_count"], 0);
    assert_eq!(task["last_created_at"], Value::Null);
    let id = task["id"].as_i64().unwrap();

    let reply = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let made = &reply.json["task"];
    assert_eq!(made["name"], "Report 2026-03-02 Week 10 March");
    assert_eq!(made["project_id"], 1);
    assert_eq!(made["status"], "todo");
    assert_eq!(made["priority"], "high");
    assert_eq!(made["description"], "Do it");
    assert_eq!(made["estimated_hours"], json!(2.5));
    assert_eq!(made["assignee_ids"], json!([bob.user_id]));
    assert_eq!(reply.json["last_created_at"], NOW);
    assert_eq!(reply.json["next_run_date"], "2026-03-09");
    assert_eq!(reply.json["recurring_task"]["tasks_created_count"], 1);
    assert_eq!(reply.json["recurring_task"]["last_created_at"], NOW);
    assert_eq!(reply.json["recurring_task"]["is_active"], true);

    let stored: i64 = app
        .read({
            let ann_id = ann.user_id;
            move |r| {
                Ok(r.query_row(
                    "SELECT count(*) FROM task_assignees a JOIN tasks t ON t.id = a.task_id
                     WHERE t.created_by = ?1 AND t.name = 'Report 2026-03-02 Week 10 March' AND a.user_id = ?2",
                    params![ann_id, bob.user_id],
                    |x| x.get(0),
                )?)
            }
        })
        .await;
    assert_eq!(stored, 1);

    // The second run makes the next task and moves again.
    let second = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(
        second.json["task"]["name"],
        "Report 2026-03-09 Week 11 March"
    );
    assert_eq!(second.json["next_run_date"], "2026-03-16");
    assert_eq!(second.json["recurring_task"]["tasks_created_count"], 2);
    let task_count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM tasks", [], |x| x.get(0))?))
        .await;
    assert_eq!(task_count, 2);

    let list = ann.get(BASE).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["recurring_tasks"], list.json["items"]);
    assert_eq!(list.json["recurring_tasks"][0]["id"], json!(id));
}

#[tokio::test]
async fn monthly_and_yearly_dates_keep_the_day_or_use_the_end_of_the_month() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;

    let monthly = create(
        &ann,
        json!({"name": "Month end", "project_id": 1, "frequency": "monthly", "next_run_date": "2026-01-31"}),
    )
    .await;
    let id = monthly["id"].as_i64().unwrap();
    let reply = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["next_run_date"], "2026-02-28");

    let yearly = create(
        &ann,
        json!({"name": "Leap", "project_id": 1, "frequency": "yearly", "interval": 1, "next_run_date": "2024-02-29"}),
    )
    .await;
    let id = yearly["id"].as_i64().unwrap();
    let reply = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(reply.json["next_run_date"], "2025-02-28");

    let two_weeks = create(
        &ann,
        json!({"name": "Every two weeks", "project_id": 1, "frequency": "weekly", "interval": 2, "next_run_date": "2026-03-04"}),
    )
    .await;
    let id = two_weeks["id"].as_i64().unwrap();
    let reply = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(reply.json["next_run_date"], "2026-03-18");
}

#[tokio::test]
async fn the_end_date_stops_the_template() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;

    let last = create(
        &ann,
        json!({"name": "Last one", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-01", "end_date": "2026-03-01"}),
    )
    .await;
    let id = last["id"].as_i64().unwrap();
    let reply = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["next_run_date"], "2026-03-02");
    assert_eq!(reply.json["recurring_task"]["is_active"], false);
    let again = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(again.status, 400, "{}", again.json);
    assert_eq!(again.json["error"], "Recurring task is inactive");

    let late = create(
        &ann,
        json!({"name": "Too late", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-10", "end_date": "2026-03-05"}),
    )
    .await;
    let id = late["id"].as_i64().unwrap();
    let reply = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(
        reply.json["error"],
        "Recurring task has passed its end date"
    );
}

#[tokio::test]
async fn auto_assign_gives_the_task_to_the_creator() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let bob = app.member().await;
    let task = create(
        &ann,
        json!({"name": "Daily standup", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04",
               "assignee_ids": [bob.user_id], "auto_assign": true}),
    )
    .await;
    let id = task["id"].as_i64().unwrap();
    let reply = ann.post(&format!("{BASE}/{id}/run-now"), json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["task"]["assignee_ids"], json!([ann.user_id]));
}

#[tokio::test]
async fn only_the_creator_or_an_admin_can_manage_a_template() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let bob = app.member().await;
    let admin = app.admin().await;
    let task = create(&ann, daily("Mine", 1, "2026-03-04")).await;
    let id = task["id"].as_i64().unwrap();

    for reply in [
        bob.get(&format!("{BASE}/{id}")).await,
        bob.put(&format!("{BASE}/{id}"), json!({"name": "Taken"}))
            .await,
        bob.delete(&format!("{BASE}/{id}")).await,
        bob.post(&format!("{BASE}/{id}/toggle"), json!({})).await,
        bob.post(&format!("{BASE}/{id}/run-now"), json!({})).await,
    ] {
        assert_eq!(reply.status, 404, "{}", reply.json);
    }
    assert_eq!(bob.get(BASE).await.json["total"], 0);
    assert_eq!(admin.get(BASE).await.json["total"], 1);
    assert_eq!(admin.get(&format!("{BASE}/{id}")).await.status, 200);
    let toggled = admin.post(&format!("{BASE}/{id}/toggle"), json!({})).await;
    assert_eq!(toggled.status, 200, "{}", toggled.json);
    assert_eq!(toggled.json["is_active"], false);
    assert_eq!(admin.delete(&format!("{BASE}/{id}")).await.status, 200);
    assert_eq!(admin.get(&format!("{BASE}/{id}")).await.status, 404);
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let bad = [
        json!({"name": "x"}),
        json!({"name": "x", "project_id": 999, "frequency": "daily", "next_run_date": "2026-03-04"}),
        json!({"name": "x", "project_id": 1, "frequency": "hourly", "next_run_date": "2026-03-04"}),
        json!({"name": "x", "project_id": 1, "frequency": "daily"}),
        json!({"name": "x", "project_id": 1, "frequency": "daily", "next_run_date": "next week"}),
        json!({"name": "x", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04", "interval": -1}),
        json!({"name": "x", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04", "priority": "huge"}),
        json!({"name": "x", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04", "estimated_hours": -1}),
        json!({"name": "x", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04", "estimated_hours": "lots"}),
        json!({"name": "x", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04", "assignee_ids": [9999]}),
        json!({"name": "  ", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04"}),
    ];
    for body in bad {
        let reply = ann.post(BASE, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(
            reply.json["code"], "validation_error",
            "{body}: {}",
            reply.json
        );
    }
    let task = create(&ann, daily("Good", 1, "2026-03-04")).await;
    let id = task["id"].as_i64().unwrap();
    for change in [
        json!({"frequency": "never"}),
        json!({"priority": "huge"}),
        json!({"name": ""}),
        json!({"next_run_date": "soon"}),
        json!({"interval": -2}),
    ] {
        let reply = ann.put(&format!("{BASE}/{id}"), change.clone()).await;
        assert_eq!(reply.status, 400, "{change}: {}", reply.json);
    }
    assert_eq!(ann.get(&format!("{BASE}?status=gone")).await.status, 400);
    assert_eq!(ann.get(&format!("{BASE}?sort=password")).await.status, 400);
    assert_eq!(ann.get(&format!("{BASE}/x")).await.status, 404);
    assert_eq!(ann.get(&format!("{BASE}/9999")).await.status, 404);
}

#[tokio::test]
async fn an_api_key_needs_its_scope() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let read = app.api_key(&ann, &["read:tasks"]).await;
    let write = app.api_key(&ann, &["write:tasks"]).await;
    let empty = app.api_key(&ann, &[]).await;

    assert_eq!(read.get(BASE).await.status, 200);
    assert_eq!(
        read.post(BASE, daily("Key", 1, "2026-03-04")).await.status,
        403
    );
    assert_eq!(empty.get(BASE).await.status, 403);
    assert_eq!(app.anonymous().get(BASE).await.status, 401);
    let made = write.post(BASE, daily("From a key", 1, "2026-03-04")).await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["recurring_task"]["id"].as_i64().unwrap();
    assert_eq!(read.get(&format!("{BASE}/{id}")).await.status, 200);
}

#[tokio::test]
async fn edit_clears_fields_and_legacy_assignee_names_work() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let bob = app.member().await;
    let carol = app.member().await;

    let legacy = create(
        &ann,
        json!({"name": "Legacy", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04",
               "assigned_to": bob.user_id}),
    )
    .await;
    assert_eq!(legacy["assignee_ids"], json!([bob.user_id]));
    assert_eq!(legacy["task_name_template"], "Legacy");

    let bracket = create(
        &ann,
        json!({"name": "Bracket", "project_id": 1, "frequency": "daily", "next_run_date": "2026-03-04",
               "assignee_ids[]": [bob.user_id, carol.user_id]}),
    )
    .await;
    assert_eq!(bracket["assignee_ids"], json!([bob.user_id, carol.user_id]));

    let id = legacy["id"].as_i64().unwrap();
    let reply = ann
        .put(
            &format!("{BASE}/{id}"),
            json!({"name": "Renamed", "end_date": "2026-12-31", "description": "Note", "estimated_hours": "1.25",
                   "assignee_ids": [carol.user_id], "auto_assign": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let task = &reply.json["recurring_task"];
    assert_eq!(task["name"], "Renamed");
    assert_eq!(task["task_name_template"], "Legacy");
    assert_eq!(task["end_date"], "2026-12-31");
    assert_eq!(task["description"], "Note");
    assert_eq!(task["estimated_hours"], json!(1.25));
    assert_eq!(task["assignee_ids"], json!([carol.user_id]));
    assert_eq!(task["auto_assign"], true);
    assert_eq!(task["frequency"], "daily");
    assert_eq!(task["next_run_date"], "2026-03-04");

    // null clears a value; a field left out stays.
    let reply = ann
        .put(
            &format!("{BASE}/{id}"),
            json!({"end_date": null, "description": null, "estimated_hours": null, "assignee_ids": []}),
        )
        .await;
    let task = &reply.json["recurring_task"];
    assert_eq!(task["end_date"], Value::Null);
    assert_eq!(task["description"], Value::Null);
    assert_eq!(task["estimated_hours"], Value::Null);
    assert_eq!(task["assignee_ids"], json!([]));
    assert_eq!(task["assigned_to"], Value::Null);
    assert_eq!(task["name"], "Renamed");

    let links: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM recurring_task_assignees WHERE recurring_task_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(links, 0);

    let off = ann.post(&format!("{BASE}/{id}/toggle"), json!({})).await;
    assert_eq!(off.json["is_active"], false);
    assert_eq!(
        ann.get(&format!("{BASE}/{id}")).await.json["recurring_task"]["is_active"],
        false
    );
    let on = ann.post(&format!("{BASE}/{id}/toggle"), json!({})).await;
    assert_eq!(on.json["is_active"], true);

    ann.delete(&format!("{BASE}/{id}")).await;
    let events = app.events().await;
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"recurring_task.created"));
    assert!(names.contains(&"recurring_task.updated"));
    assert!(names.contains(&"recurring_task.deleted"));
}

#[tokio::test]
async fn the_list_filters_and_pages() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let one = create(&ann, daily("alpha", 1, "2026-03-10")).await;
    create(&ann, daily("beta", 1, "2026-03-05")).await;
    create(&ann, daily("gamma", 2, "2026-03-01")).await;
    let one_id = one["id"].as_i64().unwrap();
    let _ = ann
        .post(&format!("{BASE}/{one_id}/toggle"), json!({}))
        .await; // alpha is inactive

    let active = ann.get(BASE).await;
    assert_eq!(active.json["total"], 2);
    let names: Vec<&str> = active.json["recurring_tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["beta", "gamma"]);
    assert_eq!(
        ann.get(&format!("{BASE}?active_only=false")).await.json["total"],
        3
    );
    assert_eq!(
        ann.get(&format!("{BASE}?status=inactive")).await.json["total"],
        1
    );
    assert_eq!(
        ann.get(&format!("{BASE}?status=all&project_id=2"))
            .await
            .json["total"],
        1
    );
    assert_eq!(
        ann.get(&format!("{BASE}?status=all&q=ALP")).await.json["total"],
        1
    );

    let sorted = ann
        .get(&format!("{BASE}?status=all&sort=next_run_date"))
        .await;
    let names: Vec<&str> = sorted.json["recurring_tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["gamma", "beta", "alpha"]);

    let page = ann
        .get(&format!("{BASE}?status=all&sort=name&per_page=1&page=2"))
        .await;
    assert_eq!(page.json["total"], 3);
    assert_eq!(page.json["page"], 2);
    assert_eq!(page.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(page.json["items"][0]["name"], "beta");
}

#[tokio::test]
async fn the_options_list_active_projects_and_people() {
    let app = app().await;
    world(&app).await;
    let ann = app.member().await;
    let gone = app.member().await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, created_at, updated_at)
             VALUES (3, 'Closed', 1, 1, 0, 'completed', ?1, ?1)",
            [NOW],
        )?;
        tx.execute("UPDATE users SET is_active = 0 WHERE id = ?1", [gone.user_id])?;
        Ok(())
    })
    .await;
    let reply = ann.get(&format!("{BASE}/options")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let projects: Vec<&str> = reply.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(projects, vec!["Other site", "Site"]);
    let users = reply.json["users"].as_array().unwrap();
    assert!(users.iter().all(|u| u["id"] != json!(gone.user_id)));
    assert!(users.iter().any(|u| u["id"] == json!(ann.user_id)));
    assert!(
        users
            .iter()
            .all(|u| !u["display_name"].as_str().unwrap().is_empty())
    );
}
