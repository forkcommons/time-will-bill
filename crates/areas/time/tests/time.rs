use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_time::area(),
        twb_approvals::area(),
        twb_settings::area(),
        twb_hourtemplates::area(),
    ])
    .await
}

struct World {
    client: i64,
    project: i64,
    task: i64,
    other_project: i64,
}

async fn seed(app: &TestApp, hourly_rate: Option<i64>) -> World {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO users (username, role, created_at) VALUES ('seeduser', 'user', ?1)",
            [now],
        )?;
        let seed_user = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO clients (name, status, billable, created_at, updated_at) VALUES ('Alpha', 'active', 1, ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, billable, status, hourly_rate, created_at, updated_at)
             VALUES ('Alpha work', ?1, 1, 'active', ?2, ?3, ?3)",
            params![client, hourly_rate, now],
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, created_by, created_at, updated_at)
             VALUES (?1, 'Design', 'todo', ?2, ?3, ?3)",
            params![project, seed_user, now],
        )?;
        let task = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO clients (name, status, billable, created_at, updated_at) VALUES ('Beta', 'active', 1, ?1, ?1)",
            [now],
        )?;
        let other_client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, billable, status, created_at, updated_at)
             VALUES ('Beta work', ?1, 1, 'active', ?2, ?2)",
            params![other_client, now],
        )?;
        let other_project = tx.last_insert_rowid();
        Ok(World {
            client,
            project,
            task,
            other_project,
        })
    })
    .await
}

async fn add_entry(who: &Client, project: i64, start: &str, end: &str) -> Value {
    let reply = who
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": project,
                "start_time": start,
                "end_time": end,
                "notes": "Working on the thing",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["time_entry"].clone()
}

async fn set_setting(app: &TestApp, key: &str, value: &str) {
    let (key, value) = (key.to_owned(), value.to_owned());
    app.write(move |tx| tx.set_setting(&key, &value)).await;
}

#[tokio::test]
async fn a_manual_entry_is_saved_with_its_price_and_follows_its_task() {
    let app = app().await;
    let w = seed(&app, Some(100_0000)).await;
    let ann = app.member().await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:30:00Z",
    )
    .await;
    assert_eq!(entry["duration_seconds"], 5400);
    assert_eq!(entry["duration_formatted"], "01:30:00");
    assert_eq!(entry["work_date"], "2026-03-04");
    assert_eq!(entry["billable"], true);
    // The price and the cost are saved on the row; people without see_prices do not get them.
    assert!(entry["billable_rate"].is_null(), "member cannot see prices");
    assert!(entry["cost_rate"].is_null(), "member cannot see costs");
    let admin = app.admin().await;
    let seen = admin
        .get(&format!("/api/v1/time-entries/{}", entry["id"]))
        .await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["time_entry"]["billable_rate"], json!(100));

    // Plan line 6: a task can say "not billable", and new hours follow it.
    let task = w.task;
    app.write(move |tx| {
        tx.execute("UPDATE tasks SET billable = 0 WHERE id = ?1", [task])?;
        Ok(())
    })
    .await;
    let reply = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "task_id": w.task,
                "start_time": "2026-03-04T11:00:00Z",
                "end_time": "2026-03-04T12:00:00Z"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["time_entry"]["billable"], false);
    // An explicit billable flag wins over the task.
    let reply = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "task_id": w.task,
                "start_time": "2026-03-04T13:00:00Z",
                "end_time": "2026-03-04T14:00:00Z",
                "billable": true
            }),
        )
        .await;
    assert_eq!(reply.json["time_entry"]["billable"], true);
}

#[tokio::test]
async fn start_and_stop_a_timer_and_only_one_runs() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let started = ann
        .post(
            "/api/v1/timer/start",
            json!({"project_id": w.project, "notes": "Timer work"}),
        )
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let id = started.json["timer"]["id"].as_i64().unwrap();
    let again = ann
        .post("/api/v1/timer/start", json!({"project_id": w.project}))
        .await;
    assert_eq!(again.status, 409, "{}", again.json);
    assert_eq!(again.json["error_code"], "timer_already_running");
    assert_eq!(again.json["timer"]["id"], id);

    app.set_now("2026-03-04T10:25:00Z");
    let status = ann.get("/api/v1/timer/status").await;
    assert_eq!(status.json["active"], true);
    assert_eq!(status.json["timer"]["current_duration"], 1500);
    assert_eq!(status.json["timer"]["paused"], false);
    let paused = ann.post("/api/v1/timer/pause", Value::Null).await;
    assert_eq!(paused.status, 200, "{}", paused.json);
    assert_eq!(paused.json["time_entry"]["paused"], true);
    app.set_now("2026-03-04T10:30:00Z");
    let resumed = ann.post("/api/v1/timer/resume", Value::Null).await;
    assert_eq!(resumed.status, 200, "{}", resumed.json);
    assert_eq!(resumed.json["time_entry"]["break_seconds"], 300);
    app.set_now("2026-03-04T10:50:00Z");
    let stopped = ann.post("/api/v1/timer/stop", Value::Null).await;
    assert_eq!(stopped.status, 200, "{}", stopped.json);
    assert_eq!(stopped.json["time_entry"]["duration_seconds"], 2700);
    assert_eq!(
        stopped.json["time_entry"]["end_time"],
        "2026-03-04T10:50:00Z"
    );
    let none = ann.post("/api/v1/timer/stop", Value::Null).await;
    assert_eq!(none.status, 400);
    // A second entry for another person on the same project is fine.
    let bob = app.member().await;
    assert_eq!(
        bob.post("/api/v1/timer/start", json!({"project_id": w.project}))
            .await
            .status,
        201
    );
    let _ = w.client;
}

#[tokio::test]
async fn more_than_one_timer_when_the_office_allows_it() {
    let app = app().await;
    let w = seed(&app, None).await;
    set_setting(&app, "single_active_timer", "false").await;
    let ann = app.member().await;
    assert_eq!(
        ann.post("/api/v1/timer/start", json!({"project_id": w.project}))
            .await
            .status,
        201
    );
    assert_eq!(
        ann.post(
            "/api/v1/timer/start",
            json!({"project_id": w.other_project})
        )
        .await
        .status,
        201
    );
}

#[tokio::test]
async fn rounding_follows_the_office_and_the_person() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    set_setting(&app, "rounding_minutes", "15").await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T09:52:00Z",
    )
    .await;
    assert_eq!(
        entry["duration_seconds"], 2700,
        "52 min nearest 15 = 45 min"
    );
    // Boundary: start down, end up.
    set_setting(&app, "rounding_minutes", "5").await;
    set_setting(&app, "rounding_method", "boundary").await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T10:46:20Z",
        "2026-03-04T10:54:10Z",
    )
    .await;
    assert_eq!(entry["start_time"], "2026-03-04T10:45:00Z");
    assert_eq!(entry["end_time"], "2026-03-04T10:55:00Z");
    assert_eq!(entry["duration_seconds"], 600);
    // A person's own interval wins unless the office enforces its policy.
    let uid = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET time_rounding_minutes = 30, time_rounding_method = 'up' WHERE id = ?1",
            [uid],
        )?;
        Ok(())
    })
    .await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T11:00:00Z",
        "2026-03-04T11:31:00Z",
    )
    .await;
    assert_eq!(entry["duration_seconds"], 3600);
    set_setting(&app, "rounding_enforce_global", "true").await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T13:00:00Z",
        "2026-03-04T13:52:00Z",
    )
    .await;
    assert_eq!(entry["start_time"], "2026-03-04T13:00:00Z");
    assert_eq!(entry["end_time"], "2026-03-04T13:55:00Z");
    assert_eq!(entry["duration_seconds"], 3300, "boundary 13:00-13:55");
}

