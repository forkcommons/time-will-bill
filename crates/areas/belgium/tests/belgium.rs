use hmac::{Hmac, Mac};
use sha2::Sha256;
use twb_core::axum::extract::{Query as AxumQuery, State};
use twb_core::axum::http::{HeaderMap, Method, StatusCode};
use twb_core::axum::routing::{get, post};
use twb_core::axum::{Json as AxumJson, Router};
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Change, Date, Dec4};

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_approvals::area(),
        twb_workday::area(),
        twb_belgium::area(),
        twb_links::area(),
    ])
    .await
}

fn signed(secret: &str, timestamp: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac");
    mac.update(format!("v0:{timestamp}:").as_bytes());
    mac.update(body);
    format!("v0={}", hex(&mac.finalize().into_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

async fn now_unix(app: &TestApp) -> i64 {
    app.read(|r| Ok(r.now().unix())).await
}

// ===========================================================================
// Geofences
// ===========================================================================

#[tokio::test]
async fn a_geofence_is_created_listed_changed_and_deleted() {
    let app = app().await;
    let boss = app.admin().await;
    let ann = app.member().await;

    let reply = boss
        .post(
            "/api/v1/geofences",
            json!({
                "name": "  Depot  ",
                "lat": "50.85",
                "lng": 4.35,
                "radius_m": "150",
                "address": " Dock 1 ",
                "policy": "warn",
                "is_active": true
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let fence = &reply.json["geofence"];
    assert_eq!(fence["name"], "Depot");
    assert_eq!(fence["radius_m"], 150.0);
    assert_eq!(fence["address"], "Dock 1");
    assert_eq!(fence["policy"], "warn");
    assert_eq!(fence["is_active"], true);
    let id = fence["id"].as_i64().unwrap();

    // The old API v1 list gives the active geofences to a signed-in person.
    let list = ann.get("/api/v1/geofences").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["success"], true);
    assert_eq!(list.json["data"]["geofences"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["data"]["geofences"][0]["name"], "Depot");

    // A member cannot manage geofences.
    assert_eq!(ann.get("/api/v1/geofences/all").await.status, 403);
    assert_eq!(
        ann.post(
            "/api/v1/geofences",
            json!({"name": "X", "lat": 1, "lng": 1})
        )
        .await
        .status,
        403
    );
    assert_eq!(
        ann.put(&format!("/api/v1/geofences/{id}"), json!({"name": "X"}))
            .await
            .status,
        403
    );
    assert_eq!(
        ann.delete(&format!("/api/v1/geofences/{id}")).await.status,
        403
    );

    // The screen list has every geofence, also the inactive ones.
    let all = boss.get("/api/v1/geofences/all").await;
    assert_eq!(all.json["geofences"].as_array().unwrap().len(), 1);

    let changed = boss
        .put(
            &format!("/api/v1/geofences/{id}"),
            json!({"name": "Depot north", "is_active": false, "policy": "block", "radius_m": 80}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["geofence"]["name"], "Depot north");
    assert_eq!(changed.json["geofence"]["is_active"], false);
    assert_eq!(changed.json["geofence"]["policy"], "block");
    // Fields that were not sent stay.
    assert_eq!(changed.json["geofence"]["lat"], 50.85);
    assert_eq!(changed.json["geofence"]["address"], "Dock 1");

    // An inactive geofence is not in the old API v1 list anymore.
    assert_eq!(
        ann.get("/api/v1/geofences").await.json["data"]["geofences"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    assert_eq!(
        boss.delete(&format!("/api/v1/geofences/{id}")).await.status,
        204
    );
    assert!(
        boss.get("/api/v1/geofences/all").await.json["geofences"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        boss.delete(&format!("/api/v1/geofences/{id}")).await.status,
        404
    );
}

#[tokio::test]
async fn a_geofence_refuses_wrong_coordinates_and_a_missing_name() {
    let app = app().await;
    let boss = app.admin().await;
    for body in [
        json!({"name": "", "lat": 50.0, "lng": 4.0}),
        json!({"name": "A", "lat": 100.0, "lng": 4.0}),
        json!({"name": "A", "lat": 50.0, "lng": 200.0}),
        json!({"name": "A", "lat": 50.0, "lng": 4.0, "radius_m": -5}),
        json!({"name": "A", "lat": "north", "lng": 4.0}),
        json!({"name": "A", "lat": 50.0, "lng": 4.0, "project_id": 999}),
    ] {
        let reply = boss.post("/api/v1/geofences", body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
    }
    // An unknown policy falls back to "log", as the old form did.
    let reply = boss
        .post(
            "/api/v1/geofences",
            json!({"name": "Fallback", "lat": 50.0, "lng": 4.0, "policy": "shout"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["geofence"]["policy"], "log");
    assert_eq!(reply.json["geofence"]["radius_m"], 100.0);
    // A missing latitude is refused.
    let reply = boss
        .post("/api/v1/geofences", json!({"name": "No point"}))
        .await;
    assert_eq!(reply.status, 400, "{}", reply.json);
    assert_eq!(reply.json["fields"]["lat"], "Enter a latitude.");
}

#[tokio::test]
async fn deleting_a_geofence_unlinks_the_workday_sessions_that_used_it() {
    let app = app().await;
    let boss = app.admin().await;
    let fence = boss
        .post(
            "/api/v1/geofences",
            json!({"name": "Gate", "lat": 50.85, "lng": 4.35, "radius_m": 100}),
        )
        .await
        .json["geofence"]["id"]
        .as_i64()
        .unwrap();
    let ann = app.member().await;
    let user_id = ann.user_id;
    // A session that points at the geofence (the workday area writes this during clock-in).
    let reply = ann
        .post(
            "/api/v1/workday/start",
            json!({"latitude": 50.85, "longitude": 4.35}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    app.write(move |tx| {
        tx.execute(
            "UPDATE workday_sessions SET geofence_id = ?1 WHERE user_id = ?2",
            params![fence, user_id],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(
        boss.delete(&format!("/api/v1/geofences/{fence}"))
            .await
            .status,
        204
    );
    let left: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT geofence_id FROM workday_sessions WHERE user_id = ?1",
                [user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, None);
}

// ===========================================================================
// Attendance doors (call the workday area)
// ===========================================================================

#[tokio::test]
async fn the_attendance_doors_report_status_breaks_history_and_corrections() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;

    // Clock in through the workday area; the belgium status door shows it.
    let started = ann
        .post("/api/v1/workday/start", json!({"notes": "morning"}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let status = ann.get("/api/v1/attendance/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["success"], true);
    assert_eq!(status.json["data"]["work_active"], true);
    assert_eq!(status.json["data"]["break_active"], false);
    assert!(status.json["data"]["work_period"]["id"].is_number());
    assert!(status.json["data"]["today"]["id"].is_number());

    // A break by the old API v1 door.
    let brk = ann
        .post(
            "/api/v1/attendance/break/start",
            json!({"break_type": "meal"}),
        )
        .await;
    assert_eq!(brk.status, 200, "{}", brk.json);
    assert_eq!(brk.json["success"], true);
    assert_eq!(brk.json["message"], "Break started");
    assert_eq!(brk.json["data"]["break"]["break_type"], "meal");
    let twice = ann.post("/api/v1/attendance/break/start", json!({})).await;
    assert_eq!(twice.status, 400, "{}", twice.json);
    let ended = ann.post("/api/v1/attendance/break/end", json!({})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);
    assert_eq!(ended.json["message"], "Break ended");
    assert_eq!(
        ann.post("/api/v1/attendance/break/end", json!({}))
            .await
            .status,
        400
    );

    // Clock out, then the history door gives the day with its periods and breaks.
    let out = ann.post("/api/v1/workday/end", json!({})).await;
    assert_eq!(out.status, 200, "{}", out.json);
    let hist = ann.get("/api/v1/attendance/history?days=7").await;
    assert_eq!(hist.status, 200, "{}", hist.json);
    assert_eq!(hist.json["success"], true);
    let records = hist.json["data"]["records"].as_array().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["work_date"], "2026-03-04");
    assert_eq!(records[0]["status"], "present");
    assert_eq!(records[0]["work_periods"].as_array().unwrap().len(), 1);
    assert_eq!(records[0]["breaks"].as_array().unwrap().len(), 1);
    assert!(hist.json["data"]["start_date"].is_string());

    let day_id = records[0]["id"].as_i64().unwrap();
    let period_id = records[0]["work_periods"][0]["id"].as_i64().unwrap();

    // Bob may not see Ann's history; history is only the own days.
    assert_eq!(
        bob.get("/api/v1/attendance/history").await.json["data"]["records"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // A correction request through the old API v1 door.
    let corr = ann
        .post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": day_id,
                "entity_type": "AttendanceWorkPeriod",
                "entity_id": period_id,
                "corrected_values": {"notes": "missed the client call"},
                "reason": "wrong notes"
            }),
        )
        .await;
    assert_eq!(corr.status, 200, "{}", corr.json);
    assert_eq!(corr.json["success"], true);
    assert_eq!(corr.json["data"]["correction"]["status"], "pending");
    assert_eq!(corr.json["data"]["correction"]["requested_by"], ann.user_id);

    // No reason, an unknown day and someone else's day are refused.
    let no_reason = ann
        .post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": day_id,
                "entity_type": "AttendanceWorkPeriod",
                "entity_id": period_id,
                "corrected_values": {},
                "reason": "  "
            }),
        )
        .await;
    assert_eq!(no_reason.status, 400, "{}", no_reason.json);
    assert_eq!(
        ann.post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": 99999,
                "entity_type": "AttendanceWorkPeriod",
                "entity_id": period_id,
                "reason": "x"
            })
        )
        .await
        .status,
        400
    );
    assert_eq!(
        bob.post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": day_id,
                "entity_type": "AttendanceWorkPeriod",
                "entity_id": period_id,
                "reason": "not mine"
            })
        )
        .await
        .status,
        400
    );
}

#[tokio::test]
async fn the_attendance_doors_need_sign_in_the_scope_and_the_workday_module() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(
        app.anonymous()
            .get("/api/v1/attendance/status")
            .await
            .status,
        401
    );
    let reader = app.api_key(&ann, &["read:time_entries"]).await;
    assert_eq!(reader.get("/api/v1/attendance/status").await.status, 200);
    assert_eq!(
        reader
            .post("/api/v1/attendance/break/start", json!({}))
            .await
            .status,
        403
    );
    let wrong = app.api_key(&ann, &["read:reports"]).await;
    assert_eq!(wrong.get("/api/v1/attendance/status").await.status, 403);

    // The old clock-in/out doors belong to the workday module.
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["workday"]"#))
        .await;
    let off = ann.get("/api/v1/attendance/status").await;
    assert_eq!(off.status, 403);
    assert_eq!(off.json["code"], "module_disabled");
}

// ===========================================================================
// Correction apply choices (old _snapshot_entity / _apply_correction / review_correction)
// ===========================================================================

#[tokio::test]
async fn a_correction_applies_to_a_period_a_break_a_day_and_a_missing_period() {
    let app = app().await;
    let ann = app.member().await;
    let user_id = ann.user_id;
    // Clock in, take a break, clock out through the workday doors.
    assert_eq!(
        ann.post("/api/v1/workday/start", json!({})).await.status,
        200
    );
    assert_eq!(
        ann.post("/api/v1/workday/break/start", json!({}))
            .await
            .status,
        200
    );
    assert_eq!(
        ann.post("/api/v1/workday/break/end", json!({}))
            .await
            .status,
        200
    );
    assert_eq!(ann.post("/api/v1/workday/end", json!({})).await.status, 200);
    let day_id: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM daily_attendance_records WHERE user_id = ?1",
                [user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    let (period_id, break_id): (i64, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT p.id, b.id FROM attendance_work_periods p
                 JOIN attendance_breaks b ON b.attendance_day_id = p.attendance_day_id
                 WHERE p.attendance_day_id = ?1 LIMIT 1",
                [day_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;

    // 1. AttendanceWorkPeriod: approve changes the period and its linked workday session.
    let correction_id: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id FROM attendance_corrections WHERE attendance_day_id = ?1 ORDER BY id DESC LIMIT 1",
                [day_id],
                |x| x.get(0),
            )
            .unwrap_or(0))
        })
        .await;
    let _ = correction_id;
    let corr = ann
        .post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": day_id,
                "entity_type": "AttendanceWorkPeriod",
                "entity_id": period_id,
                "corrected_values": {
                    "start_time": "2026-03-04T08:00:00Z",
                    "end_time": "2026-03-04T16:30:00Z",
                    "notes": "fixed"
                },
                "reason": "wrong start"
            }),
        )
        .await;
    let corr_id = corr.json["data"]["correction"]["id"].as_i64().unwrap();
    let (snapshot, outcome) = app
        .write(move |tx| {
            let snapshot =
                twb_belgium::attendance::snapshot_entity(tx, "AttendanceWorkPeriod", period_id)?;
            let outcome = twb_belgium::attendance::review_correction(
                tx,
                corr_id,
                user_id,
                true,
                Some("ok".to_owned()),
            )?;
            Ok((snapshot, outcome))
        })
        .await;
    assert!(snapshot.is_some());
    assert!(outcome.applied);
    assert_eq!(outcome.correction.status, "applied");
    let (start, end, duration, session_start, session_end): (String, String, i64, String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT p.start_time, p.end_time, p.duration_seconds, s.start_time, s.end_time
                 FROM attendance_work_periods p JOIN workday_sessions s ON s.id = p.workday_session_id
                 WHERE p.id = ?1",
                [period_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?)),
            )?)
        })
        .await;
    assert_eq!(start, "2026-03-04T08:00:00Z");
    assert_eq!(end, "2026-03-04T16:30:00Z");
    assert_eq!(duration, 8 * 3600 + 1800);
    assert_eq!(session_start, start);
    assert_eq!(session_end, end);

    // 2. AttendanceBreak.
    let corr = ann
        .post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": day_id,
                "entity_type": "AttendanceBreak",
                "entity_id": break_id,
                "corrected_values": {
                    "start_time": "2026-03-04T12:00:00Z",
                    "end_time": "2026-03-04T12:45:00Z"
                },
                "reason": "break was 45 minutes"
            }),
        )
        .await;
    let corr_id = corr.json["data"]["correction"]["id"].as_i64().unwrap();
    let outcome = app
        .write(move |tx| {
            twb_belgium::attendance::review_correction(tx, corr_id, user_id, true, None)
        })
        .await;
    assert!(outcome.applied);
    let break_seconds: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT duration_seconds FROM attendance_breaks WHERE id = ?1",
                [break_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(break_seconds, 45 * 60);

    // 3. DailyAttendanceRecord status and notes.
    let corr = ann
        .post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": day_id,
                "entity_type": "DailyAttendanceRecord",
                "entity_id": day_id,
                "corrected_values": {"status": "partial", "compliance_notes": "half day"},
                "reason": "half day"
            }),
        )
        .await;
    let corr_id = corr.json["data"]["correction"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        twb_belgium::attendance::review_correction(tx, corr_id, user_id, true, None)
    })
    .await;
    let (status, notes): (String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status, compliance_notes FROM daily_attendance_records WHERE id = ?1",
                [day_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(status, "partial");
    assert_eq!(notes, "half day");

    // 4. AddWorkPeriod on a day without work periods.
    let empty_day: i64 = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO daily_attendance_records (user_id, work_date, status, created_at, updated_at)
                 VALUES (?1, '2026-03-03', 'absent', ?2, ?2)",
                params![user_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let corr = ann
        .post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": empty_day,
                "entity_type": "AddWorkPeriod",
                "entity_id": 0,
                "corrected_values": {
                    "start_time": "2026-03-03T09:00:00Z",
                    "end_time": "2026-03-03T12:00:00Z",
                    "notes": "forgot to clock in"
                },
                "reason": "forgot clock in"
            }),
        )
        .await;
    assert_eq!(corr.status, 200, "{}", corr.json);
    let corr_id = corr.json["data"]["correction"]["id"].as_i64().unwrap();
    let outcome = app
        .write(move |tx| {
            twb_belgium::attendance::review_correction(tx, corr_id, user_id, true, None)
        })
        .await;
    assert!(outcome.applied);
    let (status, periods, seconds): (String, i64, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT status, (SELECT count(*) FROM attendance_work_periods WHERE attendance_day_id = d.id),
                        total_work_seconds
                 FROM daily_attendance_records d WHERE id = ?1",
                [empty_day],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(status, "present");
    assert_eq!(periods, 1);
    assert_eq!(seconds, 3 * 3600);

    // A rejected correction is not applied.
    let corr = ann
        .post(
            "/api/v1/attendance/corrections",
            json!({
                "attendance_day_id": day_id,
                "entity_type": "DailyAttendanceRecord",
                "entity_id": day_id,
                "corrected_values": {"status": "absent"},
                "reason": "should be refused"
            }),
        )
        .await;
    let corr_id = corr.json["data"]["correction"]["id"].as_i64().unwrap();
    let outcome = app
        .write(move |tx| {
            twb_belgium::attendance::review_correction(
                tx,
                corr_id,
                user_id,
                false,
                Some("no".to_owned()),
            )
        })
        .await;
    assert!(!outcome.applied);
    assert_eq!(outcome.correction.status, "rejected");
}

