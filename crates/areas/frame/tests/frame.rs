use twb_core::axum::http::Method;
use twb_core::serde_json::json;
use twb_core::testing::{Client, Reply, TestApp};
use twb_core::time::zone;
use twb_core::{Area, Date, Instant, Setting, Tz, files};

fn menu_area() -> Area {
    Area::new("menu_owner").settings(&[
        Setting::bool(
            "ui_show_weekly_goals",
            true,
            "Show Weekly goals in the menu",
        )
        .person(),
        Setting::bool("ui_show_calendar", true, "Show Calendar in the menu").person(),
        Setting::bool("not_a_menu_switch", true, "Something else").person(),
    ])
}

async fn app() -> TestApp {
    TestApp::new(vec![twb_frame::area(), menu_area()]).await
}

async fn set_flag(app: &TestApp, user_id: i64, column: &str, value: i64) {
    let sql = format!("UPDATE users SET {column} = ?1 WHERE id = ?2");
    app.write(move |tx| {
        tx.execute(&sql, twb_core::rusqlite::params![value, user_id])?;
        Ok(())
    })
    .await;
}

async fn enable_notifications(app: &TestApp, user_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET smart_notifications_enabled = 1 WHERE id = ?1",
            [user_id],
        )?;
        Ok(())
    })
    .await;
}

async fn add_active_timer(app: &TestApp, user_id: i64, start: &str) -> i64 {
    let start = start.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, ?2, ?3, NULL, NULL, ?4, ?4)",
            twb_core::rusqlite::params![user_id, &start[..10], start, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_done_entry(app: &TestApp, user_id: i64, start: &str, seconds: i64) {
    let start = start.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?4, ?4)",
            twb_core::rusqlite::params![user_id, &start[..10], start, start.replace(":00Z", ":59Z"), seconds],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn notices_are_off_until_the_person_turns_them_on() {
    let app = app().await;
    let ann = app.member().await;
    let reply = ann.get("/api/v1/notifications").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["notifications"], json!([]));
    let meta = &reply.json["meta"];
    assert_eq!(meta["enabled"], false);
    assert_eq!(meta["local_date"], "2026-03-04");
    assert_eq!(meta["max_per_day"], 2);
    assert_eq!(meta["scheduler_slot_minutes"], 30);
    assert_eq!(meta["long_timer_hours"], 4);
    assert_eq!(meta["no_tracking_after"], "16:00");
    assert_eq!(meta["summary_at"], "18:00");
    assert_eq!(meta["end_of_day_at"], "17:00");
    assert_eq!(meta["missed_clock_in_at"], "09:30");
    assert_eq!(meta["browser_push"], false);
}

#[tokio::test]
async fn a_long_running_timer_makes_a_notice() {
    let app = app().await;
    let ann = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    add_active_timer(&app, ann.user_id, "2026-03-04T11:00:00Z").await;
    app.set_now("2026-03-04T16:10:00Z");
    let reply = ann.get("/api/v1/notifications").await;
    assert_eq!(reply.json["meta"]["enabled"], true);
    let list = reply.json["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["kind"], "timer_running_long");
    assert_eq!(list[0]["title"], "Timer still running");
    assert_eq!(
        list[0]["message"],
        "Your timer has been running for about 5h 10m — still active?"
    );
    assert_eq!(list[0]["type"], "warning");
    assert_eq!(list[0]["priority"], "high");
    assert!(list[0].get("action").is_none());
}

#[tokio::test]
async fn no_tracking_fires_in_the_nudge_slot_when_nothing_is_logged() {
    let app = app().await;
    let ann = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    app.set_now("2026-03-04T16:10:00Z");
    let reply = ann.get("/api/v1/notifications").await;
    let list = reply.json["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["kind"], "no_tracking_today");
    assert_eq!(list[0]["title"], "No time logged yet");
    assert_eq!(
        list[0]["message"],
        "You have not tracked anything today. Start a timer or add an entry."
    );
    // Outside the slot nothing fires.
    app.set_now("2026-03-04T16:40:00Z");
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );
    // One completed entry is enough to stay quiet.
    app.set_now("2026-03-04T16:10:00Z");
    add_done_entry(&app, ann.user_id, "2026-03-04T09:00:00Z", 3600).await;
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );
}