#[tokio::test]
async fn a_required_task_and_description_are_checked() {
    let app = app().await;
    let w = seed(&app, None).await;
    set_setting(&app, "time_entry_require_task", "true").await;
    let ann = app.member().await;
    let reply = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z",
                "notes": "Some notes that are long enough"
            }),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["code"], "task_required");
    let ok = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "task_id": w.task,
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z",
                "notes": "Some notes that are long enough"
            }),
        )
        .await;
    assert_eq!(ok.status, 201, "{}", ok.json);
    // A task from another project is refused.
    let bad_task = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.other_project,
                "task_id": w.task,
                "start_time": "2026-03-04T11:00:00Z",
                "end_time": "2026-03-04T12:00:00Z",
                "notes": "Some notes that are long enough"
            }),
        )
        .await;
    assert_eq!(bad_task.status, 400, "{}", bad_task.json);
    assert_eq!(bad_task.json["code"], "invalid_task");

    set_setting(&app, "time_entry_require_task", "false").await;
    set_setting(&app, "time_entry_require_description", "true").await;
    let short = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T13:00:00Z",
                "end_time": "2026-03-04T14:00:00Z",
                "notes": "too short"
            }),
        )
        .await;
    assert_eq!(short.status, 400, "{}", short.json);
    assert_eq!(short.json["code"], "description_too_short");
    let timer = ann
        .post(
            "/api/v1/timer/start",
            json!({"project_id": w.project, "notes": "x"}),
        )
        .await;
    assert_eq!(timer.status, 400);
    assert_eq!(timer.json["code"], "description_too_short");
}

#[tokio::test]
async fn an_overlapping_entry_is_refused() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let first = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    let reply = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:30:00Z",
                "end_time": "2026-03-04T10:30:00Z"
            }),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["code"], "overlapping_entry");
    let update = ann
        .patch(
            &format!("/api/v1/time-entries/{}", first["id"]),
            json!({"start_time": "2026-03-04T10:30:00Z", "end_time": "2026-03-04T11:30:00Z"}),
        )
        .await;
    assert_eq!(update.status, 200, "{}", update.json);
    let second = add_entry(
        &ann,
        w.project,
        "2026-03-04T11:30:00Z",
        "2026-03-04T12:30:00Z",
    )
    .await;
    let overlap = ann
        .patch(
            &format!("/api/v1/time-entries/{}", second["id"]),
            json!({"start_time": "2026-03-04T11:00:00Z", "end_time": "2026-03-04T12:00:00Z"}),
        )
        .await;
    assert_eq!(overlap.status, 400, "{}", overlap.json);
    assert_eq!(overlap.json["code"], "overlapping_entry");
}

#[tokio::test]
async fn another_persons_entry_is_not_found_and_a_viewer_cannot_add() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    let bob = app.member().await;
    let id = entry["id"].as_i64().unwrap();
    assert_eq!(
        bob.get(&format!("/api/v1/time-entries/{id}")).await.status,
        404
    );
    assert_eq!(
        bob.patch(
            &format!("/api/v1/time-entries/{id}"),
            json!({"notes": "mine now"})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        bob.delete(&format!("/api/v1/time-entries/{id}"))
            .await
            .status,
        404
    );
    let list = bob.get("/api/v1/time-entries").await;
    assert_eq!(list.json["total"], 0);
    let forbidden = bob
        .get(&format!("/api/v1/time-entries?user_id={}", ann.user_id))
        .await;
    assert_eq!(forbidden.status, 403);
    // A viewer cannot track time.
    let viewer = app.role("viewer").await;
    let reply = viewer
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T11:00:00Z",
                "end_time": "2026-03-04T12:00:00Z",
                "notes": "Some notes that are long enough"
            }),
        )
        .await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    // Nobody signed in: 401.
    let reply = app.anonymous().get("/api/v1/time-entries").await;
    assert_eq!(reply.status, 401);
}

#[tokio::test]
async fn an_entry_on_an_invoice_cannot_change_or_be_deleted() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    let id = entry["id"].as_i64().unwrap();
    let client = w.client;
    let ann_id = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, project_id, client_name, client_id, issue_date, due_date, created_by, created_at, updated_at)
             VALUES ('2026-001', NULL, 'Alpha', ?1, '2026-03-04', '2026-04-04', ?3, ?2, ?2)",
            params![client, now, ann_id],
        )?;
        let invoice = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at) VALUES (?1, ?2, 10000, ?3)",
            params![id, invoice, now],
        )?;
        Ok(())
    })
    .await;
    let update = ann
        .patch(
            &format!("/api/v1/time-entries/{id}"),
            json!({"notes": "changed"}),
        )
        .await;
    assert_eq!(update.status, 409, "{}", update.json);
    assert_eq!(update.json["code"], "time_entry_invoiced");
    let delete = ann.delete(&format!("/api/v1/time-entries/{id}")).await;
    assert_eq!(delete.status, 409, "{}", delete.json);
}

