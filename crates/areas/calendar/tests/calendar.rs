use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(vec![twb_calendar::area(), twb_settings::area()]).await
}

struct World {
    client: i64,
    project: i64,
    other_project: i64,
    task: i64,
    bob_task: i64,
    holiday: i64,
    leave_type: i64,
}

async fn seed(app: &TestApp, bob_id: i64, ann_id: i64) -> World {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, billable, created_at, updated_at)
             VALUES ('Alpha', 'active', 1, ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, billable, status, created_at, updated_at)
             VALUES ('Alpha work', ?1, 1, 'active', ?2, ?2)",
            params![client, now],
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, billable, status, created_at, updated_at)
             VALUES ('Beta work', ?1, 1, 'active', ?2, ?2)",
            params![client, now],
        )?;
        let other_project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, description, status, priority, due_date, created_by, created_at, updated_at)
             VALUES (?1, 'Design', 'The plan', 'in_progress', 'high', '2026-03-05', ?2, ?3, ?3)",
            params![project, ann_id, now],
        )?;
        let task = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
            params![task, ann_id, now],
        )?;
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, priority, due_date, created_by, created_at, updated_at)
             VALUES (?1, 'Bob task', 'todo', 'medium', '2026-03-05', ?2, ?3, ?3)",
            params![project, bob_id, now],
        )?;
        let bob_task = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
            params![bob_task, bob_id, now],
        )?;
        tx.execute(
            "INSERT INTO company_holidays (name, start_date, end_date, enabled, created_at, updated_at)
             VALUES ('Founders Day', '2026-03-03', '2026-03-04', 1, ?1, ?1)",
            [now],
        )?;
        let holiday = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO leave_types (name, code, created_at, updated_at)
             VALUES ('Annual leave', 'annual', ?1, ?1)",
            [now],
        )?;
        let leave_type = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-06', '2026-03-06', 'approved', ?3, ?3)",
            params![ann_id, leave_type, now],
        )?;
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-07', '2026-03-07', 'submitted', ?3, ?3)",
            params![ann_id, leave_type, now],
        )?;
        Ok(World {
            client,
            project,
            other_project,
            task,
            bob_task,
            holiday,
            leave_type,
        })
    })
    .await
}