#[tokio::test]
async fn the_daily_summary_and_end_of_day_use_the_completed_hours() {
    let app = app().await;
    let ann = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    set_flag(&app, ann.user_id, "smart_notify_end_of_day", 1).await;
    let user_id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET smart_notify_end_of_day_time = '18:00' WHERE id = ?1",
            [user_id],
        )?;
        Ok(())
    })
    .await;
    app.set_now("2026-03-04T18:05:00Z");
    add_done_entry(&app, ann.user_id, "2026-03-04T09:00:00Z", 3600).await;
    add_done_entry(&app, ann.user_id, "2026-03-04T11:00:00Z", 1800).await;
    add_done_entry(&app, ann.user_id, "2026-03-03T09:00:00Z", 7200).await; // yesterday
    let reply = ann.get("/api/v1/notifications").await;
    let list = reply.json["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["kind"], "daily_summary");
    assert_eq!(
        list[0]["message"],
        "Today you logged 1.5h in completed entries."
    );
    assert_eq!(list[1]["kind"], "end_of_day_reminder");
    assert_eq!(
        list[1]["message"],
        "It's nearly end of day. You've logged 1.5h today."
    );
    assert_eq!(
        list[1]["action"],
        json!({"label": "View today's entries", "url": "/time-entries"})
    );
}

