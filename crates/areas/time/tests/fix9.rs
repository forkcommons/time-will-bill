//! Tests for the faults of review rev2 in the time area: schedule edit rights, bulk rights and
//! billable default, timer set-start lock and price day, search case folding, event audiences,
//! template start.
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const NOW: &str = "2026-03-04T10:00:00Z";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_time::area(),
        twb_approvals::area(),
        twb_settings::area(),
        twb_hourtemplates::area(),
    ])
    .await;
    app.set_now(NOW);
    app
}

async fn seed_project(app: &TestApp, billable: bool) -> (i64, i64, i64) {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, billable, created_at, updated_at) VALUES ('Alpha', 'active', 1, ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, billable, status, hourly_rate, created_at, updated_at)
             VALUES ('Alpha work', ?1, ?2, 'active', 1000000, ?3, ?3)",
            params![client, billable, now],
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, billable, status, created_at, updated_at)
             VALUES ('Beta work', ?1, 1, 'active', ?2, ?2)",
            params![client, now],
        )?;
        Ok((client, project, tx.last_insert_rowid()))
    })
    .await
}

async fn add_entry(who: &Client, project: i64, start: &str, end: &str, notes: &str) -> Value {
    let reply = who
        .post(
            "/api/v1/time-entries",
            json!({
                "project_id": project,
                "start_time": start,
                "end_time": end,
                "notes": notes,
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["time_entry"].clone()
}

#[tokio::test]
async fn schedule_fields_need_edit_own_time_entries() {
    let app = app().await;
    let (_client, project, other) = seed_project(&app, true).await;
    let worker = app
        .with_permissions(&["create_time_entries", "view_own_time_entries"])
        .await;
    let entry = add_entry(
        &worker,
        project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
        "Work that is long enough",
    )
    .await;
    let id = entry["id"].as_i64().unwrap();
    let reply = worker
        .patch(
            &format!("/api/v1/time-entries/{id}"),
            json!({
                "project_id": other,
                "start_time": "2026-03-04T07:00:00Z",
                "end_time": "2026-03-04T13:00:00Z",
                "break_seconds": 600,
                "notes": "changed notes",
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["time_entry"]["project_id"], project);
    assert_eq!(reply.json["time_entry"]["duration_seconds"], 3600);
    assert_eq!(
        reply.json["time_entry"]["start_time"],
        "2026-03-04T09:00:00Z"
    );
    assert_eq!(reply.json["time_entry"]["break_seconds"], 0);
    assert_eq!(reply.json["time_entry"]["notes"], "changed notes");
}

#[tokio::test]
async fn bulk_delete_needs_delete_rights_and_bulk_edit_needs_edit_all() {
    let app = app().await;
    let (_client, project, _other) = seed_project(&app, true).await;
    let ann = app.member().await;
    let entry = add_entry(
        &ann,
        project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
        "Ann's work that is long enough",
    )
    .await;
    let id = entry["id"].as_i64().unwrap();
    let editor = app
        .with_permissions(&[
            "view_own_time_entries",
            "edit_own_time_entries",
            "edit_all_time_entries",
        ])
        .await;
    let refused = editor
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": [id], "action": "delete"}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    let left: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, 1);

    // edit_all may still mark the entry billable.
    let changed = editor
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": [id], "action": "set_billable", "value": false}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["affected"], 1);

    // delete_all may delete someone else's entry.
    let deleter = app
        .with_permissions(&["view_own_time_entries", "delete_all_time_entries"])
        .await;
    let deleted = deleter
        .post(
            "/api/v1/time-entries/bulk",
            json!({"entry_ids": [id], "action": "delete"}),
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["affected"], 1);
}

#[tokio::test]
async fn bulk_create_follows_the_project_billable_default() {
    let app = app().await;
    let (_client, project, _other) = seed_project(&app, false).await;
    let ann = app.member().await;
    let single = add_entry(
        &ann,
        project,
        "2026-03-02T09:00:00Z",
        "2026-03-02T10:00:00Z",
        "Normal create on a non-billable project",
    )
    .await;
    assert_eq!(single["billable"], false);
    let reply = ann
        .post(
            "/api/v1/time-entries/bulk-create",
            json!({
                "project_id": project,
                "start_date": "2026-03-03",
                "end_date": "2026-03-03",
                "start_time": "09:00",
                "end_time": "10:00",
                "notes": "Bulk create on a non-billable project",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["entries"][0]["billable"], false);
    let asked = ann
        .post(
            "/api/v1/time-entries/bulk-create",
            json!({
                "project_id": project,
                "start_date": "2026-03-04",
                "end_date": "2026-03-04",
                "start_time": "09:00",
                "end_time": "10:00",
                "notes": "Bulk create that asks for billable",
                "billable": true,
            }),
        )
        .await;
    assert_eq!(asked.status, 201, "{}", asked.json);
    assert_eq!(asked.json["entries"][0]["billable"], true);
}

async fn cost_rates(app: &TestApp, user_id: i64) {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO user_cost_rates (user_id, cost_rate, start_date, created_at, updated_at)
             VALUES (?1, 200000, '2026-03-03', ?2, ?2), (?1, 300000, '2026-03-04', ?2, ?2)",
            params![user_id, now],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn set_timer_start_refuses_a_closed_week() {
    let app = app().await;
    let (_client, project, _other) = seed_project(&app, true).await;
    let ann = app.member().await;
    cost_rates(&app, ann.user_id).await;
    let started = ann
        .post("/api/v1/timer/start", json!({"project_id": project}))
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let id = started.json["timer"]["id"].as_i64().unwrap();
    let period = ann
        .post(
            "/api/v1/timesheet-periods",
            json!({"reference_date": "2026-03-04"}),
        )
        .await;
    let period_id = period.json["timesheet_period"]["id"].as_i64().unwrap();
    let admin = app.admin().await;
    let closed = admin
        .post(
            &format!("/api/v1/timesheet-periods/{period_id}/close"),
            json!({}),
        )
        .await;
    assert_eq!(closed.status, 200, "{}", closed.json);
    let moved = ann
        .post(
            "/api/v1/timer/set-start",
            json!({"start_time": "2026-03-03T15:00:00Z"}),
        )
        .await;
    assert_eq!(moved.status, 400, "{}", moved.json);
    assert_eq!(moved.json["code"], "timesheet_period_locked");
    let (work_date, cost): (Option<String>, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT work_date, cost_rate FROM time_entries WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(work_date.as_deref(), Some("2026-03-04"));
    assert_eq!(cost, Some(300000));
}

#[tokio::test]
async fn set_timer_start_takes_the_price_of_the_new_day() {
    let app = app().await;
    let (_client, project, _other) = seed_project(&app, true).await;
    let ann = app.member().await;
    cost_rates(&app, ann.user_id).await;
    let started = ann
        .post("/api/v1/timer/start", json!({"project_id": project}))
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let id = started.json["timer"]["id"].as_i64().unwrap();
    let moved = ann
        .post(
            "/api/v1/timer/set-start",
            json!({"start_time": "2026-03-03T15:00:00Z"}),
        )
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    let (work_date, cost): (Option<String>, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT work_date, cost_rate FROM time_entries WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(work_date.as_deref(), Some("2026-03-03"));
    assert_eq!(cost, Some(200000));
}

#[tokio::test]
async fn adjust_timer_refuses_a_closed_day() {
    let app = app().await;
    app.set_now("2026-03-04T01:00:00Z");
    let (_client, project, _other) = seed_project(&app, true).await;
    let ann = app.member().await;
    let started = ann
        .post("/api/v1/timer/start", json!({"project_id": project}))
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let id = started.json["timer"]["id"].as_i64().unwrap();
    let period = ann
        .post(
            "/api/v1/timesheet-periods",
            json!({"reference_date": "2026-03-04"}),
        )
        .await;
    let period_id = period.json["timesheet_period"]["id"].as_i64().unwrap();
    let admin = app.admin().await;
    let closed = admin
        .post(
            &format!("/api/v1/timesheet-periods/{period_id}/close"),
            json!({}),
        )
        .await;
    assert_eq!(closed.status, 200, "{}", closed.json);
    // 01:00Z on 2026-03-04 minus two hours is 23:00Z on 2026-03-03, a day of the closed week.
    let moved = ann
        .post("/api/v1/timer/adjust", json!({"delta_minutes": 120}))
        .await;
    assert_eq!(moved.status, 400, "{}", moved.json);
    assert_eq!(moved.json["code"], "timesheet_period_locked");
    let (work_date, start): (String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT work_date, start_time FROM time_entries WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(work_date, "2026-03-04");
    assert_eq!(start, "2026-03-04T01:00:00Z");
}

#[tokio::test]
async fn search_folds_accents_in_notes_and_tags() {
    let app = app().await;
    let (_client, project, _other) = seed_project(&app, true).await;
    let ann = app.member().await;
    let entry = add_entry(
        &ann,
        project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
        "Café Émile",
    )
    .await;
    let id = entry["id"].as_i64().unwrap();
    let tagged = ann
        .patch(
            &format!("/api/v1/time-entries/{id}"),
            json!({"tags": "Résumé"}),
        )
        .await;
    assert_eq!(tagged.status, 200, "{}", tagged.json);
    for (query, wanted) in [
        ("search=CAF", 1),
        ("search=%C3%A9mile", 1),
        ("search=%C3%89MILE", 1),
        ("search=CAF%C3%89", 1),
        ("search=%C3%89SUM", 1),
    ] {
        let reply = ann.get(&format!("/api/v1/time-entries?{query}")).await;
        assert_eq!(reply.status, 200, "{}: {}", query, reply.json);
        assert_eq!(reply.json["total"], wanted, "{query}: {}", reply.json);
    }
}

#[tokio::test]
async fn time_entry_events_are_announced_to_the_owner() {
    let app = app().await;
    let (_client, project, _other) = seed_project(&app, true).await;
    let ann = app.member().await;
    let uid = ann.user_id;
    let started = ann
        .post("/api/v1/timer/start", json!({"project_id": project}))
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let paused = ann.post("/api/v1/timer/pause", json!({})).await;
    assert_eq!(paused.status, 200, "{}", paused.json);
    let resumed = ann.post("/api/v1/timer/resume", json!({})).await;
    assert_eq!(resumed.status, 200, "{}", resumed.json);
    let stopped = ann.post("/api/v1/timer/stop", json!({})).await;
    assert_eq!(stopped.status, 200, "{}", stopped.json);
    let entry = add_entry(
        &ann,
        project,
        "2026-03-04T09:00:00Z",
        "2026-03-04T10:00:00Z",
        "Some work that is long enough",
    )
    .await;
    let id = entry["id"].as_i64().unwrap();
    let _ = ann
        .patch(
            &format!("/api/v1/time-entries/{id}"),
            json!({"notes": "changed"}),
        )
        .await;
    let _ = ann.delete(&format!("/api/v1/time-entries/{id}")).await;
    let rows: Vec<(String, Option<String>)> = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT name, audience FROM core_events WHERE name LIKE 'time_entry.%' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert!(!rows.is_empty());
    for (name, audience) in &rows {
        let text = audience
            .as_deref()
            .unwrap_or_else(|| panic!("{name} has no audience"));
        let value: Value = serde_json::from_str(text).expect("audience json");
        assert_eq!(value["user_id"], uid, "{name}: {value}");
        assert_eq!(
            value["or_permission"], "view_all_time_entries",
            "{name}: {value}"
        );
    }
}

#[tokio::test]
async fn a_template_starts_a_timer_without_a_project_or_client() {
    let app = app().await;
    let (_client, project, _other) = seed_project(&app, true).await;
    let ann = app.member().await;
    let uid = ann.user_id;
    let template = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO time_entry_templates (user_id, name, project_id, default_notes, billable, created_at, updated_at)
                 VALUES (?1, 'Morning', ?2, 'Standup', 1, ?3, ?3)",
                params![uid, project, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let reply = ann
        .post("/api/v1/timer/start", json!({"template_id": template}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["timer"]["project_id"], project);
    assert_eq!(reply.json["timer"]["notes"], "Standup");
    assert_eq!(reply.json["timer"]["billable"], true);
}