#[tokio::test]
async fn bulk_actions_mark_billable_paid_tags_and_delete() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let a = add_entry(
        &ann,
        w.project,
        "2026-03-04T08:00:00Z",
        "2026-03-04T09:00:00Z",
    )
    .await;
    let b = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    let ids = json!([a["id"], b["id"]]);
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": ids, "action": "set_billable", "value": false}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["affected"], 2);
    assert_eq!(
        ann.get(&format!("/api/v1/time-entries/{}", a["id"]))
            .await
            .json["time_entry"]["billable"],
        false
    );
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": ids, "action": "add_tag", "value": "urgent"}),
        )
        .await;
    assert_eq!(reply.json["affected"], 2);
    assert_eq!(
        ann.get(&format!("/api/v1/time-entries/{}", a["id"]))
            .await
            .json["time_entry"]["tags"],
        "urgent"
    );
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": ids, "action": "set_paid", "value": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    // A paid entry cannot change its billable flag.
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": [a["id"]], "action": "set_billable", "value": true}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    // A running timer is skipped.
    let timer = ann
        .post("/api/v1/timer/start", json!({"project_id": w.project}))
        .await;
    let timer_id = timer.json["timer"]["id"].as_i64().unwrap();
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": [timer_id], "action": "set_billable", "value": false}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": [b["id"]], "action": "delete"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        ann.get(&format!("/api/v1/time-entries/{}", b["id"]))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn timesheet_day_and_week_show_totals_and_put_hours_after_the_last_entry() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let reply = ann
        .post(
            "/api/v1/timesheet/entries",
            json!({"project_id": w.project, "task_id": w.task, "date": "2026-03-04", "hours": "1:30", "notes": "First"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let first = &reply.json["entry"];
    assert_eq!(first["start_time"], "2026-03-04T09:00:00Z");
    assert_eq!(first["end_time"], "2026-03-04T10:30:00Z");
    assert_eq!(first["duration_seconds"], 5400);
    let reply = ann
        .post(
            "/api/v1/timesheet/entries",
            json!({"project_id": w.project, "date": "2026-03-04", "hours": "1.5"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["entry"]["start_time"], "2026-03-04T10:30:00Z");
    assert_eq!(reply.json["entry"]["end_time"], "2026-03-04T12:00:00Z");
    let day = ann.get("/api/v1/timesheet/day?date=2026-03-04").await;
    assert_eq!(day.status, 200, "{}", day.json);
    assert_eq!(day.json["day_total"], "3:00");
    assert_eq!(day.json["day_seconds"], 10800);
    assert_eq!(day.json["entries"].as_array().unwrap().len(), 2);
    let week = ann.get("/api/v1/timesheet/week?date=2026-03-04").await;
    assert_eq!(week.status, 200, "{}", week.json);
    assert_eq!(week.json["monday"], "2026-03-02");
    assert_eq!(week.json["week_total"], "3:00");
    assert_eq!(
        week.json["rows"].as_array().unwrap().len(),
        2,
        "one row per project/task"
    );
    let row_seconds: i64 = week.json["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["seconds"].as_i64().unwrap())
        .sum();
    assert_eq!(row_seconds, 10800);
    // Bad hours are refused.
    let bad = ann
        .post(
            "/api/v1/timesheet/entries",
            json!({"project_id": w.project, "date": "2026-03-04", "hours": "soon"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    // Starting a timer on the row stops nothing and is refused on another day.
    let other_day = ann
        .post(
            "/api/v1/timesheet/entries",
            json!({"project_id": w.project, "date": "2026-03-05", "hours": ""}),
        )
        .await;
    assert_eq!(other_day.status, 400, "{}", other_day.json);
    let running = ann
        .post(
            "/api/v1/timesheet/entries",
            json!({"project_id": w.project, "date": "2026-03-04", "hours": ""}),
        )
        .await;
    assert_eq!(running.status, 201, "{}", running.json);
    assert_eq!(running.json["running"], true);
    // Editing hours of the first entry moves it when it would overlap.
    let first_id = first["id"].as_i64().unwrap();
    let edit = ann
        .patch(
            &format!("/api/v1/timesheet/entries/{first_id}"),
            json!({"hours": "1:15", "notes": "Changed"}),
        )
        .await;
    assert_eq!(edit.status, 200, "{}", edit.json);
    assert_eq!(edit.json["entry"]["duration_seconds"], 4500);
    // Removing the row needs its timer stopped first.
    let remove = ann
        .post(
            "/api/v1/timesheet/week/remove-row",
            json!({"project_id": w.project, "date": "2026-03-04"}),
        )
        .await;
    assert_eq!(remove.status, 400, "{}", remove.json);
}

#[tokio::test]
async fn copy_yesterday_and_last_week() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    add_entry(
        &ann,
        w.project,
        "2026-03-03T09:00:00Z",
        "2026-03-03T10:00:00Z",
    )
    .await;
    let copy = ann
        .post(
            "/api/v1/timesheet/copy",
            json!({"date": "2026-03-04", "source": "yesterday"}),
        )
        .await;
    assert_eq!(copy.status, 200, "{}", copy.json);
    assert_eq!(copy.json["created"], 1);
    assert_eq!(copy.json["skipped"], 0);
    assert_eq!(
        copy.json["entries"][0]["start_time"],
        "2026-03-04T09:00:00Z"
    );
    assert_eq!(copy.json["entries"][0]["work_date"], "2026-03-04");
    // Running it again is refused: yesterday has entries but the time is taken.
    let again = ann
        .post(
            "/api/v1/timesheet/copy",
            json!({"date": "2026-03-04", "source": "yesterday"}),
        )
        .await;
    assert_eq!(again.status, 400, "{}", again.json);
    // Copy last week onto the same weekday.
    let last_week = ann
        .post(
            "/api/v1/timesheet/copy",
            json!({"date": "2026-03-11", "source": "last_week"}),
        )
        .await;
    assert_eq!(last_week.status, 200, "{}", last_week.json);
    assert_eq!(last_week.json["created"], 1);
    assert_eq!(last_week.json["entries"][0]["work_date"], "2026-03-11");
    // Copy the whole week.
    let week = ann
        .post(
            "/api/v1/timesheet/copy",
            json!({"date": "2026-03-11", "week": true, "source": "last_week"}),
        )
        .await;
    assert_eq!(week.status, 200, "{}", week.json);
    assert_eq!(
        week.json["created"], 1,
        "Tuesday copied; Wednesday is taken"
    );
    assert_eq!(week.json["skipped"], 1);
}

#[tokio::test]
async fn a_locked_week_refuses_changes() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    let uid = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO timesheet_periods (user_id, period_type, period_start, period_end, status, created_at, updated_at)
             VALUES (?1, 'weekly', '2026-03-02', '2026-03-08', 'closed', ?2, ?2)",
            params![uid, now],
        )?;
        Ok(())
    })
    .await;
    let create = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T11:00:00Z",
                "end_time": "2026-03-04T12:00:00Z"
            }),
        )
        .await;
    assert_eq!(create.status, 400, "{}", create.json);
    assert_eq!(create.json["code"], "timesheet_period_locked");
    let timer = ann
        .post("/api/v1/timer/start", json!({"project_id": w.project}))
        .await;
    assert_eq!(timer.status, 400, "{}", timer.json);
    assert_eq!(timer.json["code"], "timesheet_period_locked");
    let update = ann
        .patch(
            &format!("/api/v1/time-entries/{}", entry["id"]),
            json!({"notes": "changed"}),
        )
        .await;
    assert_eq!(update.status, 400, "{}", update.json);
    assert_eq!(update.json["code"], "timesheet_period_locked");
    let delete = ann
        .delete(&format!("/api/v1/time-entries/{}", entry["id"]))
        .await;
    assert_eq!(delete.status, 400, "{}", delete.json);
}

#[tokio::test]
async fn assigned_people_only() {
    let app = app().await;
    let w = seed(&app, None).await;
    let sub = app.role("subcontractor").await;
    // Not assigned to any client yet.
    let denied = sub
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z"
            }),
        )
        .await;
    assert_eq!(denied.status, 403, "{}", denied.json);
    let uid = sub.user_id;
    let client = w.client;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO user_clients (user_id, client_id, created_at) VALUES (?1, ?2, ?3)",
            params![uid, client, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let allowed = sub
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z"
            }),
        )
        .await;
    assert_eq!(allowed.status, 201, "{}", allowed.json);
    let other = sub
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.other_project,
                "start_time": "2026-03-04T11:00:00Z",
                "end_time": "2026-03-04T12:00:00Z"
            }),
        )
        .await;
    assert_eq!(other.status, 403, "{}", other.json);
}