// ===========================================================================
// Compliance settings, Belgium preset and reports
// ===========================================================================

#[tokio::test]
async fn the_belgium_preset_writes_the_rules_and_the_overview_shows_them() {
    let app = app().await;
    let boss = app.admin().await;
    let ann = app.member().await;

    let before = boss.get("/api/v1/belgium/compliance").await;
    assert_eq!(before.status, 200, "{}", before.json);
    assert_eq!(before.json["enabled"], false);
    assert_eq!(before.json["jurisdiction_preset"], "custom");
    assert_eq!(
        before.json["belgium_preset"]["compliance_standard_weekly_hours"],
        38
    );
    assert_eq!(before.json["royal_decree"]["version"], "pending-2026");

    // A member may look but not apply the preset.
    assert_eq!(
        ann.post("/api/v1/belgium/apply-belgium-preset", json!({}))
            .await
            .status,
        403
    );
    let applied = boss
        .post("/api/v1/belgium/apply-belgium-preset", json!({}))
        .await;
    assert_eq!(applied.status, 200, "{}", applied.json);
    assert_eq!(applied.json["ok"], true);

    let after = boss.get("/api/v1/belgium/compliance").await;
    assert_eq!(after.json["enabled"], true);
    assert_eq!(after.json["jurisdiction_preset"], "belgium");
    assert_eq!(after.json["standard_daily_hours"], 8);
    assert_eq!(after.json["standard_weekly_hours"], 38);
    assert_eq!(after.json["break_after_hours"], 6);
    assert_eq!(after.json["min_break_minutes"], 15);
    assert_eq!(after.json["min_daily_rest_hours"], 11);
    assert_eq!(after.json["retention_years"], 10);
    assert_eq!(after.json["require_workday_registration"], true);

    // The settings page of the area gives and saves the overwork switch and the decree JSON.
    let page = "/api/v1/settings/belgium";
    assert_eq!(boss.get(page).await.json["overwork_notes"], true);
    let saved = boss
        .put(
            page,
            json!({"overwork_notes": false, "compliance_royal_decree_config": "{\"version\":\"2027-a\"}"}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["overwork_notes"], false);
    let overview = boss.get("/api/v1/belgium/compliance").await;
    assert_eq!(overview.json["royal_decree"]["version"], "2027-a");
}

#[tokio::test]
async fn the_belgium_attendance_report_has_the_inspector_columns() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.admin().await;

    assert_eq!(
        ann.post("/api/v1/workday/start", json!({})).await.status,
        200
    );
    // Move the clock so the day has two hours of work.
    app.set_now("2026-03-04T12:00:00Z");
    assert_eq!(ann.post("/api/v1/workday/end", json!({})).await.status, 200);
    app.set_now("2026-03-04T10:00:00Z");

    // Extra columns and version from the office Royal Decree JSON.
    app.write(|tx| {
        tx.set_setting(
            "compliance_royal_decree_config",
            r#"{"version":"2027-test","export_columns_extra":["sector_code"]}"#,
        )
    })
    .await;

    let reply = ann
        .get("/api/v1/reports/compliance/belgium-attendance?start_date=2026-03-04&end_date=2026-03-04")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["data"]["count"], 1);
    let row = &reply.json["data"]["rows"][0];
    assert_eq!(row["user_id"], ann.user_id);
    assert_eq!(row["work_date"], "2026-03-04");
    assert_eq!(row["status"], "present");
    assert_eq!(row["net_work_hours"], 2);
    assert_eq!(row["overtime_hours"], 0);
    assert_eq!(row["standard_daily_hours"], 8);
    assert_eq!(row["locked"], "no");
    assert_eq!(row["has_other_employers"], "no");
    assert_eq!(row["royal_decree_config_version"], "2027-test");
    assert_eq!(row["sector_code"], "");
    assert!(row["work_period_starts"].is_string());

    // A member only ever sees the own rows, also when asking for another person.
    let own = ann
        .get(&format!(
            "/api/v1/reports/compliance/belgium-attendance?start_date=2026-03-04&end_date=2026-03-04&user_id={}",
            bob.user_id
        ))
        .await;
    assert_eq!(own.json["data"]["rows"][0]["user_id"], ann.user_id);

    // The admin may pick a person and sees none for Bob.
    let other = boss
        .get(&format!(
            "/api/v1/reports/compliance/belgium-attendance?start_date=2026-03-04&end_date=2026-03-04&user_id={}",
            bob.user_id
        ))
        .await;
    assert_eq!(other.json["data"]["count"], 0);

    // Missing or wrong dates are refused.
    assert_eq!(
        ann.get("/api/v1/reports/compliance/belgium-attendance")
            .await
            .status,
        400
    );
    assert_eq!(
        ann.get(
            "/api/v1/reports/compliance/belgium-attendance?start_date=nope&end_date=2026-03-04"
        )
        .await
        .status,
        400
    );

    // The CSV download (approver or admin) has the old columns plus the extra one.
    let csv = boss
        .get("/api/v1/reports/compliance/belgium-attendance.csv?start_date=2026-03-04&end_date=2026-03-04")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    let text = csv.text();
    assert!(
        text.contains("user_id,username,display_name,work_date"),
        "{text}"
    );
    assert!(text.contains("sector_code"), "{text}");
    assert!(text.contains("royal_decree_config_version"), "{text}");
    // A member who is not an approver may not download the whole report.
    assert_eq!(
        ann.get("/api/v1/reports/compliance/belgium-attendance.csv?start_date=2026-03-04&end_date=2026-03-04")
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn the_labor_compliance_presets_group_entries_by_iso_week() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let user_id = ann.user_id;
    // Two entries in ISO week 10 (2 to 8 March 2026): 30 h + 20 h = 50 h.
    app.write(move |tx| {
        let now = tx.now();
        for (day, hours) in [("2026-03-02", 30), ("2026-03-04", 20)] {
            tx.execute(
                "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
                 VALUES (?1, ?2, ?2 || 'T08:00:00Z', ?2 || 'T09:00:00Z', ?3, ?4, ?4)",
                params![user_id, day, hours * 3600, now],
            )?;
        }
        // A running entry does not count.
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, duration_seconds, created_at, updated_at)
             VALUES (?1, '2026-03-04', '2026-03-04T10:00:00Z', NULL, ?2, ?2)",
            params![user_id, now],
        )?;
        Ok(())
    })
    .await;

    let presets = ann.get("/api/v1/reports/labor-compliance").await;
    assert_eq!(presets.status, 200, "{}", presets.json);
    let list = presets.json["presets"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0]["id"], "belgium-attendance");
    assert_eq!(list[1]["id"], "eu-wtd");
    assert_eq!(list[1]["default_weekly_threshold"], 48);

    // EU WTD: 50 h over the 48 h threshold; earning code OVER_LIMIT.
    let eu = ann
        .get("/api/v1/reports/labor-compliance/eu-wtd?start_date=2026-03-01&end_date=2026-03-08")
        .await;
    assert_eq!(eu.status, 200, "{}", eu.json);
    assert_eq!(eu.json["meta"]["weekly_threshold"], 48);
    assert_eq!(eu.json["count"], 1);
    let row = &eu.json["rows"][0];
    assert_eq!(row["user_id"], user_id);
    assert_eq!(row["week_year"], 2026);
    assert_eq!(row["week_number"], 10);
    assert_eq!(row["week_start"], "2026-03-02");
    assert_eq!(row["week_end"], "2026-03-08");
    assert_eq!(row["total_hours"], 50);
    assert_eq!(row["overtime_hours"], 2);
    assert_eq!(row["regular_hours"], 48);
    assert_eq!(row["over_limit"], "yes");
    assert_eq!(row["earning_code"], "OVER_LIMIT");

    // US FLSA: 40 h default, earning code OT; a threshold of 55 gives no overtime.
    let us = ann
        .get("/api/v1/reports/labor-compliance/us-flsa?start_date=2026-03-01&end_date=2026-03-08&weekly_threshold=55")
        .await;
    assert_eq!(us.json["meta"]["weekly_threshold"], 55);
    assert_eq!(us.json["rows"][0]["overtime_hours"], 0);
    assert_eq!(us.json["rows"][0]["earning_code"], "REG");
    assert_eq!(us.json["rows"][0]["over_limit"], "no");
    let us_over = ann
        .get("/api/v1/reports/labor-compliance/us-flsa?start_date=2026-03-01&end_date=2026-03-08")
        .await;
    assert_eq!(us_over.json["rows"][0]["overtime_hours"], 12);
    assert_eq!(us_over.json["rows"][0]["regular_hours"], 38);
    assert_eq!(us_over.json["rows"][0]["earning_code"], "OT");
    assert_eq!(us_over.json["meta"]["weekly_threshold"], 38);

    // overages_only drops weeks under the threshold.
    let none = ann
        .get("/api/v1/reports/labor-compliance/eu-wtd?start_date=2026-03-01&end_date=2026-03-08&weekly_threshold=60&overages_only=true")
        .await;
    assert_eq!(none.json["count"], 0);

    // CSV: normal header and the empty message shape.
    let csv = ann
        .get("/api/v1/reports/labor-compliance/eu-wtd?start_date=2026-03-01&end_date=2026-03-08&format=csv")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    assert!(csv.text().contains("week_year"), "{}", csv.text());
    assert!(csv.text().contains("OVER_LIMIT"), "{}", csv.text());
    let empty_csv = ann
        .get("/api/v1/reports/labor-compliance/eu-wtd?start_date=2026-03-01&end_date=2026-03-08&weekly_threshold=60&overages_only=true&format=csv")
        .await;
    assert!(
        empty_csv.text().contains("No records in range"),
        "{}",
        empty_csv.text()
    );

    // The attendance preset returns inspectable rows and an unknown preset is 404.
    let att = boss
        .get("/api/v1/reports/labor-compliance/belgium-attendance?start_date=2026-03-01&end_date=2026-03-08")
        .await;
    assert_eq!(att.status, 200, "{}", att.json);
    assert_eq!(att.json["meta"]["preset_id"], "belgium-attendance");
    assert_eq!(
        boss.get("/api/v1/reports/labor-compliance/nope?start_date=2026-03-01&end_date=2026-03-08")
            .await
            .status,
        404
    );
    // A member cannot ask for another person.
    assert_eq!(
        ann.get(&format!(
            "/api/v1/reports/labor-compliance/eu-wtd?start_date=2026-03-01&end_date=2026-03-08&user_id={}",
            boss.user_id
        ))
        .await
        .status,
        403
    );
}