async fn add_entry(
    app: &TestApp,
    user_id: i64,
    project_id: i64,
    task_id: Option<i64>,
    start: &'static str,
    end: Option<&'static str>,
    notes: Option<&'static str>,
) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        let seconds = end.map(|e| {
            twb_core::Instant::parse(e)
                .unwrap()
                .seconds_since(twb_core::Instant::parse(start).unwrap())
        });
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                 duration_seconds, notes, tags, source, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'meet', 'manual', 1, ?9, ?9)",
            params![
                user_id,
                project_id,
                task_id,
                &start[..10],
                start,
                end,
                seconds,
                notes,
                now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn session_event(who: &Client, title: &str) -> i64 {
    let reply = who
        .post(
            "/api/calendar/events",
            json!({
                "title": title,
                "start": "2026-03-04T11:00:00",
                "end": "2026-03-04T12:00:00",
                "description": "Talk about the plan",
                "location": "Room 2",
                "eventType": "meeting",
                "color": "#ff8800",
                "reminderMinutes": 15,
                "isPrivate": true,
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["event"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn event_v1_api_creates_lists_changes_and_deletes() {
    let app = app().await;
    let ann = app.member().await;
    let reply = ann
        .post(
            "/api/v1/calendar/events",
            json!({
                "title": "Kickoff",
                "description": "Start of the job",
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:30:00Z",
                "all_day": false,
                "location": "Harbour office",
                "event_type": "meeting",
                "reminder_minutes": 30,
                "color": "#2563eb",
                "is_private": true,
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let event = &reply.json["event"];
    let id = event["id"].as_i64().unwrap();
    assert_eq!(reply.json["message"], "Event created successfully");
    assert_eq!(event["title"], "Kickoff");
    assert_eq!(event["start"], "2026-03-04T09:00:00Z");
    assert_eq!(event["end"], "2026-03-04T10:30:00Z");
    assert_eq!(event["allDay"], false);
    assert_eq!(event["eventType"], "meeting");
    assert_eq!(event["reminderMinutes"], 30);
    assert_eq!(event["isPrivate"], true);
    assert_eq!(event["location"], "Harbour office");
    assert_eq!(event["parentEventId"], Value::Null);

    let list = ann
        .get("/api/v1/calendar/events?start=2026-03-04T00:00:00Z&end=2026-03-04T23:59:59Z")
        .await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["events"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["events"][0]["id"], id);
    let empty = ann
        .get("/api/v1/calendar/events?start=2026-03-05T00:00:00Z&end=2026-03-05T23:59:59Z")
        .await;
    assert_eq!(empty.json["events"].as_array().unwrap().len(), 0);

    let seen = ann.get(&format!("/api/v1/calendar/events/{id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["event"]["title"], "Kickoff");

    let changed = ann
        .put(
            &format!("/api/v1/calendar/events/{id}"),
            json!({"title": "Kickoff 2", "description": null, "reminder_minutes": null}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["message"], "Event updated successfully");
    assert_eq!(changed.json["event"]["title"], "Kickoff 2");
    assert_eq!(changed.json["event"]["description"], Value::Null);
    assert_eq!(changed.json["event"]["reminderMinutes"], Value::Null);
    assert_eq!(changed.json["event"]["isPrivate"], true);

    let patched = ann
        .patch(
            &format!("/api/v1/calendar/events/{id}"),
            json!({"location": "Room 4"}),
        )
        .await;
    assert_eq!(patched.json["event"]["location"], "Room 4");

    let deleted = ann.delete(&format!("/api/v1/calendar/events/{id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["message"], "Event deleted successfully");
    assert_eq!(
        ann.get(&format!("/api/v1/calendar/events/{id}"))
            .await
            .status,
        404
    );

    let names: Vec<String> = app
        .events()
        .await
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "calendar.event.created",
            "calendar.event.updated",
            "calendar.event.updated",
            "calendar.event.deleted"
        ]
    );
    let user = ann.user_id;
    let actions: Vec<String> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT action FROM audit_logs WHERE entity_type = 'calendar_event' AND user_id = ?1 ORDER BY id",
            )?;
            let rows = q
                .query_map([user], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            Ok(rows)
        })
        .await;
    assert_eq!(actions, ["created", "updated", "updated", "deleted"]);
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = app().await;
    let ann = app.member().await;
    let reply = ann.post("/api/v1/calendar/events", json!({})).await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["code"], "validation_error");
    assert!(
        reply.json["error"]
            .as_str()
            .unwrap()
            .contains("Missing required fields")
    );
    let reply = ann
        .post(
            "/api/v1/calendar/events",
            json!({"title": "Backwards", "start_time": "2026-03-04T10:00:00Z", "end_time": "2026-03-04T09:00:00Z"}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "Invalid start/end time");
    let reply = ann
        .post(
            "/api/v1/calendar/events",
            json!({"title": "Bad time", "start_time": "soon", "end_time": "2026-03-04T09:00:00Z"}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.status, 400);
    assert_eq!(ann.get("/api/v1/calendar/events/x").await.status, 404);

    let reply = ann
        .post(
            "/api/calendar/events",
            json!({"title": "No end", "start": "2026-03-04T09:00:00"}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "Missing required field: end");
    let reply = ann
        .post(
            "/api/calendar/events",
            json!({"title": "Bad time", "start": "tomorrow", "end": "2026-03-04T09:00:00"}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);

    let id = session_event(&ann, "Move me").await;
    let reply = ann
        .post(
            &format!("/api/calendar/events/{id}/move"),
            json!({"start": "2026-03-04T11:00:00"}),
        )
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["error"], "Start and end times are required");

    assert_eq!(ann.get("/api/calendar/data").await.status, 400);
    let bad = ann.get("/api/calendar/data?start=now&end=later").await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert_eq!(bad.json["error"], "Invalid date format");
    assert_eq!(
        ann.get("/api/calendar/events?start=2026-03-04T00:00:00Z")
            .await
            .status,
        400
    );
    assert_eq!(ann.get("/api/calendar/export?format=pdf").await.status, 400);
    let bad_format = ann
        .get("/api/calendar/export?start=2026-03-04T00:00:00Z&end=2026-03-04T23:59:59Z&format=pdf")
        .await;
    assert_eq!(bad_format.status, 400, "{}", bad_format.json);
}

#[tokio::test]
async fn the_calendar_data_shows_events_tasks_entries_holidays_and_time_off() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let w = seed(&app, bob.user_id, ann.user_id).await;
    session_event(&ann, "Design review").await;
    let finished = add_entry(
        &app,
        ann.user_id,
        w.project,
        Some(w.task),
        "2026-03-04T09:00:00Z",
        Some("2026-03-04T10:30:00Z"),
        Some("design work"),
    )
    .await;
    let running = add_entry(
        &app,
        ann.user_id,
        w.other_project,
        None,
        "2026-03-04T09:45:00Z",
        None,
        None,
    )
    .await;
    add_entry(
        &app,
        ann.user_id,
        w.project,
        None,
        "2026-03-04T13:00:00Z",
        Some("2026-03-04T14:00:00Z"),
        Some("afternoon"),
    )
    .await;
    add_entry(
        &app,
        bob.user_id,
        w.project,
        Some(w.bob_task),
        "2026-03-04T09:00:00Z",
        Some("2026-03-04T10:00:00Z"),
        Some("bob work"),
    )
    .await;
    let _ = (w.client, w.bob_task, w.leave_type);

    let reply = ann
        .get("/api/calendar/data?start=2026-03-02T00:00:00Z&end=2026-03-08T23:59:59Z")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let body = &reply.json;
    assert_eq!(body["events"].as_array().unwrap().len(), 1);
    assert_eq!(body["events"][0]["title"], "Design review");
    assert_eq!(body["events"][0]["start"], "2026-03-04T11:00:00Z");
    assert_eq!(body["events"][0]["location"], "Room 2");
    assert_eq!(body["events"][0]["reminderMinutes"], 15);

    // One task with its due date; the task of the other person is not here.
    let tasks = body["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["id"], w.task);
    assert_eq!(tasks[0]["title"], "Design");
    assert_eq!(tasks[0]["dueDate"], "2026-03-05");
    assert_eq!(tasks[0]["type"], "task");
    assert_eq!(tasks[0]["color"], "#b45309");

    // Three time entries: two finished and the running timer; not the entry of the other person.
    let entries = body["time_entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    let mine = entries
        .iter()
        .find(|e| e["id"].as_i64() == Some(finished))
        .unwrap();
    assert_eq!(mine["title"], "Time: Alpha work");
    assert_eq!(mine["type"], "time_entry");
    assert_eq!(mine["durationHours"], json!(1.5));
    assert_eq!(mine["durationSeconds"], 5400);
    assert_eq!(mine["projectName"], "Alpha work");
    assert_eq!(mine["taskName"], "Design");
    assert_eq!(mine["color"], "#047857");
    let live = entries
        .iter()
        .find(|e| e["id"].as_i64() == Some(running))
        .unwrap();
    assert_eq!(live["isRunning"], true);
    assert_eq!(live["color"], "#0e7490");
    assert_eq!(live["end"], "2026-03-04T10:00:00Z");

    // The holiday is shown for each day; the time off for the person, one item a day.
    let holidays = body["holidays"].as_array().unwrap();
    assert_eq!(holidays.len(), 2);
    assert_eq!(
        holidays[0]["id"],
        format!("holiday_{}_2026-03-03", w.holiday)
    );
    assert_eq!(holidays[0]["title"], "Founders Day");
    assert_eq!(holidays[0]["type"], "holiday");
    assert_eq!(holidays[0]["color"], "#9333ea");
    let off = body["time_off"].as_array().unwrap();
    assert_eq!(off.len(), 2);
    assert_eq!(off[0]["title"], "Annual leave");
    assert_eq!(off[0]["color"], "#ec4899");
    assert_eq!(off[1]["title"], "Annual leave (submitted)");
    assert_eq!(off[1]["status"], "submitted");
    assert_eq!(off[1]["color"], "#f472b6");

    assert_eq!(body["typeColors"]["event"], "#2563eb");
    assert_eq!(body["typeColors"]["task"], "#b45309");
    assert_eq!(body["typeColors"]["time_entry"], "#047857");
    assert_eq!(body["typeColors"]["time_entry_running"], "#0e7490");
    assert_eq!(body["typeColors"]["holiday"], "#9333ea");
    assert_eq!(body["typeColors"]["time_off"], "#ec4899");
    assert_eq!(body["snapMinutes"], 15);

    // The old timer calendar door: items in the FullCalendar shape, with a summary.
    let items = ann
        .get("/api/calendar/events?start=2026-03-02T00:00:00Z&end=2026-03-08T23:59:59Z")
        .await;
    assert_eq!(items.status, 200, "{}", items.json);
    assert_eq!(
        items.json["summary"],
        json!({"calendar_events": 1, "tasks": 1, "time_entries": 3})
    );
    let all = items.json["events"].as_array().unwrap();
    let event_item = all
        .iter()
        .find(|e| e["extendedProps"]["item_type"] == "event")
        .unwrap();
    assert_eq!(event_item["editable"], false);
    assert_eq!(event_item["backgroundColor"], "#ff8800");
    let task_item = all
        .iter()
        .find(|e| e["extendedProps"]["item_type"] == "task")
        .unwrap();
    assert_eq!(task_item["allDay"], true);
    let entry_item = all
        .iter()
        .find(|e| {
            e["id"].as_i64() == Some(finished) && e["extendedProps"]["item_type"] == "time_entry"
        })
        .unwrap();
    assert_eq!(entry_item["editable"], true);
    assert_eq!(entry_item["extendedProps"]["item_type"], "time_entry");
    assert_eq!(entry_item["extendedProps"]["project_id"], w.project);
    assert_eq!(entry_item["extendedProps"]["billable"], true);
    let backgrounds = all.iter().filter(|e| e["display"] == "background").count();
    assert_eq!(backgrounds, 4);

    let filtered = ann
        .get(&format!(
            "/api/calendar/events?start=2026-03-02T00:00:00Z&end=2026-03-08T23:59:59Z&project_id={}&tags=DESIGN&include_holidays=false",
            w.project
        ))
        .await;
    assert_eq!(filtered.json["summary"]["time_entries"], 1);
    assert_eq!(
        filtered
            .json["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["display"] == "background" && e["extendedProps"]["item_type"] == "holiday")
            .count(),
        0
    );
}

#[tokio::test]
async fn snap_minutes_follows_the_rounding_of_the_person() {
    let app = app().await;
    let ann = app.member().await;
    let user = ann.user_id;
    let options = ann.get("/api/v1/calendar/options").await;
    assert_eq!(options.status, 200, "{}", options.json);
    assert_eq!(options.json["snapMinutes"], 15);
    assert_eq!(options.json["defaultView"], "");

    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET time_rounding_minutes = 30 WHERE id = ?1",
            [user],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        ann.get("/api/v1/calendar/options").await.json["snapMinutes"],
        30
    );
    // The office policy holds when it is enforced.
    app.write(|tx| {
        tx.set_setting("rounding_enforce_global", "true")?;
        tx.set_setting("rounding_minutes", "10")
    })
    .await;
    assert_eq!(
        ann.get("/api/v1/calendar/options").await.json["snapMinutes"],
        10
    );
    // Rounding off: the readable 15 minute grid.
    app.write(move |tx| {
        tx.set_setting("rounding_enforce_global", "false")?;
        tx.execute(
            "UPDATE users SET time_rounding_enabled = 0, time_rounding_minutes = 30 WHERE id = ?1",
            [user],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        ann.get("/api/v1/calendar/options").await.json["snapMinutes"],
        15
    );
}

#[tokio::test]
async fn session_events_create_move_resize_update_and_delete() {
    let app = app().await;
    let ann = app.member().await;
    let reply = ann
        .post(
            "/api/calendar/events",
            json!({
                "title": "Planning",
                "start": "2026-03-04T09:00:00",
                "end": "2026-03-04T10:00:00",
                "allDay": false,
                "eventType": "appointment",
                "isRecurring": true,
                "recurrenceRule": "FREQ=WEEKLY;BYDAY=WE",
                "recurrenceEndDate": "2026-04-01T00:00:00",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let event = reply.json["event"].clone();
    let id = event["id"].as_i64().unwrap();
    assert_eq!(event["start"], "2026-03-04T09:00:00Z");
    assert_eq!(event["isRecurring"], true);
    assert_eq!(event["recurrenceRule"], "FREQ=WEEKLY;BYDAY=WE");
    assert_eq!(event["recurrenceEndDate"], "2026-04-01T00:00:00Z");

    let seen = ann.get(&format!("/api/calendar/events/{id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["title"], "Planning");

    let moved = ann
        .post(
            &format!("/api/calendar/events/{id}/move"),
            json!({"start": "2026-03-04T14:00:00Z", "end": "2026-03-04T15:00:00Z"}),
        )
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    assert_eq!(moved.json["message"], "Event moved successfully");
    assert_eq!(moved.json["event"]["start"], "2026-03-04T14:00:00Z");
    assert_eq!(moved.json["event"]["end"], "2026-03-04T15:00:00Z");

    let resized = ann
        .post(
            &format!("/api/calendar/events/{id}/resize"),
            json!({"end": "2026-03-04T16:30:00Z"}),
        )
        .await;
    assert_eq!(resized.status, 200, "{}", resized.json);
    assert_eq!(resized.json["message"], "Event resized successfully");
    assert_eq!(resized.json["event"]["start"], "2026-03-04T14:00:00Z");
    assert_eq!(resized.json["event"]["end"], "2026-03-04T16:30:00Z");

    let changed = ann
        .put(
            &format!("/api/calendar/events/{id}"),
            json!({"description": "New text", "location": null, "isPrivate": true}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["message"], "Event updated successfully");
    assert_eq!(changed.json["event"]["description"], "New text");
    assert_eq!(changed.json["event"]["isPrivate"], true);

    let deleted = ann
        .post(&format!("/api/calendar/events/{id}"), json!({}))
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["message"], "Event deleted successfully");
    assert_eq!(
        ann.get(&format!("/api/calendar/events/{id}")).await.status,
        404
    );
}

#[tokio::test]
async fn export_writes_csv_and_ical() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let w = seed(&app, bob.user_id, ann.user_id).await;
    add_entry(
        &app,
        ann.user_id,
        w.project,
        Some(w.task),
        "2026-03-04T09:00:00Z",
        Some("2026-03-04T10:30:00Z"),
        Some("plan, \"final\""),
    )
    .await;
    add_entry(
        &app,
        ann.user_id,
        w.other_project,
        None,
        "2026-03-04T13:00:00Z",
        Some("2026-03-04T14:00:00Z"),
        Some("beta"),
    )
    .await;
    add_entry(
        &app,
        bob.user_id,
        w.project,
        None,
        "2026-03-04T09:00:00Z",
        Some("2026-03-04T10:00:00Z"),
        Some("bob"),
    )
    .await;
    let _ = w.bob_task;

    let range = "start=2026-03-04T00:00:00Z&end=2026-03-04T23:59:59Z";
    let csv = ann
        .get(&format!(
            "/api/calendar/export?{range}&format=csv&project_id={}",
            w.project
        ))
        .await;
    assert_eq!(csv.status, 200);
    assert_eq!(
        csv.headers
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("text/csv")
    );
    let disposition = csv
        .headers
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        disposition.contains("calendar_export_20260304_to_20260304.csv"),
        "{disposition}"
    );
    let text = csv.text();
    assert!(text.starts_with(
        "Date,Start Time,End Time,Project,Task,Duration (hours),Notes,Tags,Billable\r\n"
    ));
    assert!(
        text.contains(
            "2026-03-04,09:00,10:30,Alpha work,Design,1.50,\"plan, \"\"final\"\"\",meet,Yes"
        ),
        "{text}"
    );
    assert!(!text.contains("Beta work"), "{text}");
    assert!(!text.contains("bob"), "{text}");

    let all = ann
        .get(&format!("/api/calendar/export?{range}&format=csv"))
        .await;
    assert!(all.text().contains("Beta work"));

    let ical = ann
        .get(&format!("/api/calendar/export?{range}&format=ical"))
        .await;
    assert_eq!(ical.status, 200);
    assert_eq!(
        ical.headers
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("text/calendar")
    );
    let body = ical.text();
    assert!(body.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0"), "{body}");
    assert!(body.contains("BEGIN:VEVENT"));
    assert!(body.contains("DTSTART:20260304T090000"));
    assert!(body.contains("DTEND:20260304T103000"));
    assert!(body.contains("SUMMARY:Alpha work - Design"));
    assert!(body.contains("DESCRIPTION:Notes: plan, \"final\" | Tags: meet | Billable: Yes"));
    assert!(body.contains("END:VCALENDAR"));
}

#[tokio::test]
async fn today_summary_counts_the_local_day_of_the_person() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let w = seed(&app, bob.user_id, ann.user_id).await;
    add_entry(
        &app,
        ann.user_id,
        w.project,
        None,
        "2026-03-04T09:00:00Z",
        Some("2026-03-04T10:30:00Z"),
        None,
    )
    .await;
    add_entry(
        &app,
        ann.user_id,
        w.other_project,
        None,
        "2026-03-04T09:30:00Z",
        Some("2026-03-04T10:00:00Z"),
        None,
    )
    .await;
    add_entry(
        &app,
        ann.user_id,
        w.project,
        None,
        "2026-03-03T09:00:00Z",
        Some("2026-03-03T10:00:00Z"),
        None,
    )
    .await;
    // A running timer and the entry of another person are not counted.
    add_entry(
        &app,
        ann.user_id,
        w.project,
        None,
        "2026-03-04T10:30:00Z",
        None,
        None,
    )
    .await;
    add_entry(
        &app,
        bob.user_id,
        w.project,
        None,
        "2026-03-04T09:00:00Z",
        Some("2026-03-04T11:00:00Z"),
        None,
    )
    .await;
    let summary = ann.get("/api/summary/today").await;
    assert_eq!(summary.status, 200, "{}", summary.json);
    assert_eq!(summary.json, json!({"hours": 2, "projects": 2}));

    // In Rome the local day starts at 23:00 UTC the day before.
    let ann_id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET timezone = 'Europe/Rome' WHERE id = ?1",
            [ann_id],
        )?;
        Ok(())
    })
    .await;
    add_entry(
        &app,
        ann.user_id,
        w.project,
        None,
        "2026-03-03T23:30:00Z",
        Some("2026-03-04T00:30:00Z"),
        None,
    )
    .await;
    let summary = ann.get("/api/summary/today").await;
    assert_eq!(summary.json, json!({"hours": 3, "projects": 2}));
}

#[tokio::test]
async fn nobody_sees_or_changes_the_event_of_another_person() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let reply = ann
        .post(
            "/api/v1/calendar/events",
            json!({
                "title": "Private",
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z",
            }),
        )
        .await;
    let id = reply.json["event"]["id"].as_i64().unwrap();
    for path in [
        format!("/api/v1/calendar/events/{id}"),
        format!("/api/calendar/events/{id}"),
    ] {
        assert_eq!(bob.get(&path).await.status, 404, "{path}");
    }
    assert_eq!(
        bob.put(
            &format!("/api/v1/calendar/events/{id}"),
            json!({"title": "Mine"})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        bob.put(
            &format!("/api/calendar/events/{id}"),
            json!({"title": "Mine"})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        bob.post(
            &format!("/api/calendar/events/{id}/move"),
            json!({"start": "2026-03-04T11:00:00Z", "end": "2026-03-04T12:00:00Z"})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        bob.delete(&format!("/api/v1/calendar/events/{id}"))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.get("/api/v1/calendar/events").await.json["events"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let data = bob
        .get("/api/calendar/data?start=2026-03-04T00:00:00Z&end=2026-03-04T23:59:59Z")
        .await;
    assert_eq!(data.json["events"].as_array().unwrap().len(), 0);

    // An admin may look at and change the event of another person.
    let boss = app.admin().await;
    assert_eq!(
        boss.get(&format!("/api/v1/calendar/events/{id}"))
            .await
            .status,
        200
    );
    assert_eq!(
        boss.put(
            &format!("/api/v1/calendar/events/{id}"),
            json!({"title": "Changed by admin"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        boss.delete(&format!("/api/v1/calendar/events/{id}"))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn the_doors_are_closed_without_sign_in_key_scope_or_module() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(
        app.anonymous().get("/api/v1/calendar/events").await.status,
        401
    );
    assert_eq!(app.anonymous().get("/api/calendar/data").await.status, 401);
    assert_eq!(
        app.anonymous().get("/api/calendar/events").await.status,
        401
    );

    let reader = app.api_key(&ann, &["read:calendar"]).await;
    assert_eq!(reader.get("/api/v1/calendar/events").await.status, 200);
    let created = reader
        .post(
            "/api/v1/calendar/events",
            json!({
                "title": "With a key",
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z",
            }),
        )
        .await;
    assert_eq!(created.status, 403, "{}", created.json);
    // The session door does not take an API key.
    assert_eq!(
        reader
            .get("/api/calendar/data?start=2026-03-04T00:00:00Z&end=2026-03-04T23:59:59Z")
            .await
            .status,
        403
    );

    let writer = app.api_key(&ann, &["write:calendar"]).await;
    let created = writer
        .post(
            "/api/v1/calendar/events",
            json!({
                "title": "With a key",
                "start_time": "2026-03-04T09:00:00Z",
                "end_time": "2026-03-04T10:00:00Z",
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert_eq!(writer.get("/api/v1/calendar/events").await.status, 403);

    let other = app.api_key(&ann, &["read:projects"]).await;
    assert_eq!(other.get("/api/v1/calendar/events").await.status, 403);

    assert_eq!(
        ann.clone()
            .without_header("x-twb")
            .post(
                "/api/calendar/events",
                json!({"title": "x", "start": "2026-03-04T09:00:00", "end": "2026-03-04T10:00:00"})
            )
            .await
            .status,
        403
    );

    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["calendar"]"#))
        .await;
    let off = ann.get("/api/v1/calendar/events").await;
    assert_eq!(
        (off.status, off.json["code"].as_str()),
        (403, Some("module_disabled"))
    );
    let off = ann
        .get("/api/calendar/data?start=2026-03-04T00:00:00Z&end=2026-03-04T23:59:59Z")
        .await;
    assert_eq!(off.status, 403);
}

#[tokio::test]
async fn each_person_keeps_the_own_calendar_settings() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let page = "/api/v1/settings/calendar";
    assert_eq!(
        ann.get(page).await.json,
        json!({
            "calendar_color_events": "",
            "calendar_color_tasks": "",
            "calendar_color_time_entries": "",
            "calendar_default_view": "",
        })
    );
    let saved = ann
        .put(
            page,
            json!({
                "calendar_color_events": "#112233",
                "calendar_color_tasks": "#445566",
                "calendar_color_time_entries": "#778899",
                "calendar_default_view": "week",
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["calendar_default_view"], "week");

    let options = ann.get("/api/v1/calendar/options").await;
    assert_eq!(options.json["typeColors"]["event"], "#112233");
    assert_eq!(options.json["typeColors"]["task"], "#445566");
    assert_eq!(options.json["typeColors"]["time_entry"], "#778899");
    assert_eq!(options.json["defaultView"], "week");
    let data = ann
        .get("/api/calendar/data?start=2026-03-04T00:00:00Z&end=2026-03-04T23:59:59Z")
        .await;
    assert_eq!(data.json["typeColors"]["event"], "#112233");

    // The other person keeps the defaults.
    assert_eq!(
        bob.get("/api/v1/calendar/options").await.json["typeColors"]["event"],
        "#2563eb"
    );
    assert_eq!(bob.get(page).await.json["calendar_color_events"], "");

    let bad = ann
        .put(page, json!({"calendar_default_view": "year"}))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(bad.json["fields"]["calendar_default_view"].is_string());

    // The menu switch of the calendar is a setting of the person too.
    let me = ann.get("/api/v1/me").await;
    assert_eq!(me.json["settings"]["ui_show_calendar"], true);
    let page_before = ann.get(page).await.json;
    assert!(page_before.get("ui_show_calendar").is_none());
}

#[tokio::test]
async fn a_child_event_goes_when_its_parent_goes() {
    let app = app().await;
    let ann = app.member().await;
    let parent = session_event(&ann, "Parent").await;
    let owner = ann.user_id;
    let child: i64 = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO calendar_events (user_id, title, start_time, end_time, parent_event_id, created_at, updated_at)
                 VALUES (?1, 'Child', '2026-03-11T11:00:00Z', '2026-03-11T12:00:00Z', ?2, ?3, ?3)",
                params![owner, parent, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let parent_id = parent;
    let reply = ann
        .delete(&format!("/api/v1/calendar/events/{parent_id}"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let left: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM calendar_events WHERE id = ?1",
                [child],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, 0);
}

#[tokio::test]
async fn the_calendar_lists_the_recurring_blocks_of_the_person() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let w = seed(&app, bob.user_id, ann.user_id).await;
    let owner = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO recurring_blocks (user_id, project_id, task_id, name, recurrence, weekdays,
                 start_time_local, end_time_local, is_active, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'Morning design', 'weekly', 'mon,wed', '09:00', '11:00', 1, 1, ?4, ?4)",
            params![owner, w.project, w.task, now],
        )?;
        Ok(())
    })
    .await;
    let reply = ann.get("/api/v1/calendar/recurring-blocks").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let blocks = reply.json["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["name"], "Morning design");
    assert_eq!(blocks[0]["project_name"], "Alpha work");
    assert_eq!(blocks[0]["task_name"], "Design");
    assert_eq!(blocks[0]["start_time_local"], "09:00");
    assert_eq!(blocks[0]["weekdays"], "mon,wed");
    assert_eq!(blocks[0]["is_active"], true);
    assert_eq!(
        bob.get("/api/v1/calendar/recurring-blocks").await.json["blocks"],
        json!([])
    );
    let _ = w.client;
}