#[tokio::test]
async fn idle_check_notifies_flags_and_trim_stops_at_last_activity() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let started = ann
        .post("/api/v1/timer/start", json!({"project_id": w.project}))
        .await;
    let id = started.json["timer"]["id"].as_i64().unwrap();
    app.set_now("2026-03-04T10:31:00Z");
    app.run_job("check_idle_timers").await;
    let status = ann.get("/api/v1/timer/status").await;
    assert_eq!(status.json["idle_notified"], true, "{}", status.json);
    assert!(status.json["timer"]["idle_notified_at"].is_string());
    assert_eq!(status.json["needs_review"], false);
    app.set_now("2026-03-04T10:37:00Z");
    app.run_job("check_idle_timers").await;
    let status = ann.get("/api/v1/timer/status").await;
    assert_eq!(status.json["needs_review"], true, "{}", status.json);
    assert_eq!(
        status.json["active"], true,
        "review keeps the timer running"
    );
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, _)| name == "time_entry.idle_timeout")
    );
    assert!(
        events
            .iter()
            .any(|(name, _)| name == "time_entry.needs_review")
    );
    let review = ann
        .post("/api/v1/timer/review", json!({"action": "trim"}))
        .await;
    assert_eq!(review.status, 200, "{}", review.json);
    assert_eq!(review.json["stopped"], true);
    let entry = &review.json["time_entry"];
    assert_eq!(entry["id"], id);
    assert_eq!(entry["end_time"], "2026-03-04T10:30:00Z");
    assert_eq!(entry["duration_seconds"], 1800);
}

#[tokio::test]
async fn idle_answer_yes_resets_and_a_stale_answer_is_ignored() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    ann.post("/api/v1/timer/start", json!({"project_id": w.project}))
        .await;
    app.set_now("2026-03-04T10:31:00Z");
    app.run_job("check_idle_timers").await;
    let status = ann.get("/api/v1/timer/status").await.json;
    let token = status["timer"]["idle_notified_at"]
        .as_str()
        .unwrap()
        .to_owned();
    let yes = ann
        .post(
            "/api/v1/timer/idle-response",
            json!({"answer": "yes", "notified_at": token}),
        )
        .await;
    assert_eq!(yes.status, 200, "{}", yes.json);
    assert_eq!(yes.json["stopped"], false);
    assert_eq!(yes.json["already_resolved"], false);
    let stale = ann
        .post(
            "/api/v1/timer/idle-response",
            json!({"answer": "stop", "notified_at": token}),
        )
        .await;
    assert_eq!(stale.json["already_resolved"], true);
    assert_eq!(stale.json["stopped"], false);
    let status = ann.get("/api/v1/timer/status").await;
    assert_eq!(status.json["active"], true, "the yes kept it running");
}

#[tokio::test]
async fn idle_unanswered_auto_stop_credits_the_window() {
    let app = app().await;
    let w = seed(&app, None).await;
    set_setting(&app, "idle_unanswered_action", "auto_stop").await;
    let ann = app.member().await;
    ann.post("/api/v1/timer/start", json!({"project_id": w.project}))
        .await;
    // Heartbeat at 10:10.
    app.set_now("2026-03-04T10:10:00Z");
    let beat = ann.post("/api/v1/timer/heartbeat", Value::Null).await;
    assert_eq!(beat.status, 204);
    app.set_now("2026-03-04T10:41:00Z");
    app.run_job("check_idle_timers").await;
    app.set_now("2026-03-04T10:47:00Z");
    app.run_job("check_idle_timers").await;
    let status = ann.get("/api/v1/timer/status").await;
    assert_eq!(status.json["active"], false, "{}", status.json);
    let list = ann.get("/api/v1/time-entries").await;
    let entry = &list.json["time_entries"][0];
    // Credited to last activity (10:10) + 30 minutes = 10:40.
    assert_eq!(entry["end_time"], "2026-03-04T10:40:00Z");
    assert_eq!(entry["duration_seconds"], 2400);
}

#[tokio::test]
async fn favourite_projects_are_kept_per_person() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let added = ann
        .post(
            "/api/v1/users/me/favorites/projects",
            json!({"project_id": w.project}),
        )
        .await;
    assert_eq!(added.status, 201, "{}", added.json);
    let again = ann
        .post(
            "/api/v1/users/me/favorites/projects",
            json!({"project_id": w.project}),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.json);
    let list = ann.get("/api/v1/users/me/favorites/projects").await;
    assert_eq!(list.json["favorites"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["favorites"][0]["project_name"], "Alpha work");
    let bob = app.member().await;
    assert_eq!(
        bob.get("/api/v1/users/me/favorites/projects").await.json["favorites"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let removed = ann
        .delete(&format!(
            "/api/v1/users/me/favorites/projects/{}",
            w.project
        ))
        .await;
    assert_eq!(removed.status, 200, "{}", removed.json);
    assert_eq!(
        ann.delete(&format!(
            "/api/v1/users/me/favorites/projects/{}",
            w.project
        ))
        .await
        .status,
        404
    );
}

#[tokio::test]
async fn focus_session_runs_cycles_and_stops_its_entry() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let started = ann
        .post(
            "/api/v1/focus-sessions/start",
            json!({"project_id": w.project, "pomodoro_length": 25}),
        )
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let session_id = started.json["session"]["id"].as_i64().unwrap();
    assert!(
        started.json["time_entry"]["is_active"]
            .as_bool()
            .unwrap_or(false)
            || started.json["time_entry"]["end_time"].is_null()
    );
    let cycle = ann
        .post(
            &format!("/api/v1/focus-sessions/{session_id}/cycle"),
            Value::Null,
        )
        .await;
    assert_eq!(cycle.status, 200, "{}", cycle.json);
    assert_eq!(cycle.json["session"]["cycles_completed"], 1);
    assert_eq!(cycle.json["needs_long_break"], false);
    let interrupt = ann
        .post(
            &format!("/api/v1/focus-sessions/{session_id}/interrupt"),
            json!({"reason": "phone call"}),
        )
        .await;
    assert_eq!(interrupt.json["session"]["interruptions"], 1);
    app.set_now("2026-03-04T10:25:00Z");
    let finish = ann
        .post(
            "/api/v1/focus-sessions/finish",
            json!({"session_id": session_id, "notes": "Deep work"}),
        )
        .await;
    assert_eq!(finish.status, 200, "{}", finish.json);
    assert!(finish.json["session"]["ended_at"].is_string());
    assert_eq!(finish.json["summary"]["cycles_completed"], 1);
    let status = ann.get("/api/v1/timer/status").await;
    assert_eq!(status.json["active"], false, "finish stops the timer");
    let summary = ann.get("/api/v1/focus-sessions/summary?days=7").await;
    assert_eq!(summary.json["total_sessions"], 1);
    assert_eq!(summary.json["cycles_completed"], 1);
    assert_eq!(summary.json["total_minutes"], 25);
    // A second active session is refused with 409.
    let _ = ann
        .post(
            "/api/v1/focus-sessions/start",
            json!({"project_id": w.project}),
        )
        .await;
    let dup = ann
        .post(
            "/api/v1/focus-sessions/start",
            json!({"project_id": w.project}),
        )
        .await;
    assert_eq!(dup.status, 409, "{}", dup.json);
}

#[tokio::test]
async fn time_approval_doors_request_and_list_through_the_approvals_rules() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    let id = entry["id"].as_i64().unwrap();
    let admin = app.admin().await;
    let requested = ann
        .post(
            &format!("/api/v1/time-entries/{id}/request-approval"),
            json!({"comment": "Please check"}),
        )
        .await;
    assert_eq!(requested.status, 200, "{}", requested.json);
    assert_eq!(requested.json["approval"]["time_entry_id"], id);
    assert_eq!(
        requested.json["approval"]["request_comment"],
        "Please check"
    );
    assert_eq!(requested.json["approval"]["approval_level"], 1);
    let approval_id = requested.json["approval"]["id"].as_i64().unwrap();
    let pending = ann
        .post(
            &format!("/api/v1/time-entries/{id}/request-approval"),
            json!({}),
        )
        .await;
    assert_eq!(pending.status, 400, "{}", pending.json);
    assert_eq!(pending.json["code"], "already_pending");
    let list = admin.get("/api/v1/time-entry-approvals").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["approvals"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["approvals"][0]["id"], approval_id);
    let mine = ann.get("/api/v1/time-entry-approvals/mine").await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    assert_eq!(mine.json["approvals"][0]["id"], approval_id);
    // Another person's approval request is not visible through the mine door.
    let bob = app.member().await;
    let other_mine = bob.get("/api/v1/time-entry-approvals/mine").await;
    assert_eq!(other_mine.json["approvals"].as_array().unwrap().len(), 0);

    // What moved to approvals: another person cannot request approval for this entry.
    let hidden = bob
        .post(
            &format!("/api/v1/time-entries/{id}/request-approval"),
            json!({}),
        )
        .await;
    assert_eq!(hidden.status, 404, "{}", hidden.json);
}