#[tokio::test]
async fn the_compliance_audit_and_locked_period_reports_need_an_approver() {
    let app = app().await;
    let boss = app.admin().await;
    let ann = app.member().await;
    let approver = app.manager().await;
    // Make Ann an approver through the timesheet policy and give the compliance log rows a person.
    let approver_id = approver.user_id;
    let actor = twb_core::Actor::user(ann.user_id);
    app.app.write_as(actor, move |tx| {
        tx.execute(
            "INSERT INTO timesheet_policies (default_period_type, auto_lock_days, approver_user_ids,
                 enable_multi_level_approval, require_rejection_comment, enable_admin_override,
                 created_at, updated_at)
             VALUES ('weekly', 0, ?1, 0, 0, 0, ?2, ?2)",
            params![approver_id.to_string(), tx.now()],
        )?;
        tx.log(Change::created("attendance_correction", 5, "a correction"))?;
        tx.log(Change::created("invoice", 7, "not compliance"))?;
        let now = tx.now();
        tx.execute(
            "INSERT INTO timesheet_periods (user_id, period_type, period_start, period_end, status,
                 closed_at, closed_by, close_reason, created_at, updated_at)
             VALUES (?1, 'weekly', '2026-02-23', '2026-03-01', 'closed', ?2, ?3, 'month end', ?2, ?2)",
            params![approver_id, now, approver_id],
        )?;
        Ok(())
    })
    .await
    .expect("write");

    assert_eq!(
        ann.get("/api/v1/reports/compliance/audit-events")
            .await
            .status,
        403
    );
    assert_eq!(
        ann.get("/api/v1/reports/compliance/locked-periods")
            .await
            .status,
        403
    );

    let audit = approver
        .get("/api/v1/reports/compliance/audit-events?start_date=2026-03-04&end_date=2026-03-04")
        .await;
    assert_eq!(audit.status, 200, "{}", audit.json);
    let events = audit.json["audit_events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["entity_type"], "attendance_correction");
    assert_eq!(events[0]["action"], "created");
    assert!(!audit.json.to_string().contains("not compliance"));

    let locked = boss.get("/api/v1/reports/compliance/locked-periods").await;
    assert_eq!(locked.status, 200, "{}", locked.json);
    let periods = locked.json["locked_periods"].as_array().unwrap();
    assert_eq!(periods.len(), 1);
    assert_eq!(periods[0]["status"], "closed");
    assert_eq!(periods[0]["period_start"], "2026-02-23");

    // The CSV download (old /workforce/reports/audit-events.csv) is for approvers too.
    // A non-admin approver sees the own rows, the admin sees all rows.
    let csv = boss
        .get(
            "/api/v1/reports/compliance/audit-events.csv?start_date=2026-03-04&end_date=2026-03-04",
        )
        .await;
    assert_eq!(csv.status, 200);
    assert!(csv.text().contains("entity_type"), "{}", csv.text());
    assert!(
        csv.text().contains("attendance_correction"),
        "{}",
        csv.text()
    );
    let own_csv = approver
        .get(
            "/api/v1/reports/compliance/audit-events.csv?start_date=2026-03-04&end_date=2026-03-04",
        )
        .await;
    assert_eq!(own_csv.status, 200);
    assert!(
        !own_csv.text().contains("attendance_correction"),
        "{}",
        own_csv.text()
    );
    assert_eq!(
        ann.get("/api/v1/reports/compliance/audit-events.csv")
            .await
            .status,
        403
    );
}