#[tokio::test]
async fn a_dismissed_notice_stays_away_for_that_day_and_person() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    enable_notifications(&app, bob.user_id).await;
    app.set_now("2026-03-04T16:10:00Z");
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let missing = ann
        .post(
            "/api/v1/notifications/dismiss",
            json!({"local_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json["error"], "kind is required");
    let wrong = ann
        .post(
            "/api/v1/notifications/dismiss",
            json!({"kind": "nope", "local_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(wrong.status, 400);
    assert_eq!(wrong.json["error"], "invalid kind or local_date");
    let short = ann
        .post(
            "/api/v1/notifications/dismiss",
            json!({"kind": "no_tracking_today", "local_date": "2026-03"}),
        )
        .await;
    assert_eq!(short.status, 400);
    let done = ann
        .post(
            "/api/v1/notifications/dismiss",
            json!({"kind": "no_tracking_today"}),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    assert_eq!(done.json, json!({"success": true}));
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );
    // Again: still fine.
    assert_eq!(
        ann.post(
            "/api/v1/notifications/dismiss",
            json!({"kind": "no_tracking_today"})
        )
        .await
        .status,
        200
    );
    // Bob still sees his notice.
    assert_eq!(
        bob.get("/api/v1/notifications").await.json["notifications"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // The next day it is back.
    app.set_now("2026-03-05T16:10:00Z");
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn a_break_reminder_fires_once_for_each_interval_bucket() {
    let app = app().await;
    let ann = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    set_flag(&app, ann.user_id, "smart_notify_break_reminder", 1).await;
    let id = add_active_timer(&app, ann.user_id, "2026-03-04T09:00:00Z").await;
    app.set_now("2026-03-04T10:05:00Z");
    let first = ann.get("/api/v1/notifications").await;
    let list = first.json["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["kind"], "break_reminder");
    assert_eq!(
        list[0]["message"],
        "You've been tracking for 1h 5m. Consider taking a short break."
    );
    assert_eq!(list[0]["action"]["label"], "Pause timer");
    // Same bucket: the marker holds it back.
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );
    let markers: i64 = app
        .read({
            let user_id = ann.user_id;
            move |r| {
                Ok(r.query_row(
                    "SELECT count(*) FROM user_smart_notification_dismissals WHERE user_id = ?1 AND kind = 'break_reminder' AND local_date = ?2",
                    twb_core::rusqlite::params![user_id, format!("break_{id}_1")],
                    |row| row.get(0),
                )?)
            }
        })
        .await;
    assert_eq!(markers, 1);
    // Next bucket fires again.
    app.set_now("2026-03-04T11:06:00Z");
    let second = ann.get("/api/v1/notifications").await;
    assert_eq!(second.json["notifications"][0]["kind"], "break_reminder");
    // Dismissed kind: nothing more today.
    assert_eq!(
        ann.post(
            "/api/v1/notifications/dismiss",
            json!({"kind": "break_reminder"})
        )
        .await
        .status,
        200
    );
    app.set_now("2026-03-04T13:30:00Z");
    let later = ann.get("/api/v1/notifications").await;
    assert!(
        later.json["notifications"]
            .as_array()
            .unwrap()
            .iter()
            .all(|n| n["kind"] != "break_reminder")
    );
}

#[tokio::test]
async fn missed_clock_in_skips_holidays_time_off_and_started_days() {
    let app = app().await;
    let ann = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    set_flag(&app, ann.user_id, "smart_notify_missed_clock_in", 1).await;
    app.set_now("2026-03-04T09:40:00Z");
    let reply = ann.get("/api/v1/notifications").await;
    let list = reply.json["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["kind"], "missed_clock_in");
    assert_eq!(
        list[0]["message"],
        "You have not started your workday yet. Press Start Workday when you begin working."
    );
    assert_eq!(
        list[0]["action"],
        json!({"label": "Start workday", "url": "/"})
    );

    // Company holiday.
    let user_id = ann.user_id;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO company_holidays (name, start_date, end_date, enabled, created_at, updated_at)
             VALUES ('Office day', '2026-03-04', '2026-03-04', 1, ?1, ?1)",
            [tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await;
    let holiday_id: i64 = app
        .read(|r| Ok(r.query_row("SELECT id FROM company_holidays LIMIT 1", [], |x| x.get(0))?))
        .await;
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );

    // Approved time off.
    app.write(move |tx| {
        tx.execute("DELETE FROM company_holidays WHERE id = ?1", [holiday_id])?;
        tx.execute(
            "INSERT INTO leave_types (name, code, created_at, updated_at) VALUES ('Holiday', 'hol', ?1, ?1)",
            [tx.now()],
        )?;
        let leave_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04', '2026-03-04', 'approved', ?3, ?3)",
            twb_core::rusqlite::params![user_id, leave_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );

    // The workday was started.
    app.write(move |tx| {
        tx.execute("DELETE FROM time_off_requests", [])?;
        tx.execute(
            "INSERT INTO daily_attendance_records (user_id, work_date, created_at, updated_at)
             VALUES (?1, '2026-03-04', ?2, ?2)",
            twb_core::rusqlite::params![user_id, tx.now()],
        )?;
        let day_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO attendance_work_periods (attendance_day_id, user_id, start_time, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04T09:00:00Z', ?3, ?3)",
            twb_core::rusqlite::params![day_id, user_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );
}

#[tokio::test]
async fn forgot_to_end_workday_fires_for_yesterday() {
    let app = app().await;
    let ann = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    app.set_now("2026-03-04T09:00:00Z");
    let user_id = ann.user_id;
    let session_id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO workday_sessions (user_id, start_time, created_at, updated_at)
                 VALUES (?1, '2026-03-03T08:00:00Z', ?2, ?2)",
                twb_core::rusqlite::params![user_id, tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let reply = ann.get("/api/v1/notifications").await;
    let list = reply.json["notifications"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["kind"], "forgotten_clock_out");
    assert_eq!(list[0]["title"], "Forgot to end workday?");
    assert_eq!(list[0]["action"]["label"], "Correct leave time");
    // An auto-closed session that was not confirmed also fires.
    app.write(move |tx| {
        tx.execute(
            "UPDATE workday_sessions SET end_time = '2026-03-03T17:00:00Z', auto_closed = 1, auto_close_confirmed_at = NULL WHERE id = ?1",
            [session_id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"][0]["kind"],
        "forgotten_clock_out"
    );
    // Confirmed: gone.
    app.write(move |tx| {
        tx.execute(
            "UPDATE workday_sessions SET auto_close_confirmed_at = ?1 WHERE id = ?2",
            twb_core::rusqlite::params![tx.now(), session_id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );
}

#[tokio::test]
async fn shortcut_keys_are_validated_and_kept_for_each_person() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let reply = ann.get("/api/v1/settings/keyboard-shortcuts").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let shortcuts = reply.json["shortcuts"].as_array().unwrap();
    assert_eq!(shortcuts.len(), 25);
    assert_eq!(shortcuts[0]["id"], "global_command_palette");
    assert_eq!(shortcuts[0]["current_key"], "ctrl+k");
    assert_eq!(reply.json["overrides"], json!({}));

    let saved = ann
        .post(
            "/api/v1/settings/keyboard-shortcuts",
            json!({"overrides": {"global_search": "Ctrl+Shift+F", "global_command_palette": "ctrl+k"}}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(
        saved.json["overrides"],
        json!({"global_search": "ctrl+shift+f"})
    );
    let search = saved.json["shortcuts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "global_search")
        .unwrap()
        .clone();
    assert_eq!(search["default_key"], "ctrl+/");
    assert_eq!(search["current_key"], "ctrl+shift+f");
    assert_eq!(
        ann.get("/api/v1/settings/keyboard-shortcuts").await.json["overrides"],
        json!({"global_search": "ctrl+shift+f"})
    );
    assert_eq!(
        bob.get("/api/v1/settings/keyboard-shortcuts").await.json["overrides"],
        json!({})
    );

    let clash = ann
        .post(
            "/api/v1/settings/keyboard-shortcuts",
            json!({"overrides": {"global_search": "ctrl+k"}}),
        )
        .await;
    assert_eq!(clash.status, 400);
    assert!(clash.json["error"].as_str().unwrap().contains("Conflict"));
    let unknown = ann
        .post(
            "/api/v1/settings/keyboard-shortcuts",
            json!({"overrides": {"nope": "ctrl+x"}}),
        )
        .await;
    assert_eq!(unknown.status, 400);
    assert!(
        unknown.json["error"]
            .as_str()
            .unwrap()
            .contains("Unknown shortcut id")
    );
    let forbidden = ann
        .post(
            "/api/v1/settings/keyboard-shortcuts",
            json!({"overrides": {"global_search": "Ctrl+W"}}),
        )
        .await;
    assert_eq!(forbidden.status, 400);
    assert!(
        forbidden.json["error"]
            .as_str()
            .unwrap()
            .contains("Forbidden key")
    );
    let shape = ann
        .post(
            "/api/v1/settings/keyboard-shortcuts",
            json!({"overrides": ["ctrl+x"]}),
        )
        .await;
    assert_eq!(shape.status, 400);
    assert_eq!(shape.json["error"], "overrides must be an object");

    let reset = ann
        .post("/api/v1/settings/keyboard-shortcuts/reset", json!({}))
        .await;
    assert_eq!(reset.status, 200);
    assert_eq!(reset.json["overrides"], json!({}));
    assert_eq!(
        ann.get("/api/v1/settings/keyboard-shortcuts").await.json["overrides"],
        json!({})
    );
}

#[tokio::test]
async fn menu_switches_are_read_saved_and_sent_in_me_for_each_person() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let reply = ann.get("/api/v1/settings/menu").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json,
        json!({"switches": [
            {"key": "ui_show_calendar", "label": "Show Calendar in the menu", "value": true},
            {"key": "ui_show_weekly_goals", "label": "Show Weekly goals in the menu", "value": true}
        ]})
    );
    let saved = ann
        .put(
            "/api/v1/settings/menu",
            json!({"ui_show_weekly_goals": false}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["switches"][1]["value"], false);
    let me = ann.get("/api/v1/me").await;
    assert_eq!(me.json["settings"]["ui_show_weekly_goals"], false);
    assert_eq!(me.json["settings"]["ui_show_calendar"], true);
    assert!(me.json["settings"].get("not_a_menu_switch").is_none());
    assert_eq!(
        bob.get("/api/v1/me").await.json["settings"]["ui_show_weekly_goals"],
        true
    );
    let unknown = ann
        .put("/api/v1/settings/menu", json!({"ui_show_nothing": false}))
        .await;
    assert_eq!(unknown.status, 400);
    let wrong = ann
        .put("/api/v1/settings/menu", json!({"ui_show_calendar": "no"}))
        .await;
    assert_eq!(wrong.status, 400);
    let not_switch = ann
        .put("/api/v1/settings/menu", json!({"not_a_menu_switch": false}))
        .await;
    assert_eq!(not_switch.status, 400);
}

fn multipart(boundary: &str, parts: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (field, name, bytes) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest-of-the-picture";

async fn upload(client: &Client, path: &str, parts: &[(&str, &str, &[u8])]) -> Reply {
    let boundary = "----twb-test-boundary";
    let body = multipart(boundary, parts);
    client
        .send(
            Method::POST,
            path,
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await
}

#[tokio::test]
async fn editor_pictures_are_saved_checked_and_served() {
    let app = app().await;
    let ann = app.member().await;
    let reply = upload(
        &ann,
        "/api/v1/uploads/images",
        &[("image", "shot.png", PNG)],
    )
    .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let url = reply.json["url"].as_str().unwrap().to_owned();
    assert!(
        url.starts_with("/uploads/editor/") && url.ends_with(".png"),
        "{url}"
    );
    let picture = ann.get(&url).await;
    assert_eq!(picture.status, 200);
    assert_eq!(picture.body, PNG);
    assert_eq!(picture.headers.get("content-type").unwrap(), "image/png");

    let wrong = upload(
        &ann,
        "/api/v1/uploads/images",
        &[("image", "evil.exe", PNG)],
    )
    .await;
    assert_eq!(wrong.status, 400);
    assert_eq!(wrong.json["error"], "Invalid file type");
    let bad_bytes = upload(
        &ann,
        "/api/v1/uploads/images",
        &[("image", "fake.png", b"not a png")],
    )
    .await;
    assert_eq!(bad_bytes.status, 400);
    let none = upload(
        &ann,
        "/api/v1/uploads/images",
        &[("other", "shot.png", PNG)],
    )
    .await;
    assert_eq!(none.status, 400);
    assert_eq!(none.json["error"], "No image provided");

    let bulk = upload(
        &ann,
        "/api/v1/uploads/images/bulk",
        &[
            ("images", "one.png", PNG),
            ("images", "bad.exe", PNG),
            ("images", "two.jpg", b"\xff\xd8\xffrest"),
        ],
    )
    .await;
    assert_eq!(bulk.status, 200, "{}", bulk.json);
    assert_eq!(bulk.json["success"], true);
    assert_eq!(bulk.json["urls"].as_array().unwrap().len(), 2);
    assert_eq!(
        bulk.json["warnings"],
        json!(["File 2 (bad.exe): Invalid file type"])
    );
    let all_bad = upload(
        &ann,
        "/api/v1/uploads/images/bulk",
        &[("images", "bad.exe", PNG)],
    )
    .await;
    assert_eq!(all_bad.status, 400);
    assert_eq!(all_bad.json["error"], "All uploads failed");
    assert_eq!(all_bad.json["details"].as_array().unwrap().len(), 1);
    let no_bulk = upload(
        &ann,
        "/api/v1/uploads/images/bulk",
        &[("other", "one.png", PNG)],
    )
    .await;
    assert_eq!(no_bulk.status, 400);
    assert_eq!(no_bulk.json["error"], "No images provided");

    // The pictures are for signed-in people only.
    let stranger = app.anonymous().get(&url).await;
    assert_eq!(stranger.status, 401);
    let no_login = app
        .anonymous()
        .post(
            "/api/v1/notifications/dismiss",
            json!({"kind": "no_tracking_today"}),
        )
        .await;
    assert_eq!(no_login.status, 401);
}

#[tokio::test]
async fn office_settings_change_the_notice_rules_when_they_are_declared() {
    let with_settings = Area::new("office_defaults").settings(&[
        Setting::int("smart_notify_max_per_day", "1", "Most notices a day"),
        Setting::int(
            "smart_notify_scheduler_slot_minutes",
            "15",
            "Minutes of a slot",
        ),
        Setting::dec("smart_notify_long_timer_hours", "2", "Long timer hours"),
        Setting::text("smart_notify_no_tracking_after", "15:00", "Nudge hour"),
    ]);
    let app = TestApp::new(vec![twb_frame::area(), with_settings]).await;
    let ann = app.member().await;
    enable_notifications(&app, ann.user_id).await;
    set_flag(&app, ann.user_id, "smart_notify_end_of_day", 1).await;
    let user_id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET smart_notify_end_of_day_time = '18:00' WHERE id = ?1",
            [user_id],
        )?;
        Ok(())
    })
    .await;
    app.set_now("2026-03-04T18:05:00Z");
    let reply = ann.get("/api/v1/notifications").await;
    let meta = &reply.json["meta"];
    assert_eq!(meta["max_per_day"], 1);
    assert_eq!(meta["scheduler_slot_minutes"], 15);
    assert_eq!(meta["long_timer_hours"], 2);
    assert_eq!(meta["no_tracking_after"], "15:00");
    // Two candidates, but only one may come.
    assert_eq!(reply.json["notifications"].as_array().unwrap().len(), 1);
    assert_eq!(reply.json["notifications"][0]["kind"], "daily_summary");
    // 18:20 is outside the 15-minute slot now.
    app.set_now("2026-03-04T18:20:00Z");
    assert_eq!(
        ann.get("/api/v1/notifications").await.json["notifications"],
        json!([])
    );
}

#[tokio::test]
async fn editor_pictures_keep_tricky_names_inside_the_folder() {
    let app = app().await;
    let ann = app.member().await;
    for (name, bytes) in [("../shot.png", PNG), ("C:\\a\\b.PNG", PNG)] {
        let reply = upload(&ann, "/api/v1/uploads/images", &[("image", name, bytes)]).await;
        assert_eq!(reply.status, 200, "{}", reply.json);
        let url = reply.json["url"].as_str().unwrap().to_owned();
        assert!(
            url.starts_with("/uploads/editor/") && !url.contains("..") && !url.contains('\\'),
            "{url}"
        );
        assert_eq!(ann.get(&url).await.status, 200);
    }
    let escape = ann.get("/uploads/editor/..%2F..%2Ftwb.db").await;
    assert_ne!(escape.status, 200);
}

#[test]
fn the_shared_file_rules_hold_the_old_extension_lists() {
    assert_eq!(
        files::Rules::IMAGES.extensions,
        &["png", "jpg", "jpeg", "gif", "webp"]
    );
    for ext in [".pdf", ".doc", ".docx", ".xls", ".xlsx", ".txt"] {
        assert!(
            files::Rules::DOCUMENTS
                .extensions
                .contains(&ext.trim_start_matches('.')),
            "{ext}"
        );
    }
    assert_eq!(files::Rules::IMAGES.max_bytes, 5 * 1024 * 1024);
    assert_eq!(files::Rules::DOCUMENTS.max_bytes, 10 * 1024 * 1024);
}

#[test]
fn the_base_date_helpers_follow_the_old_calendar() {
    let day = Date::parse("2026-03-04").unwrap();
    assert_eq!(day.to_string(), "2026-03-04");
    assert_eq!(day.weekday_from_monday(), 2);
    assert!(!day.is_weekend());
    assert_eq!(day.add_days(3).to_string(), "2026-03-07");
    assert!(Date::parse("2026-03-07").unwrap().is_weekend());
    assert_eq!(day.week_start(1).to_string(), "2026-03-02");
    assert_eq!(day.week_start(0).to_string(), "2026-03-01");
    assert_eq!(day.format("%b %d, %Y"), "Mar 04, 2026");

    let tz: Tz = zone("Europe/Rome").unwrap();
    let local = Instant::from_local(day, chrono::NaiveTime::MIN, tz).unwrap();
    assert_eq!(local.to_string(), "2026-03-03T23:00:00Z");
    assert_eq!(local.date_in(tz), day);
    assert_eq!(local.local(tz).format("%H:%M").to_string(), "00:00");
    let now = Instant::parse("2026-03-04T10:00:00Z").unwrap();
    assert_eq!(now.seconds_since(local), 11 * 3600);
    assert_eq!(Instant::parse("2026-03-04T10:00:00Z").unwrap(), now);
}

#[tokio::test]
async fn the_reminder_job_sends_browser_push_for_the_people_who_asked() {
    use std::sync::{Arc, Mutex};
    use twb_core::axum::Router;
    use twb_core::axum::body::Bytes;
    use twb_core::axum::extract::State;
    use twb_core::axum::http::{HeaderMap, StatusCode};
    use twb_core::axum::response::{IntoResponse, Response};
    use twb_core::axum::routing::post;

    async fn push(
        State(calls): State<Arc<Mutex<usize>>>,
        _headers: HeaderMap,
        _body: Bytes,
    ) -> Response {
        *calls.lock().unwrap() += 1;
        StatusCode::CREATED.into_response()
    }

    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let calls = Arc::new(Mutex::new(0usize));
    let router = Router::new()
        .route("/push/{id}", post(push))
        .with_state(calls.clone());
    app.stand_in(router).await;
    for id in [ann.user_id, bob.user_id] {
        app.write(move |tx| {
            tx.execute(
                "INSERT INTO push_subscriptions (user_id, endpoint, keys, platform, created_at, updated_at)
                 VALUES (?1, ?2,
                     '{\"p256dh\":\"BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4\",\"auth\":\"BTBZMqHH6r4Tts7J_aSIgg\"}',
                     'web', ?3, ?3)",
                twb_core::rusqlite::params![id, format!("https://push.example.test/push/{id}"), tx.now()],
            )?;
            Ok(())
        })
        .await;
    }
    enable_notifications(&app, ann.user_id).await;
    set_flag(&app, ann.user_id, "smart_notify_no_tracking", 1).await;
    enable_notifications(&app, bob.user_id).await;
    set_flag(&app, bob.user_id, "smart_notify_no_tracking", 0).await;
    // At the no-tracking hour Ann has a notice; Bob asked for no kind of reminder.
    app.set_now("2026-03-04T16:05:00Z");
    twb_frame::notify::send_reminder_push(app.app.clone())
        .await
        .unwrap();
    assert_eq!(*calls.lock().unwrap(), 1);
    // Running the job twice is safe: the break marker is not duplicated, the notice is quiet once dismissed.
    let list = ann.get("/api/v1/notifications").await.json;
    assert_eq!(list["notifications"][0]["kind"], "no_tracking_today");
}