#[tokio::test]
async fn preview_import_and_idempotency() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    let preview = ann
        .post(
            "/api/v1/time-entries/preview",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:30:00Z",
                "end_time": "2026-03-04T10:30:00Z"
            }),
        )
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["preview"], true);
    assert_eq!(preview.json["checks"]["overlapping_entry"], true);
    assert_eq!(preview.json["checks"]["ok"], false);

    let csv = format!(
        "project_id,start_time,end_time,notes,billable\n{},\"2026-03-04T11:00:00Z\",\"2026-03-04T12:00:00Z\",Imported,false\n{},\"2026-03-04T13:00:00Z\",\"2026-03-04T14:00:00Z\",Second,true\n",
        w.project, w.project
    );
    let imported = ann
        .post("/api/v1/time-entries/import-csv", json!({"csv": csv}))
        .await;
    assert_eq!(imported.status, 200, "{}", imported.json);
    assert_eq!(imported.json["created"], 2);
    assert_eq!(imported.json["failed"], 0);

    let keyed = ann
        .clone()
        .with_header("idempotency-key", "test-key-1")
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T15:00:00Z",
                "end_time": "2026-03-04T16:00:00Z"
            }),
        )
        .await;
    assert_eq!(keyed.status, 201, "{}", keyed.json);
    let replay = ann
        .clone()
        .with_header("idempotency-key", "test-key-1")
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T15:00:00Z",
                "end_time": "2026-03-04T16:00:00Z"
            }),
        )
        .await;
    assert_eq!(replay.status, 201, "{}", replay.json);
    assert_eq!(
        replay.json["time_entry"]["id"],
        keyed.json["time_entry"]["id"]
    );
}

#[tokio::test]
async fn bulk_create_skips_weekends_and_exports_csv_and_pdf() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk-create",
            json!({
                "project_id": w.project,
                "start_date": "2026-03-06",
                "end_date": "2026-03-09",
                "start_time": "09:00",
                "end_time": "10:00",
                "skip_weekends": true,
                "notes": "Bulk work"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["created"], 2, "Friday and Monday only");
    let list = ann.get("/api/v1/time-entries").await;
    assert_eq!(list.json["total"], 2);
    let csv = ann.get("/api/v1/time-entries/export/csv").await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    assert!(text.contains("Duration (hours)"), "{text}");
    assert!(text.contains("Bulk work"), "{text}");
    let pdf = ann.get("/api/v1/time-entries/export/pdf").await;
    assert_eq!(
        pdf.status,
        200,
        "{}",
        String::from_utf8_lossy(&pdf.body[..pdf.body.len().min(200)])
    );
    assert!(pdf.body.starts_with(b"%PDF"));
}

#[tokio::test]
async fn timer_adjust_set_start_switch_and_resume() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let started = ann
        .post("/api/v1/timer/start", json!({"project_id": w.project}))
        .await;
    let id = started.json["timer"]["id"].as_i64().unwrap();
    app.set_now("2026-03-04T10:10:00Z");
    let adjust = ann
        .post("/api/v1/timer/adjust", json!({"delta_minutes": 10}))
        .await;
    assert_eq!(adjust.status, 200, "{}", adjust.json);
    assert_eq!(adjust.json["start_time"], "2026-03-04T09:50:00Z");
    let future = ann
        .post(
            "/api/v1/timer/set-start",
            json!({"start_time": "2026-03-04T11:00:00"}),
        )
        .await;
    assert_eq!(future.status, 400, "{}", future.json);
    let set = ann
        .post(
            "/api/v1/timer/set-start",
            json!({"start_time": "2026-03-04T09:30:00"}),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.json);
    assert_eq!(set.json["start_time"], "2026-03-04T09:30:00Z");
    let switched = ann
        .post(
            "/api/v1/timer/switch-project",
            json!({"project_id": w.other_project}),
        )
        .await;
    assert_eq!(switched.status, 200, "{}", switched.json);
    assert_eq!(switched.json["timer"]["project_name"], "Beta work");
    let stopped = ann.post("/api/v1/timer/stop", Value::Null).await;
    assert_eq!(stopped.status, 200, "{}", stopped.json);
    let resumed = ann
        .post(&format!("/api/v1/timer/resume/{id}"), Value::Null)
        .await;
    assert_eq!(resumed.status, 201, "{}", resumed.json);
    assert_eq!(resumed.json["timer"]["project_id"], w.other_project);

    // Timer page data has what the screen needs.
    let page = ann.get("/api/v1/timer/page").await;
    assert_eq!(page.status, 200, "{}", page.json);
    assert!(page.json["projects"].as_array().unwrap().len() >= 2);
    assert_eq!(page.json["status"]["active"], true);
    assert!(page.json["focus"]["defaults"]["pomodoro_length"].is_number());
    let options = ann.get("/api/v1/time-entries/options").await;
    assert_eq!(options.status, 200, "{}", options.json);
    let tasks = ann
        .get(&format!("/api/v1/timesheet/projects/{}/tasks", w.project))
        .await;
    assert_eq!(tasks.json["tasks"][0]["name"], "Design");
}

#[tokio::test]
async fn api_keys_need_their_scope_and_work_for_time() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let read_only = app.api_key(&ann, &["read:time_entries"]).await;
    assert_eq!(read_only.get("/api/v1/time-entries").await.status, 200);
    let create = read_only
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z"
            }),
        )
        .await;
    assert_eq!(create.status, 403, "{}", create.json);
    let full = app
        .api_key(&ann, &["read:time_entries", "write:time_entries"])
        .await;
    let created = full
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z"
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
}