// ===========================================================================
// Overwork notes
// ===========================================================================

#[tokio::test]
async fn overwork_notes_follow_the_norm_and_twelve_hours_and_texts_take_turns() {
    let app = app().await;
    let ann = app.member().await;
    let user_id = ann.user_id;

    // level_for of the old module.
    assert_eq!(
        twb_belgium::overwork::level_for(Dec4::from_raw(80_000), Some(Dec4::from_raw(80_000))),
        None
    );
    assert_eq!(
        twb_belgium::overwork::level_for(Dec4::from_raw(85_000), Some(Dec4::from_raw(80_000))),
        Some("overtime")
    );
    assert_eq!(
        twb_belgium::overwork::level_for(Dec4::from_raw(120_000), Some(Dec4::from_raw(80_000))),
        Some("overtime")
    );
    assert_eq!(
        twb_belgium::overwork::level_for(Dec4::from_raw(125_000), Some(Dec4::from_raw(80_000))),
        Some("long_day")
    );
    assert_eq!(
        twb_belgium::overwork::level_for(Dec4::from_raw(70_000), Some(Dec4::from_raw(60_000))),
        Some("overtime")
    );
    assert_eq!(
        twb_belgium::overwork::level_for(Dec4::from_raw(90_000), None),
        Some("overtime")
    );
    assert_eq!(
        twb_belgium::overwork::fmt_hours(Dec4::from_raw(90_000)),
        "9h 00m"
    );
    assert_eq!(
        twb_belgium::overwork::fmt_day(
            Date::parse("2026-11-16").unwrap(),
            Date::parse("2026-11-17").unwrap()
        ),
        "on Mon, 16 Nov"
    );
    assert_eq!(
        twb_belgium::overwork::fmt_day(
            Date::parse("2026-11-16").unwrap(),
            Date::parse("2026-11-16").unwrap()
        ),
        "today"
    );

    let day = "2026-03-04";
    // 8.5 h on the day: overtime note with the first wording.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, ?2, ?2 || 'T08:00:00Z', ?2 || 'T16:30:00Z', ?3, ?4, ?4)",
            params![user_id, day, 8 * 3600 + 1800, now],
        )?;
        Ok(())
    })
    .await;
    let note = app
        .read(move |r| twb_belgium::overwork::note_for_day(r, user_id, Date::parse(day).unwrap()))
        .await
        .expect("a note");
    assert_eq!(note.level, "overtime");
    assert_eq!(note.hours, Dec4::from_raw(85_000));
    assert!(note.text.contains("8h 30m"), "{}", note.text);
    assert!(note.text.contains("today"), "{}", note.text);

    // The next notes use the other two wordings, then start again.
    let mut texts = vec![note.text];
    for _ in 0..3 {
        let next = app
            .read(move |r| {
                twb_belgium::overwork::note_for_day(r, user_id, Date::parse(day).unwrap())
            })
            .await
            .expect("a note");
        texts.push(next.text);
    }
    let distinct: std::collections::HashSet<&String> = texts[..3].iter().collect();
    assert_eq!(distinct.len(), 3, "{texts:?}");
    assert_eq!(texts[3], texts[0]);

    // Past 12 hours: long_day.
    let day2 = "2026-03-05";
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, created_at, updated_at)
             VALUES (?1, ?2, ?2 || 'T08:00:00Z', ?2 || 'T21:00:00Z', ?3, ?4, ?4)",
            params![user_id, day2, 13 * 3600, now],
        )?;
        Ok(())
    })
    .await;
    let long = app
        .read(move |r| twb_belgium::overwork::note_for_day(r, user_id, Date::parse(day2).unwrap()))
        .await
        .expect("a note");
    assert_eq!(long.level, "long_day");
    assert!(long.text.contains("13h 00m"), "{}", long.text);

    // The route gives the note; the setting turns it off; within the norm there is none.
    let reply = ann.get("/api/v1/overwork-note?day=2026-03-05").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["note"]["level"], "long_day");
    let quiet = ann.get("/api/v1/overwork-note?day=2026-03-01").await;
    assert_eq!(quiet.json["note"], Value::Null);
    app.write(|tx| tx.set_setting("overwork_notes", "false"))
        .await;
    let off = ann.get("/api/v1/overwork-note?day=2026-03-05").await;
    assert_eq!(off.json["note"], Value::Null);
    let _ = day_hours(&app, user_id, day).await;
    assert_eq!(
        app.read(move |r| {
            twb_belgium::overwork::day_hours(r, user_id, Date::parse("2026-03-04").unwrap())
        })
        .await,
        Dec4::from_raw(85_000)
    );
}