#[tokio::test]
async fn moving_a_task_moves_only_open_hours_and_reprices_them() {
    let app = app().await;
    let w = seed(&app, Some(100_0000)).await;
    let ann = app.member().await;
    let other = w.other_project;
    app.write(move |tx| {
        tx.execute(
            "UPDATE projects SET hourly_rate = 2000000 WHERE id = ?1",
            [other],
        )?;
        Ok(())
    })
    .await;
    let open = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project, "task_id": w.task,
                "start_time": "2026-03-04T09:00:00Z", "end_time": "2026-03-04T10:00:00Z",
                "notes": "Open work on the task"
            }),
        )
        .await;
    assert_eq!(open.status, 201, "{}", open.json);
    let open_id = open.json["time_entry"]["id"].as_i64().unwrap();
    let billed = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project, "task_id": w.task,
                "start_time": "2026-03-04T11:00:00Z", "end_time": "2026-03-04T12:00:00Z",
                "notes": "Work on a sent bill"
            }),
        )
        .await;
    let billed_id = billed.json["time_entry"]["id"].as_i64().unwrap();
    let closed = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project, "task_id": w.task,
                "start_time": "2026-03-11T09:00:00Z", "end_time": "2026-03-11T10:00:00Z",
                "notes": "Work in a closed week"
            }),
        )
        .await;
    let closed_id = closed.json["time_entry"]["id"].as_i64().unwrap();
    let ann_id = ann.user_id;
    let project = w.project;
    let task = w.task;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, project_id, client_name, client_id, status, issue_date, due_date, created_by, created_at, updated_at)
             VALUES ('2026-009', ?1, 'Alpha', ?2, 'sent', '2026-03-04', '2026-04-04', ?3, ?4, ?4)",
            params![project, w.client, ann_id, now],
        )?;
        let invoice = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at) VALUES (?1, ?2, 10000, ?3)",
            params![billed_id, invoice, now],
        )?;
        tx.execute(
            "INSERT INTO timesheet_periods (user_id, period_type, period_start, period_end, status, created_at, updated_at)
             VALUES (?1, 'weekly', '2026-03-09', '2026-03-15', 'closed', ?2, ?2)",
            params![ann_id, now],
        )?;
        Ok(())
    })
    .await;
    let moved = app
        .write(move |tx| twb_time::store::move_task_hours(tx, task, other))
        .await;
    assert_eq!(moved.moved, 1);
    assert_eq!(moved.stayed, 2);
    let admin = app.admin().await;
    let open_after = admin.get(&format!("/api/v1/time-entries/{open_id}")).await;
    assert_eq!(open_after.json["time_entry"]["project_id"], other);
    assert_eq!(open_after.json["time_entry"]["billable_rate"], json!(200));
    let billed_after = admin
        .get(&format!("/api/v1/time-entries/{billed_id}"))
        .await;
    assert_eq!(billed_after.json["time_entry"]["project_id"], w.project);
    assert_eq!(billed_after.json["time_entry"]["billable_rate"], json!(100));
    let closed_after = admin
        .get(&format!("/api/v1/time-entries/{closed_id}"))
        .await;
    assert_eq!(closed_after.json["time_entry"]["project_id"], w.project);
}

#[tokio::test]
async fn the_time_list_filters_by_client_custom_fields() {
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let client = w.client;
    let ann_id = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "UPDATE clients SET custom_fields = '{\"region\":\"north\"}' WHERE id = ?1",
            [client],
        )?;
        tx.execute(
            "UPDATE clients SET custom_fields = '{\"region\":\"south\"}' WHERE name = 'Beta'",
            [],
        )?;
        tx.execute(
            "INSERT INTO custom_field_definitions (field_key, entity_type, label, description, is_mandatory, is_active, \"order\", created_by, created_at, updated_at)
             VALUES ('region', 'client', 'Region', 'Where the client is', 0, 1, 0, ?1, ?2, ?2)",
            params![ann_id, now],
        )?;
        Ok(())
    })
    .await;
    add_entry(
        &ann,
        w.project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
    )
    .await;
    add_entry(
        &ann,
        w.other_project,
        "2026-03-04T11:00:00Z",
        "2026-03-04T12:00:00Z",
    )
    .await;
    let north = ann
        .get("/api/v1/time-entries?custom_field_region=north")
        .await;
    assert_eq!(north.status, 200, "{}", north.json);
    assert_eq!(north.json["total"], 1);
    assert_eq!(north.json["items"][0]["project_id"], w.project);
    let south = ann
        .get("/api/v1/time-entries?custom_field_region=south")
        .await;
    assert_eq!(south.json["total"], 1);
    assert_eq!(south.json["items"][0]["project_id"], w.other_project);
    let none = ann
        .get("/api/v1/time-entries?custom_field_region=east")
        .await;
    assert_eq!(none.json["total"], 0);
    let options = ann.get("/api/v1/time-entries/options").await;
    assert_eq!(
        options.json["client_custom_fields"][0]["field_key"],
        "region"
    );
    assert_eq!(options.json["client_custom_fields"][0]["label"], "Region");
}

#[tokio::test]
async fn csv_import_reads_an_uploaded_file_too() {
    use std::io::Write;
    use twb_core::axum::http::Method;
    let app = app().await;
    let w = seed(&app, None).await;
    let ann = app.member().await;
    let csv = format!(
        "project_id,start_time,end_time,notes,billable\n{},\"2026-03-04T11:00:00Z\",\"2026-03-04T12:00:00Z\",Uploaded,true\n",
        w.project
    );
    let boundary = "----twbtestboundary";
    let mut body = Vec::new();
    write!(
        &mut body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"entries.csv\"\r\nContent-Type: text/csv\r\n\r\n"
    )
    .unwrap();
    body.extend_from_slice(csv.as_bytes());
    write!(&mut body, "\r\n--{boundary}--\r\n").unwrap();
    let reply = ann
        .send(
            Method::POST,
            "/api/v1/time-entries/import-csv",
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["created"], 1);
    assert_eq!(reply.json["failed"], 0);
    let list = ann.get("/api/v1/time-entries").await;
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["items"][0]["notes"], "Uploaded");
}