async fn day_hours(app: &TestApp, user_id: i64, day: &str) -> Dec4 {
    let day = Date::parse(day).unwrap();
    app.read(move |r| twb_belgium::overwork::day_hours(r, user_id, day))
        .await
}

// ===========================================================================
// GPS track list (old GET /api/v1/mileage/gps)
// ===========================================================================

#[tokio::test]
async fn gps_tracks_list_own_tracks_and_admins_see_anyone() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.admin().await;
    let ann_id = ann.user_id;
    let bob_id = bob.user_id;
    app.write(move |tx| {
        let now = tx.now();
        for (uid, start) in [(ann_id, "2026-03-02T08:00:00Z"), (bob_id, "2026-03-03T08:00:00Z")] {
            tx.execute(
                "INSERT INTO mileage_tracks (user_id, start_location, start_latitude, start_longitude,
                     track_points, started_at, method, created_at, updated_at)
                 VALUES (?1, 'A', 50.0, 4.0, '[{\"lat\":50.01,\"lng\":4.0,\"timestamp\":\"2026-03-02T08:05:00Z\"}]',
                     ?2, 'gps', ?3, ?3)",
                params![uid, start, now],
            )?;
        }
        Ok(())
    })
    .await;

    let own = ann.get("/api/v1/mileage/gps").await;
    assert_eq!(own.status, 200, "{}", own.json);
    let tracks = own.json["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0]["user_id"], ann_id);
    assert_eq!(tracks[0]["start_location"], "A");
    assert!(tracks[0]["track_points"].is_array());

    // A member asking for another person gets the own tracks only.
    let asked = ann
        .get(&format!("/api/v1/mileage/gps?user_id={bob_id}"))
        .await;
    assert_eq!(asked.json["tracks"][0]["user_id"], ann_id);

    // The admin may pick a person and the dates filter.
    let boss_view = boss
        .get(&format!(
            "/api/v1/mileage/gps?user_id={bob_id}&start_date=2026-03-03&end_date=2026-03-03"
        ))
        .await;
    assert_eq!(boss_view.json["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(boss_view.json["tracks"][0]["user_id"], bob_id);
    let outside = boss
        .get(&format!(
            "/api/v1/mileage/gps?user_id={bob_id}&start_date=2026-03-01&end_date=2026-03-01"
        ))
        .await;
    assert_eq!(outside.json["tracks"].as_array().unwrap().len(), 0);

    // It needs the read:expenses scope and the mileage module.
    let reader = app.api_key(&ann, &["read:expenses"]).await;
    assert_eq!(reader.get("/api/v1/mileage/gps").await.status, 200);
    let wrong = app.api_key(&ann, &["read:reports"]).await;
    assert_eq!(wrong.get("/api/v1/mileage/gps").await.status, 403);
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["mileage"]"#))
        .await;
    assert_eq!(ann.get("/api/v1/mileage/gps").await.status, 403);
}

// ===========================================================================
// Slack attendance connector (stand-in for users.info and chat.postMessage)
// ===========================================================================

#[derive(Clone, Default)]
struct SlackStandIn {
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    email: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    post_ok: std::sync::Arc<std::sync::Mutex<bool>>,
}

fn slack_stand_in(state: SlackStandIn) -> Router {
    async fn users_info(
        State(state): State<SlackStandIn>,
        AxumQuery(params): AxumQuery<std::collections::HashMap<String, String>>,
        headers: HeaderMap,
    ) -> AxumJson<Value> {
        state
            .calls
            .lock()
            .unwrap()
            .push(format!("users.info {:?}", params));
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if auth != "Bearer xoxb-test-token" {
            return AxumJson(json!({"ok": false, "error": "invalid_auth"}));
        }
        let Some(user) = params.get("user") else {
            return AxumJson(json!({"ok": false, "error": "user_not_found"}));
        };
        if user.is_empty() {
            return AxumJson(json!({"ok": false, "error": "user_not_found"}));
        }
        match state.email.lock().unwrap().clone() {
            Some(email) => AxumJson(json!({
                "ok": true,
                "user": {
                    "id": user,
                    "team_id": "T1",
                    "name": "ann",
                    "profile": {"email": email}
                }
            })),
            None => AxumJson(json!({"ok": false, "error": "user_not_found"})),
        }
    }
    async fn post_message(
        State(state): State<SlackStandIn>,
        headers: HeaderMap,
        AxumJson(body): AxumJson<Value>,
    ) -> (StatusCode, AxumJson<Value>) {
        state
            .calls
            .lock()
            .unwrap()
            .push(format!("chat.postMessage {}", body));
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if auth != "Bearer xoxb-test-token" {
            return (
                StatusCode::OK,
                AxumJson(json!({"ok": false, "error": "invalid_auth"})),
            );
        }
        let channel_ok = body
            .get("channel")
            .and_then(Value::as_str)
            .is_some_and(|c| !c.is_empty());
        let text_ok = body
            .get("text")
            .and_then(Value::as_str)
            .is_some_and(|t| !t.is_empty());
        if !channel_ok {
            return (
                StatusCode::OK,
                AxumJson(json!({"ok": false, "error": "channel_not_found"})),
            );
        }
        if !text_ok {
            return (
                StatusCode::OK,
                AxumJson(json!({"ok": false, "error": "no_text"})),
            );
        }
        if !*state.post_ok.lock().unwrap() {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                AxumJson(json!({"ok": false, "error": "ratelimited"})),
            );
        }
        (
            StatusCode::OK,
            AxumJson(json!({"ok": true, "channel": body["channel"], "ts": "1503435956.000247"})),
        )
    }
    async fn refuse() -> (StatusCode, AxumJson<Value>) {
        (
            StatusCode::NOT_FOUND,
            AxumJson(json!({"ok": false, "error": "unknown_method"})),
        )
    }
    Router::new()
        .route("/api/users.info", get(users_info))
        .route("/api/chat.postMessage", post(post_message))
        .route("/api/auth.test", post(refuse))
        .with_state(state)
}

async fn configure_slack(app: &TestApp, boss: &Client) -> SlackStandIn {
    let state = SlackStandIn::default();
    state.calls.lock().unwrap().clear();
    *state.post_ok.lock().unwrap() = true;
    let router = slack_stand_in(state.clone());
    app.stand_in(router).await;
    let reply = boss
        .post(
            "/api/integrations/slack-attendance/config",
            json!({
                "bot_token": "xoxb-test-token",
                "signing_secret": "test-signing-secret",
                "attendance_channel_id": "C_ATTEND"
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true);
    assert_eq!(reply.json["is_active"], true);
    state
}

async fn slack_post(
    app: &TestApp,
    signature: &str,
    timestamp: &str,
    form: &str,
) -> twb_core::testing::Reply {
    app.anonymous()
        .with_header("x-slack-signature", signature.to_owned())
        .with_header("x-slack-request-timestamp", timestamp.to_owned())
        .send(
            Method::POST,
            "/api/integrations/slack/attendance",
            "application/x-www-form-urlencoded",
            form.as_bytes().to_vec(),
        )
        .await
}

#[tokio::test]
async fn the_slack_attendance_webhook_clocks_in_breaks_and_clocks_out() {
    let app = app().await;
    let boss = app.admin().await;
    let ann = app.member().await;
    let user_id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET slack_user_id = 'U_SLACK_1' WHERE id = ?1",
            [user_id],
        )?;
        Ok(())
    })
    .await;
    let state = configure_slack(&app, &boss).await;

    // The two secrets are sealed in the integrations table; the status shows the connection.
    let config_text: String = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT config FROM integrations WHERE provider = 'slack_attendance' AND is_global = 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(!config_text.contains("xoxb-test-token"), "{config_text}");
    assert!(
        !config_text.contains("test-signing-secret"),
        "{config_text}"
    );
    assert!(config_text.contains("sealed:v1:"), "{config_text}");
    let status = boss.get("/api/integrations/slack-attendance/status").await;
    assert_eq!(status.status, 200, "{}", status.json);
    assert_eq!(status.json["connected"], true);
    assert_eq!(status.json["has_signing_secret"], true);
    assert_eq!(status.json["attendance_channel_id"], "C_ATTEND");
    assert!(
        status.json["attendance_url"]
            .as_str()
            .unwrap()
            .ends_with("/api/integrations/slack/attendance")
    );
    // A member cannot see or change the Slack settings.
    assert_eq!(
        ann.get("/api/integrations/slack-attendance/status")
            .await
            .status,
        403
    );
    assert_eq!(
        ann.post(
            "/api/integrations/slack-attendance/config",
            json!({"bot_token": "x"})
        )
        .await
        .status,
        403
    );

    let ts = now_unix(&app).await.to_string();
    let form = "command=%2Fin&user_id=U_SLACK_1&channel_id=C_ATTEND&team_id=T1&text=";
    let sig = signed("test-signing-secret", &ts, form.as_bytes());
    let reply = slack_post(&app, &sig, &ts, form).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["response_type"], "in_channel");
    assert!(
        reply.json["text"].as_str().unwrap().contains("clocked in"),
        "{}",
        reply.json
    );
    let active = ann.get("/api/v1/attendance/status").await;
    assert_eq!(active.json["data"]["work_active"], true);

    let brb_form = "command=%2Fbrb&user_id=U_SLACK_1&channel_id=C_ATTEND";
    let reply = slack_post(
        &app,
        &signed("test-signing-secret", &ts, brb_form.as_bytes()),
        &ts,
        brb_form,
    )
    .await;
    assert_eq!(reply.json["response_type"], "in_channel");
    assert!(
        reply.json["text"].as_str().unwrap().contains("break"),
        "{}",
        reply.json
    );
    let back_form = "command=%2Fback&user_id=U_SLACK_1&channel_id=C_ATTEND";
    let reply = slack_post(
        &app,
        &signed("test-signing-secret", &ts, back_form.as_bytes()),
        &ts,
        back_form,
    )
    .await;
    assert!(
        reply.json["text"].as_str().unwrap().contains("is back"),
        "{}",
        reply.json
    );
    let out_form = "command=%2Fout&user_id=U_SLACK_1&channel_id=C_ATTEND";
    let reply = slack_post(
        &app,
        &signed("test-signing-secret", &ts, out_form.as_bytes()),
        &ts,
        out_form,
    )
    .await;
    assert!(
        reply.json["text"].as_str().unwrap().contains("clocked out"),
        "{}",
        reply.json
    );
    let inactive = ann.get("/api/v1/attendance/status").await;
    assert_eq!(inactive.json["data"]["work_active"], false);

    // A repeated clock-out is an ephemeral message, not a second in_channel line.
    let reply = slack_post(
        &app,
        &signed("test-signing-secret", &ts, out_form.as_bytes()),
        &ts,
        out_form,
    )
    .await;
    assert_eq!(reply.json["response_type"], "ephemeral");
    // No users.info call was needed: the user id was linked.
    assert!(state.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_slack_webhook_refuses_a_wrong_signature_a_wrong_channel_and_an_unknown_command() {
    let app = app().await;
    let boss = app.admin().await;
    let ann = app.member().await;
    let user_id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET slack_user_id = 'U_SLACK_1' WHERE id = ?1",
            [user_id],
        )?;
        Ok(())
    })
    .await;
    let _state = configure_slack(&app, &boss).await;
    let ts = now_unix(&app).await.to_string();
    let form = "command=%2Fin&user_id=U_SLACK_1&channel_id=C_ATTEND";

    // Wrong signature and a stale timestamp both give 401.
    let bad = slack_post(&app, "v0=deadbeef", &ts, form).await;
    assert_eq!(bad.status, 401, "{}", bad.json);
    assert_eq!(bad.json["ok"], false);
    let stale_ts = (now_unix(&app).await - 3600).to_string();
    let stale_sig = signed("test-signing-secret", &stale_ts, form.as_bytes());
    let stale = slack_post(&app, &stale_sig, &stale_ts, form).await;
    assert_eq!(stale.status, 401);

    // A signature made with another secret is refused.
    let other = signed("other-secret", &ts, form.as_bytes());
    assert_eq!(slack_post(&app, &other, &ts, form).await.status, 401);

    // Wrong channel.
    let wrong_channel = "command=%2Fin&user_id=U_SLACK_1&channel_id=C_OTHER";
    let sig = signed("test-signing-secret", &ts, wrong_channel.as_bytes());
    let reply = slack_post(&app, &sig, &ts, wrong_channel).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["response_type"], "ephemeral");
    assert!(
        reply.json["text"]
            .as_str()
            .unwrap()
            .contains("attendance channel"),
        "{}",
        reply.json
    );

    // Unknown command.
    let unknown = "command=%2Fcoffee&user_id=U_SLACK_1&channel_id=C_ATTEND";
    let sig = signed("test-signing-secret", &ts, unknown.as_bytes());
    let reply = slack_post(&app, &sig, &ts, unknown).await;
    assert_eq!(reply.json["response_type"], "ephemeral");
    assert!(
        reply.json["text"]
            .as_str()
            .unwrap()
            .contains("Unknown command")
    );

    // Break without clock-in.
    let brb = "command=%2Fbrb&user_id=U_SLACK_1&channel_id=C_ATTEND";
    let sig = signed("test-signing-secret", &ts, brb.as_bytes());
    let reply = slack_post(&app, &sig, &ts, brb).await;
    assert_eq!(reply.json["response_type"], "ephemeral");
    assert!(
        reply.json["text"].as_str().unwrap().contains("Start work"),
        "{}",
        reply.json
    );

    // Without an integration, even a correctly signed request is refused.
    app.write(|tx| {
        tx.execute("DELETE FROM integrations", [])?;
        Ok(())
    })
    .await;
    let sig = signed("test-signing-secret", &ts, form.as_bytes());
    assert_eq!(slack_post(&app, &sig, &ts, form).await.status, 401);
}

#[tokio::test]
async fn the_slack_connector_finds_a_person_by_email_and_sends_a_test_message() {
    let app = app().await;
    let boss = app.admin().await;
    let ann = app.member().await;
    let user_id = ann.user_id;
    let state = configure_slack(&app, &boss).await;
    *state.email.lock().unwrap() = Some(format!("{}@example.test", ann.username));

    // No slack_user_id yet: the connector calls users.info and matches the e-mail.
    let ts = now_unix(&app).await.to_string();
    let form = "command=%2Fin&user_id=U_NEW_SLACK&channel_id=C_ATTEND";
    let sig = signed("test-signing-secret", &ts, form.as_bytes());
    let reply = slack_post(&app, &sig, &ts, form).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["response_type"], "in_channel", "{}", reply.json);
    assert!(state.calls.lock().unwrap()[0].starts_with("users.info"));
    let linked: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT slack_user_id FROM users WHERE id = ?1",
                [user_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(linked.as_deref(), Some("U_NEW_SLACK"));
    // Clock out so the day is closed.
    let out_form = "command=%2Fout&user_id=U_NEW_SLACK&channel_id=C_ATTEND";
    let sig = signed("test-signing-secret", &ts, out_form.as_bytes());
    assert_eq!(
        slack_post(&app, &sig, &ts, out_form).await.json["response_type"],
        "in_channel"
    );

    // An unknown Slack user gets the not-linked message.
    *state.email.lock().unwrap() = None;
    let form = "command=%2Fin&user_id=U_UNKNOWN&channel_id=C_ATTEND";
    let sig = signed("test-signing-secret", &ts, form.as_bytes());
    let reply = slack_post(&app, &sig, &ts, form).await;
    assert_eq!(reply.json["response_type"], "ephemeral");
    assert!(reply.json["text"].as_str().unwrap().contains("not linked"));

    // The test message posts to chat.postMessage; a rate-limited reply gives ok false.
    state.calls.lock().unwrap().clear();
    let sent = boss
        .post("/api/integrations/slack-attendance/test", json!({}))
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    assert_eq!(sent.json["ok"], true, "{}", sent.json);
    assert!(state.calls.lock().unwrap()[0].starts_with("chat.postMessage"));
    *state.post_ok.lock().unwrap() = false;
    let limited = boss
        .post("/api/integrations/slack-attendance/test", json!({}))
        .await;
    assert_eq!(limited.json["ok"], false);
}