#[tokio::test]
async fn two_parallel_timer_starts_leave_one_timer_for_one_person() {
    let first_app = app().await;
    let w = seed(&first_app, None).await;
    let ann = first_app.member().await;
    let one = ann.clone();
    let two = ann.clone();
    let project = w.project;
    let (first, second) = tokio::join!(
        one.post("/api/v1/timer/start", json!({"project_id": project})),
        two.post("/api/v1/timer/start", json!({"project_id": project})),
    );
    let mut statuses = [first.status, second.status];
    statuses.sort();
    assert_eq!(statuses, [201, 409], "{} {}", first.json, second.json);
    let ann_id = ann.user_id;
    let active: i64 = first_app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND end_time IS NULL",
                [ann_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(active, 1);

    // Two people at the same moment each get their own running timer.
    let app2 = app().await;
    let w2 = seed(&app2, None).await;
    let ann = app2.member().await;
    let bob = app2.member().await;
    let a = ann.clone();
    let b = bob.clone();
    let project2 = w2.project;
    let (ra, rb) = tokio::join!(
        a.post("/api/v1/timer/start", json!({"project_id": project2})),
        b.post("/api/v1/timer/start", json!({"project_id": project2})),
    );
    assert_eq!(ra.status, 201, "{}", ra.json);
    assert_eq!(rb.status, 201, "{}", rb.json);

    // When the office allows more than one timer, two tabs may both start one.
    let app3 = app().await;
    let w3 = seed(&app3, None).await;
    set_setting(&app3, "single_active_timer", "false").await;
    let ann = app3.member().await;
    let a = ann.clone();
    let b = ann.clone();
    let project3 = w3.project;
    let (ra, rb) = tokio::join!(
        a.post("/api/v1/timer/start", json!({"project_id": project3})),
        b.post("/api/v1/timer/start", json!({"project_id": project3})),
    );
    assert_eq!(ra.status, 201, "{}", ra.json);
    assert_eq!(rb.status, 201, "{}", rb.json);
}

#[tokio::test]
async fn the_work_day_follows_the_office_timezone() {
    let app = app().await;
    let w = seed(&app, None).await;
    set_setting(&app, "timezone", "Europe/Rome").await;
    let ann = app.member().await;
    // 23:30 UTC on 3 March is 00:30 on 4 March in Rome.
    let entry = add_entry(
        &ann,
        w.project,
        "2026-03-03T23:30:00Z",
        "2026-03-04T00:30:00Z",
    )
    .await;
    assert_eq!(entry["work_date"], "2026-03-04");
    assert_eq!(entry["start_time"], "2026-03-03T23:30:00Z");
}

#[tokio::test]
async fn a_person_idempotency_key_replays_only_the_same_request_and_hides_money_again() {
    let app = app().await;
    let w = seed(&app, Some(100_0000)).await;
    let admin = app.admin().await;
    let body = json!({
        "project_id": w.project,
        "start_time": "2026-03-04T17:00:00Z",
        "end_time": "2026-03-04T18:00:00Z"
    });
    let first = admin
        .clone()
        .with_header("idempotency-key", "p-1")
        .post("/api/v1/time-entries", body.clone())
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    assert_eq!(first.json["time_entry"]["billable_rate"], json!(100));
    let id = first.json["time_entry"]["id"].clone();
    let again = admin
        .clone()
        .with_header("idempotency-key", "p-1")
        .post("/api/v1/time-entries", body.clone())
        .await;
    assert_eq!(again.status, 201, "{}", again.json);
    assert_eq!(again.json["time_entry"]["id"], id);
    // Another body with the same key is refused with 422.
    let other = json!({
        "project_id": w.project,
        "start_time": "2026-03-04T18:00:00Z",
        "end_time": "2026-03-04T19:00:00Z"
    });
    let mismatch = admin
        .clone()
        .with_header("idempotency-key", "p-1")
        .post("/api/v1/time-entries", other)
        .await;
    assert_eq!(mismatch.status, 422, "{}", mismatch.json);
    assert_eq!(mismatch.json["code"], "idempotency_mismatch");
    // When the right to see prices is gone, the replay hides the money too.
    app.write(|tx| {
        tx.execute(
            "DELETE FROM role_permissions
             WHERE role_id = (SELECT id FROM roles WHERE name = 'admin')
               AND permission_id = (SELECT id FROM permissions WHERE name = 'see_prices')",
            [],
        )?;
        Ok(())
    })
    .await;
    let replay = admin
        .clone()
        .with_header("idempotency-key", "p-1")
        .post("/api/v1/time-entries", body)
        .await;
    assert_eq!(replay.status, 201, "{}", replay.json);
    assert_eq!(replay.json["time_entry"]["id"], id);
    assert!(replay.json["time_entry"]["billable_rate"].is_null());
    // An error is not kept.
    let bad = json!({
        "project_id": 99999,
        "start_time": "2026-03-04T20:00:00Z",
        "end_time": "2026-03-04T21:00:00Z"
    });
    let failed = admin
        .clone()
        .with_header("idempotency-key", "p-bad")
        .post("/api/v1/time-entries", bad)
        .await;
    assert!(failed.status >= 400, "{}", failed.json);
    let rows: i64 = app
        .read(|r| {
            Ok(
                r.query_row("SELECT count(*) FROM time_idempotency_keys", [], |x| {
                    x.get(0)
                })?,
            )
        })
        .await;
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn an_api_key_idempotency_key_on_time_entries_replays_the_entry() {
    let app = TestApp::new(vec![
        twb_time::area(),
        twb_approvals::area(),
        twb_settings::area(),
        twb_apikeys::area(),
    ])
    .await;
    let w = seed(&app, Some(100_0000)).await;
    let ann = app.member().await;
    let key = app.api_key(&ann, &["write:time_entries"]).await;
    let body = json!({
        "project_id": w.project,
        "start_time": "2026-03-04T09:00:00Z",
        "end_time": "2026-03-04T10:00:00Z"
    });
    let first = key
        .clone()
        .with_header("idempotency-key", "api-1")
        .post("/api/v1/time-entries", body.clone())
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    let id = first.json["time_entry"]["id"].clone();
    let again = key
        .clone()
        .with_header("idempotency-key", "api-1")
        .post("/api/v1/time-entries", body)
        .await;
    assert_eq!(again.status, 201, "{}", again.json);
    assert_eq!(again.json["time_entry"]["id"], id);
    let other = json!({
        "project_id": w.project,
        "start_time": "2026-03-04T10:00:00Z",
        "end_time": "2026-03-04T11:00:00Z"
    });
    let mismatch = key
        .clone()
        .with_header("idempotency-key", "api-1")
        .post("/api/v1/time-entries", other)
        .await;
    assert_eq!(mismatch.status, 422, "{}", mismatch.json);
    assert_eq!(mismatch.json["code"], "idempotency_mismatch");
    let count: i64 = app
        .read(|r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 1);
}

#[tokio::test]
async fn the_form_options_carry_the_office_break_rule_and_saves_return_the_overwork_note() {
    use twb_core::{Area, Setting};
    fn breaks() -> Area {
        Area::new("test_breaks").settings(&[
            Setting::dec("break_after_hours_1", "5", "Break 1 after"),
            Setting::int("break_minutes_1", "20", "Break 1 minutes"),
            Setting::dec("break_after_hours_2", "8", "Break 2 after"),
            Setting::int("break_minutes_2", "40", "Break 2 minutes"),
        ])
    }
    fn notes() -> Area {
        Area::new("test_note").save_note(|_, _, day| {
            Ok(Some(json!({
                "level": "overtime",
                "day": day.to_string(),
                "text": "Saved. A long day."
            })))
        })
    }
    let app = TestApp::new(vec![
        twb_time::area(),
        twb_approvals::area(),
        twb_settings::area(),
        breaks(),
        notes(),
    ])
    .await;
    let w = seed(&app, Some(100_0000)).await;
    let ann = app.member().await;

    let options = ann.get("/api/v1/time-entries/options").await;
    assert_eq!(options.status, 200, "{}", options.json);
    assert_eq!(options.json["break_rule"]["after_hours_1"], 5);
    assert_eq!(options.json["break_rule"]["minutes_1"], 20);
    assert_eq!(options.json["break_rule"]["after_hours_2"], 8);
    assert_eq!(options.json["break_rule"]["minutes_2"], 40);

    let reply = ann
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": w.project,
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T17:30:00Z",
                "notes": "Long day",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["notice"]["level"], "overtime");
    assert_eq!(reply.json["notice"]["day"], "2026-03-04");
    assert_eq!(reply.json["notice"]["text"], "Saved. A long day.");
    let id = reply.json["time_entry"]["id"].as_i64().unwrap();
    let updated = ann
        .patch(
            &format!("/api/v1/time-entries/{id}"),
            json!({"notes": "Changed"}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["notice"]["level"], "overtime");
}

#[tokio::test]
async fn imported_hours_keep_their_source_in_reads_and_edits() {
    let app = app().await;
    let admin = app.admin().await;
    let w = seed(&app, None).await;
    for (source, day) in [("import", "2026-03-02"), ("toggl", "2026-03-03")] {
        let made = admin
            .post(
                "/api/v1/time-entries",
                json!({
                    "project_id": w.project,
                    "start_time": format!("{day}T09:00:00Z"),
                    "end_time": format!("{day}T10:00:00Z"),
                    "source": source,
                }),
            )
            .await;
        assert_eq!(made.status, 201, "{}", made.json);
        assert_eq!(made.json["time_entry"]["source"], source, "{}", made.json);
    }
    let imported = admin.get("/api/v1/time-entries?source=import").await;
    assert_eq!(imported.status, 200, "{}", imported.json);
    assert_eq!(imported.json["total"], 1, "{}", imported.json);
    assert_eq!(imported.json["items"][0]["source"], "import");
    let toggl = admin.get("/api/v1/time-entries?source=toggl").await;
    assert_eq!(toggl.json["total"], 1, "{}", toggl.json);
    let id = imported.json["items"][0]["id"].as_i64().unwrap();
    let one = admin.get(&format!("/api/v1/time-entries/{id}")).await;
    assert_eq!(one.json["time_entry"]["source"], "import");
    // An edit of another field keeps the source.
    let edited = admin
        .patch(
            &format!("/api/v1/time-entries/{id}"),
            json!({"notes": "changed"}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["time_entry"]["source"], "import");
    let csv = admin.get("/api/v1/time-entries/export/csv").await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    assert!(text.contains("import"), "{text}");
}

#[tokio::test]
async fn open_hours_are_billable_unpaid_hours_on_no_bill() {
    let app = app().await;
    let w = seed(&app, None).await;
    let admin = app.admin().await;
    let user = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (id, invoice_number, client_name, client_id, issue_date, due_date, created_by, created_at, updated_at)
             VALUES (1, 'INV-1', 'Alpha', ?1, '2026-03-04', '2026-04-04', ?2, ?3, ?3)",
            params![w.client, user, now],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, status, is_fixed_fee, created_at, updated_at)
             VALUES (99, 'Fixed', ?1, 1, 'active', 1, ?2, ?2)",
            params![w.client, now],
        )?;
        let entry = |id: i64, project: Option<i64>, client: Option<i64>, day: &str,
                     end: Option<&str>, seconds: i64, billable: i64, paid: i64, source: &str|
         -> twb_core::Result<()> {
            tx.execute(
                "INSERT INTO time_entries (id, user_id, project_id, client_id, work_date, start_time, end_time,
                   duration_seconds, billable, paid, source, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![
                    id,
                    user,
                    project,
                    client,
                    day,
                    format!("{day}T08:00:00Z"),
                    end.map(|t| format!("{day}T{t}")),
                    seconds,
                    billable,
                    paid,
                    source,
                    now
                ],
            )?;
            Ok(())
        };
        entry(1, Some(w.project), None, "2026-03-02", Some("09:00:00Z"), 3600, 1, 0, "manual")?;
        entry(2, Some(w.project), None, "2026-03-02", Some("09:00:00Z"), 3600, 1, 0, "manual")?;
        entry(3, Some(w.project), None, "2026-03-02", Some("09:00:00Z"), 3600, 1, 0, "manual")?;
        entry(4, Some(99), None, "2026-03-02", Some("09:00:00Z"), 3600, 1, 0, "manual")?;
        entry(5, Some(w.project), None, "2026-03-02", Some("09:00:00Z"), 3600, 0, 0, "manual")?;
        entry(6, Some(w.project), None, "2026-03-04", None, 3600, 1, 0, "manual")?;
        entry(7, Some(w.project), None, "2026-03-04", Some("09:00:00Z"), 3600, 1, 1, "manual")?;
        entry(8, None, Some(w.client), "2026-03-04", Some("09:00:00Z"), 3600, 1, 0, "manual")?;
        entry(9, Some(w.other_project), None, "2026-03-05", Some("09:00:00Z"), 7200, 1, 0, "manual")?;
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at) VALUES (2, 1, 10000, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at, released_at, released_reason)
             VALUES (3, 1, 10000, ?1, ?1, 'redo')",
            [now],
        )?;
        Ok(())
    })
    .await;
    let open = |filter: twb_time::open::OpenFilter| {
        let app = &app;
        async move {
            let ids: Vec<i64> = app
                .read(move |r| {
                    Ok(twb_time::open::open_entries(r, &filter)?
                        .into_iter()
                        .map(|e| e.id)
                        .collect::<Vec<_>>())
                })
                .await;
            ids
        }
    };
    let all = open(twb_time::open::OpenFilter::default()).await;
    assert_eq!(all, vec![1, 3, 8, 9], "open hours and released links only");
    let project = open(twb_time::open::OpenFilter {
        project_ids: Some(vec![w.project]),
        client_entries: Some(w.client),
        from: Some("2026-03-01".parse().unwrap()),
        to: Some("2026-03-04".parse().unwrap()),
        user_id: None,
    })
    .await;
    assert_eq!(project, vec![1, 3, 8]);
    let nobody = open(twb_time::open::OpenFilter {
        project_ids: Some(Vec::new()),
        client_entries: None,
        from: None,
        to: None,
        user_id: None,
    })
    .await;
    assert!(nobody.is_empty());
    let another_user = open(twb_time::open::OpenFilter {
        user_id: Some(user + 1000),
        ..Default::default()
    })
    .await;
    assert!(another_user.is_empty());
}