// ===========================================================================
// Settings and the area name
// ===========================================================================

#[tokio::test]
async fn the_belgium_settings_need_manage_settings() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(ann.get("/api/v1/settings/belgium").await.status, 403);
    let boss = app.admin().await;
    let page = boss.get("/api/v1/settings/belgium").await;
    assert_eq!(page.status, 200, "{}", page.json);
    assert_eq!(
        page.json,
        json!({"overwork_notes": true, "compliance_royal_decree_config": ""})
    );
    // A bad JSON value is still text; the merged config ignores it and keeps the defaults.
    boss.put(
        "/api/v1/settings/belgium",
        json!({"compliance_royal_decree_config": "not json"}),
    )
    .await;
    let overview = boss.get("/api/v1/belgium/compliance").await;
    assert_eq!(overview.json["royal_decree"]["version"], "pending-2026");
}

#[tokio::test]
async fn the_compliance_module_doors_carry_their_old_permissions_and_scopes() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(
        app.anonymous()
            .get("/api/v1/reports/labor-compliance")
            .await
            .status,
        401
    );
    let reports_key = app.api_key(&ann, &["read:reports"]).await;
    assert_eq!(
        reports_key
            .get("/api/v1/reports/labor-compliance")
            .await
            .status,
        200
    );
    assert_eq!(
        reports_key
            .get(
                "/api/v1/reports/labor-compliance/eu-wtd?start_date=2026-03-01&end_date=2026-03-08"
            )
            .await
            .status,
        200
    );
    let reports_key2 = app.api_key(&ann, &["read:time_entries"]).await;
    assert_eq!(
        reports_key2
            .get("/api/v1/reports/labor-compliance")
            .await
            .status,
        403
    );
    // The old /api/v1/geofences door needs read:time_entries.
    let geo = app.api_key(&ann, &["read:time_entries"]).await;
    assert_eq!(geo.get("/api/v1/geofences").await.status, 200);
    let nope = app.api_key(&ann, &["read:reports"]).await;
    assert_eq!(nope.get("/api/v1/geofences").await.status, 403);
    // The whole area has its name and exports its types.
    assert_eq!(twb_belgium::area().name, "belgium");
}