#[tokio::test]
async fn saving_an_entry_shows_budget_warnings_before_it_is_written() {
    let app = app().await;
    let admin = app.admin().await;
    let w = seed(&app, Some(100_0000)).await;
    let project = w.project;
    app.write(move |tx| {
        tx.execute(
            "UPDATE projects SET budget_amount = 10000000, estimated_hours = 800000,
                 budget_threshold_percent = 80 WHERE id = ?1",
            [project],
        )?;
        Ok(())
    })
    .await;

    // One hour of ten: under the threshold, so no warning.
    let small = admin
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": project,
                "start_time": "2026-03-02T09:00:00Z",
                "end_time": "2026-03-02T10:00:00Z",
                "notes": "Small step",
            }),
        )
        .await;
    assert_eq!(small.status, 201, "{}", small.json);
    assert_eq!(small.json["warnings"], json!([]), "{}", small.json);

    // Seven more hours take the project to 80%: the reply says so, and the entry is not
    // counted twice (the warning says 80%, not 160%).
    let week = admin
        .post(
            "/api/v1/timesheet/entries",
            json!({"project_id": project, "date": "2026-03-03", "hours": "7", "notes": "Day two"}),
        )
        .await;
    assert_eq!(week.status, 201, "{}", week.json);
    let warnings = week.json["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{}", week.json);
    assert_eq!(warnings[0]["scope"], "project");
    assert_eq!(warnings[0]["unit"], "money");
    assert_eq!(warnings[0]["level"], "warning");
    assert_eq!(warnings[0]["percentage"], json!(80));
    assert!(
        warnings[0]["message"]
            .as_str()
            .unwrap()
            .contains("80.0% of its budget"),
        "{}",
        warnings[0]
    );

    // A manual entry with a duration also checks before it saves.
    let manual = admin
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": project,
                "date": "2026-03-04",
                "duration_seconds": 3600,
                "notes": "One more hour",
            }),
        )
        .await;
    assert_eq!(manual.status, 201, "{}", manual.json);
    let warnings = manual.json["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{}", manual.json);
    assert_eq!(warnings[0]["percentage"], json!(90));
    assert!(
        warnings[0]["message"]
            .as_str()
            .unwrap()
            .contains("90.0% of its budget"),
        "{}",
        warnings[0]
    );
}