#[tokio::test]
async fn saving_the_belgium_preset_in_the_settings_applies_its_rules() {
    let app = app().await;
    let boss = app.admin().await;
    let saved = boss
        .put(
            "/api/v1/settings/time_entry",
            json!({
                "compliance_jurisdiction_preset": "belgium",
                "compliance_standard_daily_hours": 10,
                "compliance_standard_weekly_hours": 45,
                "compliance_enabled": false,
                "daily_hour_limit": 7
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let over = boss.get("/api/v1/belgium/compliance").await;
    assert_eq!(over.json["enabled"], true, "{}", over.json);
    assert_eq!(over.json["jurisdiction_preset"], "belgium");
    assert_eq!(over.json["standard_daily_hours"], 8);
    assert_eq!(over.json["standard_weekly_hours"], 38);
    assert_eq!(over.json["break_after_hours"], 6);
    assert_eq!(over.json["min_break_minutes"], 15);
    assert_eq!(over.json["min_daily_rest_hours"], 11);
    assert_eq!(over.json["retention_years"], 10);
    assert_eq!(over.json["require_workday_registration"], true);
    let page = boss.get("/api/v1/settings/time_entry").await;
    assert_eq!(page.json["daily_hour_limit"], 10);
    assert_eq!(page.json["weekly_hour_limit"], 48);

    // Any other preset saves what was sent.
    let saved = boss
        .put(
            "/api/v1/settings/time_entry",
            json!({
                "compliance_jurisdiction_preset": "custom",
                "compliance_standard_daily_hours": 7.5
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["compliance_standard_daily_hours"], 7.5);
    let over = boss.get("/api/v1/belgium/compliance").await;
    assert_eq!(over.json["jurisdiction_preset"], "custom");
    assert_eq!(over.json["standard_daily_hours"], 7.5);
}
