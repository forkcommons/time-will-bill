use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/workday";

async fn app() -> TestApp {
    TestApp::new(vec![twb_settings::area(), twb_workday::area()]).await
}

async fn start(who: &Client, body: Value) -> twb_core::testing::Reply {
    who.post(&format!("{BASE}/start"), body).await
}

async fn end(who: &Client, body: Value) -> twb_core::testing::Reply {
    who.post(&format!("{BASE}/end"), body).await
}

async fn history(who: &Client) -> Value {
    let reply = who.get(&format!("{BASE}/history")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    reply.json
}

#[tokio::test]
async fn a_workday_starts_ends_and_sums_the_day() {
    let app = app().await;
    let ann = app.member().await;
    let started = start(&ann, json!({"notes": "  Morning shift  "})).await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["success"], true);
    assert_eq!(started.json["message"], "Workday started");
    let session = &started.json["data"]["session"];
    assert_eq!(session["start_time"], "2026-03-04T10:00:00Z");
    assert_eq!(session["end_time"], Value::Null);
    assert_eq!(session["duration_seconds"], Value::Null);
    assert_eq!(session["is_active"], true);
    assert_eq!(session["notes"], "Morning shift");
    assert_eq!(session["source"], "mobile");
    assert_eq!(session["auto_closed"], false);

    let status = ann.get(&format!("{BASE}/status")).await;
    assert_eq!(status.json["success"], true);
    assert_eq!(status.json["data"]["active"], true);
    assert_eq!(status.json["data"]["session"]["id"], session["id"]);

    app.set_now("2026-03-04T12:30:00Z");
    let compliance = ann.get(&format!("{BASE}/compliance")).await;
    assert_eq!(compliance.json["work_active"], true);
    assert_eq!(compliance.json["active"], true);
    assert_eq!(compliance.json["break_active"], false);
    assert_eq!(
        compliance.json["legacy_session"]["current_duration_seconds"],
        9000
    );
    assert_eq!(
        compliance.json["legacy_session"]["duration_formatted"],
        "2h 30m"
    );
    assert_eq!(compliance.json["today"]["status"], "present");
    assert_eq!(
        compliance.json["today"]["work_periods"][0]["is_active"],
        true
    );

    let ended = end(&ann, json!({"notes": "Done"})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);
    assert_eq!(ended.json["message"], "Workday ended");
    let session = &ended.json["data"]["session"];
    assert_eq!(session["end_time"], "2026-03-04T12:30:00Z");
    assert_eq!(session["duration_seconds"], 9000);
    assert_eq!(session["duration_formatted"], "2h 30m");
    assert_eq!(session["is_active"], false);
    assert_eq!(session["notes"], "Morning shift\nDone");

    let status = ann.get(&format!("{BASE}/status")).await;
    assert_eq!(status.json["data"]["active"], false);
    assert_eq!(status.json["data"]["session"], Value::Null);

    let page = history(&ann).await;
    assert_eq!(page["total"], 1);
    let day = &page["records"][0];
    assert_eq!(day["work_date"], "2026-03-04");
    assert_eq!(day["status"], "present");
    assert_eq!(day["total_work_seconds"], 9000);
    assert_eq!(day["total_work_hours"], 2.5);
    assert_eq!(day["total_break_seconds"], 0);
    assert_eq!(day["work_periods"].as_array().unwrap().len(), 1);
    assert_eq!(day["work_periods"][0]["duration_seconds"], 9000);
    assert_eq!(day["work_periods"][0]["source"], "mobile");
    assert_eq!(day["work_periods"][0]["is_active"], false);
    assert_eq!(day["work_periods"][0]["notes"], "Morning shift\nDone");

    // The day totals and warnings are in the compliance settings.
    assert_eq!(page["compliance"]["standard_daily_hours"], 8);
    assert_eq!(page["compliance"]["min_break_minutes"], 15);
    // 2.5 hours is below the daily limit and needs no break.
    assert_eq!(day["warnings"], json!([]));
}

#[tokio::test]
async fn a_second_workday_cannot_start_while_one_is_open() {
    let app = app().await;
    let ann = app.member().await;
    assert_eq!(start(&ann, json!({})).await.status, 200);
    let again = start(&ann, json!({})).await;
    assert_eq!(again.status, 400, "{}", again.json);
    assert_eq!(again.json["code"], "workday_already_active");
    assert_eq!(
        again.json["error"],
        "You already have an active workday session. End it before starting a new one."
    );
    assert_eq!(end(&ann, json!({})).await.status, 200);
    let twice = end(&ann, json!({})).await;
    assert_eq!(twice.status, 400, "{}", twice.json);
    assert_eq!(twice.json["code"], "no_active_workday");
    assert_eq!(twice.json["error"], "No active workday session");
}

#[tokio::test]
async fn a_break_is_taken_inside_the_workday() {
    let app = app().await;
    let ann = app.member().await;
    let none = ann.post(&format!("{BASE}/break/start"), json!({})).await;
    assert_eq!(none.status, 400, "{}", none.json);
    assert_eq!(none.json["code"], "no_active_workday");
    assert_eq!(none.json["error"], "Start work before taking a break");

    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-04T10:30:00Z");
    let started = ann
        .post(
            &format!("{BASE}/break/start"),
            json!({"break_type": "meal"}),
        )
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    assert_eq!(started.json["message"], "Break started");
    assert_eq!(started.json["break"]["break_type"], "meal");
    assert_eq!(started.json["break"]["is_active"], true);

    let active = ann.get(&format!("{BASE}/compliance")).await;
    assert_eq!(active.json["break_active"], true);
    assert_eq!(active.json["break"]["id"], started.json["break"]["id"]);

    let twice = ann.post(&format!("{BASE}/break/start"), json!({})).await;
    assert_eq!(twice.status, 400);
    assert_eq!(twice.json["code"], "break_already_active");

    app.set_now("2026-03-04T11:00:00Z");
    let ended = ann.post(&format!("{BASE}/break/end"), json!({})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);
    assert_eq!(ended.json["message"], "Break ended");
    assert_eq!(ended.json["break"]["duration_seconds"], 1800);
    let again = ann.post(&format!("{BASE}/break/end"), json!({})).await;
    assert_eq!(again.status, 400);
    assert_eq!(again.json["code"], "no_active_break");

    app.set_now("2026-03-04T12:00:00Z");
    assert_eq!(end(&ann, json!({})).await.status, 200);
    let page = history(&ann).await;
    let day = &page["records"][0];
    assert_eq!(day["total_work_seconds"], 7200);
    assert_eq!(day["total_break_seconds"], 1800);
    assert_eq!(day["total_break_hours"], 0.5);
    assert_eq!(day["breaks"].as_array().unwrap().len(), 1);
    assert_eq!(day["breaks"][0]["break_type"], "meal");
    assert_eq!(day["breaks"][0]["is_auto_break"], false);
}

#[tokio::test]
async fn an_auto_break_is_taken_off_after_six_hours_without_a_break() {
    let app = app().await;
    app.write(|tx| {
        tx.set_setting("auto_break_enabled", "true")?;
        tx.set_setting("auto_break_after_hours", "6")?;
        tx.set_setting("auto_break_duration_minutes", "30")
    })
    .await;
    let ann = app.member().await;
    app.set_now("2026-03-04T08:00:00Z");
    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-04T16:00:00Z");
    let ended = end(&ann, json!({})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);
    let page = history(&ann).await;
    let day = &page["records"][0];
    assert_eq!(day["total_work_seconds"], 8 * 3600);
    assert_eq!(day["total_break_seconds"], 1800);
    assert_eq!(day["breaks"].as_array().unwrap().len(), 1);
    assert_eq!(day["breaks"][0]["is_auto_break"], true);
    assert_eq!(day["breaks"][0]["break_type"], "rest");
    assert_eq!(day["breaks"][0]["start_time"], "2026-03-04T14:00:00Z");
    assert_eq!(day["breaks"][0]["end_time"], "2026-03-04T14:30:00Z");
}

#[tokio::test]
async fn a_leave_time_must_be_after_the_start_and_not_in_the_future() {
    let app = app().await;
    let ann = app.member().await;
    app.set_now("2026-03-04T08:00:00Z");
    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-04T17:00:00Z");

    let bad = end(&ann, json!({"end_time": "nonsense"})).await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert_eq!(bad.json["code"], "invalid_end_time");
    assert_eq!(bad.json["error"], "Invalid leave time");

    let before = end(&ann, json!({"end_time": "2026-03-04T07:00:00"})).await;
    assert_eq!(before.status, 400);
    assert_eq!(before.json["code"], "invalid_end_time");
    assert_eq!(
        before.json["error"],
        "Leave time must be after workday start"
    );

    let future = end(&ann, json!({"at_time": "2026-03-04T18:00:00"})).await;
    assert_eq!(future.status, 400);
    assert_eq!(future.json["error"], "Leave time cannot be in the future");

    // A datetime-local wall clock of the person (UTC in the test).
    let ended = end(&ann, json!({"end_time": "2026-03-04T16:00"})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);
    let session = &ended.json["data"]["session"];
    assert_eq!(session["end_time"], "2026-03-04T16:00:00Z");
    assert_eq!(session["duration_seconds"], 8 * 3600);
    assert_eq!(session["duration_formatted"], "8h 0m");
}

#[tokio::test]
async fn an_auto_closed_session_is_confirmed_or_corrected() {
    let app = app().await;
    let ann = app.member().await;
    // First day: auto-closed after 18 hours and accepted as it is.
    app.set_now("2026-03-04T08:00:00Z");
    let first = start(&ann, json!({})).await;
    let first_id = first.json["data"]["session"]["id"].as_i64().unwrap();
    app.set_now("2026-03-05T10:00:00Z");
    app.run_job("check_working_time_limits").await;
    let widget = ann.get(&format!("{BASE}/widget")).await;
    assert_eq!(widget.status, 200, "{}", widget.json);
    assert_eq!(widget.json["auto_closed_session"]["id"], first_id);
    assert_eq!(widget.json["auto_closed_session"]["auto_closed"], true);
    assert_eq!(
        widget.json["auto_closed_session"]["end_time"],
        "2026-03-05T02:00:00Z"
    );
    assert_eq!(
        widget.json["auto_closed_suggested_leave_time"],
        "2026-03-04T17:00"
    );
    assert_eq!(
        widget.json["auto_closed_max_leave_time"],
        "2026-03-05T02:00"
    );

    let kept = ann
        .post(
            &format!("{BASE}/auto-closed/{first_id}/resolve"),
            json!({"keep": true}),
        )
        .await;
    assert_eq!(kept.status, 200, "{}", kept.json);
    assert_eq!(kept.json["message"], "Recorded time accepted");
    assert_eq!(kept.json["data"]["applied"], true);
    assert_eq!(kept.json["data"]["pending_review"], false);
    assert_eq!(kept.json["data"]["already_resolved"], false);
    assert_eq!(
        kept.json["data"]["session"]["auto_close_confirmed_at"],
        "2026-03-05T10:00:00Z"
    );
    assert_eq!(kept.json["data"]["session"]["duration_seconds"], 18 * 3600);

    let again = ann
        .post(
            &format!("{BASE}/auto-closed/{first_id}/resolve"),
            json!({"keep": "1"}),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.json);
    assert_eq!(
        again.json["message"],
        "Auto-closed session already resolved"
    );
    assert_eq!(again.json["data"]["already_resolved"], true);
    assert_eq!(again.json["data"]["applied"], false);

    // Second day: corrected to 20:00 of the same day.
    app.set_now("2026-03-06T08:00:00Z");
    let second = start(&ann, json!({})).await;
    let second_id = second.json["data"]["session"]["id"].as_i64().unwrap();
    app.set_now("2026-03-07T10:00:00Z");
    app.run_job("check_working_time_limits").await;

    let too_late = ann
        .post(
            &format!("{BASE}/auto-closed/{second_id}/resolve"),
            json!({"end_time": "2026-03-07T03:00:00"}),
        )
        .await;
    assert_eq!(too_late.status, 400, "{}", too_late.json);
    assert_eq!(too_late.json["code"], "invalid_end_time");
    assert_eq!(
        too_late.json["error"],
        "Leave time cannot be later than the auto-closed end time"
    );

    let missing = ann
        .post(
            &format!("{BASE}/auto-closed/{second_id}/resolve"),
            json!({}),
        )
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(missing.json["code"], "missing_end_time");

    let corrected = ann
        .post(
            &format!("{BASE}/auto-closed/{second_id}/resolve"),
            json!({"end_time": "2026-03-06T20:00:00", "reason": "Went home early"}),
        )
        .await;
    assert_eq!(corrected.status, 200, "{}", corrected.json);
    assert_eq!(corrected.json["message"], "Leave time corrected");
    assert_eq!(corrected.json["data"]["applied"], true);
    let session = &corrected.json["data"]["session"];
    assert_eq!(session["end_time"], "2026-03-06T20:00:00Z");
    assert_eq!(session["duration_seconds"], 12 * 3600);
    assert!(
        session["notes"]
            .as_str()
            .unwrap()
            .contains("Auto-close corrected by user (leave: 2026-03-06T20:00:00Z)")
    );

    let page = history(&ann).await;
    let day = page["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["work_date"] == "2026-03-06")
        .unwrap();
    assert_eq!(day["total_work_seconds"], 12 * 3600);
    assert_eq!(day["work_periods"][0]["end_time"], "2026-03-06T20:00:00Z");
    // The applied correction is in the person's list.
    let applied = page["my_corrections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["status"] == "applied")
        .unwrap();
    assert_eq!(applied["reason"], "Went home early");
    assert_eq!(applied["entity_type"], "AttendanceWorkPeriod");
    assert_eq!(
        applied["corrected_values"]["end_time"],
        "2026-03-06T20:00:00Z"
    );
}

#[tokio::test]
async fn an_auto_closed_session_on_a_locked_day_waits_for_the_admin() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    app.set_now("2026-03-04T08:00:00Z");
    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-05T10:00:00Z");
    app.run_job("check_working_time_limits").await;
    let widget = ann.get(&format!("{BASE}/widget")).await;
    let session_id = widget.json["auto_closed_session"]["id"].as_i64().unwrap();
    // Lock the attendance day (a closed timesheet or a locked record).
    let uid = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE daily_attendance_records SET locked_at = ?1 WHERE user_id = ?2 AND work_date = '2026-03-04'",
            params![tx.now(), uid],
        )?;
        Ok(())
    })
    .await;

    let locked = ann
        .post(
            &format!("{BASE}/auto-closed/{session_id}/resolve"),
            json!({"end_time": "2026-03-04T17:00:00"}),
        )
        .await;
    assert_eq!(locked.status, 200, "{}", locked.json);
    assert_eq!(
        locked.json["message"],
        "Correction submitted for admin review"
    );
    assert_eq!(locked.json["data"]["pending_review"], true);
    assert_eq!(locked.json["data"]["applied"], false);
    assert!(locked.json["data"]["session"]["auto_close_confirmed_at"].is_string());
    assert!(
        locked.json["data"]["session"]["notes"]
            .as_str()
            .unwrap()
            .contains("Auto-close correction submitted for review")
    );

    let pending = boss.get(&format!("{BASE}/corrections")).await;
    assert_eq!(pending.status, 200, "{}", pending.json);
    assert_eq!(pending.json["total"], 1);
    assert_eq!(
        pending.json["items"][0]["entity_type"],
        "AttendanceWorkPeriod"
    );
    assert_eq!(pending.json["items"][0]["work_date"], "2026-03-04");

    let reviewed = boss
        .post(
            &format!(
                "{BASE}/corrections/{}/review",
                pending.json["items"][0]["id"]
            ),
            json!({"approve": true}),
        )
        .await;
    assert_eq!(reviewed.status, 200, "{}", reviewed.json);
    assert_eq!(reviewed.json["applied"], true);
    let page = history(&ann).await;
    let day = &page["records"][0];
    assert_eq!(day["total_work_seconds"], 9 * 3600);
    assert_eq!(day["work_periods"][0]["end_time"], "2026-03-04T17:00:00Z");
}

#[tokio::test]
async fn a_correction_request_waits_for_an_admin() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.admin().await;
    app.set_now("2026-03-04T08:00:00Z");
    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-04T10:00:00Z");
    assert_eq!(end(&ann, json!({})).await.status, 200);
    let page = history(&ann).await;
    let day = &page["records"][0];
    let day_id = ann.get(&format!("{BASE}/compliance")).await.json["today"]["id"]
        .as_i64()
        .unwrap();
    let period_id = day["work_periods"][0]["id"].as_i64().unwrap();

    let no_reason = ann
        .post(
            &format!("{BASE}/corrections/request"),
            json!({"entity_type": "AttendanceWorkPeriod", "attendance_day_id": day_id, "entity_id": period_id, "start_time": "2026-03-04T08:30"}),
        )
        .await;
    assert_eq!(no_reason.status, 400, "{}", no_reason.json);
    assert_eq!(
        no_reason.json["error"],
        "A reason is required for corrections"
    );

    let other = bob
        .post(
            &format!("{BASE}/corrections/request"),
            json!({"entity_type": "AttendanceWorkPeriod", "attendance_day_id": day_id, "entity_id": period_id, "start_time": "2026-03-04T08:30", "reason": "Not mine"}),
        )
        .await;
    assert_eq!(other.status, 400, "{}", other.json);
    assert_eq!(
        other.json["error"],
        "You can only request corrections for your own attendance"
    );

    let requested = ann
        .post(
            &format!("{BASE}/corrections/request"),
            json!({
                "entity_type": "AttendanceWorkPeriod",
                "attendance_day_id": day_id,
                "entity_id": period_id,
                "start_time": "2026-03-04T08:30",
                "end_time": "2026-03-04T10:00",
                "reason": "Forgot to clock in at the right time"
            }),
        )
        .await;
    assert_eq!(requested.status, 200, "{}", requested.json);
    assert_eq!(
        requested.json["message"],
        "Correction request submitted for review"
    );
    let correction_id = requested.json["correction"]["id"].as_i64().unwrap();
    assert_eq!(requested.json["correction"]["status"], "pending");
    assert_eq!(
        requested.json["correction"]["original_values"]["start_time"],
        "2026-03-04T08:00:00Z"
    );

    assert_eq!(bob.get(&format!("{BASE}/corrections")).await.status, 403);
    let pending = boss.get(&format!("{BASE}/corrections")).await;
    assert_eq!(pending.json["total"], 1);
    let item = &pending.json["items"][0];
    assert_eq!(item["work_date"], "2026-03-04");
    assert_eq!(item["requester_username"], ann.username);
    assert_eq!(item["change_summary"]["start_time"], "2026-03-04T08:30:00Z");
    assert_eq!(item["change_summary"]["end_time"], "2026-03-04T10:00:00Z");

    let no_decision = boss
        .post(
            &format!("{BASE}/corrections/{correction_id}/review"),
            json!({"review_comment": "ok"}),
        )
        .await;
    assert_eq!(no_decision.status, 400, "{}", no_decision.json);
    assert_eq!(no_decision.json["error"], "Please choose Approve or Reject");

    let approved = boss
        .post(
            &format!("{BASE}/corrections/{correction_id}/review"),
            json!({"approve": "1", "review_comment": "Fine"}),
        )
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(approved.json["message"], "Correction approved and applied");
    assert_eq!(approved.json["applied"], true);
    assert_eq!(approved.json["correction"]["status"], "applied");
    assert_eq!(approved.json["correction"]["reviewed_by"], boss.user_id);
    assert_eq!(approved.json["correction"]["review_comment"], "Fine");

    let page = history(&ann).await;
    let day = &page["records"][0];
    assert_eq!(day["work_periods"][0]["start_time"], "2026-03-04T08:30:00Z");
    assert_eq!(day["work_periods"][0]["duration_seconds"], 5400);
    assert_eq!(day["total_work_seconds"], 5400);

    // A missing work period on another day: rejected by the admin.
    let missing = ann
        .post(
            &format!("{BASE}/corrections/request"),
            json!({
                "entity_type": "AddWorkPeriod",
                "work_date": "2026-03-05",
                "start_time": "2026-03-05T09:00",
                "end_time": "2026-03-05T12:00",
                "reason": "Forgot to press Start Workday"
            }),
        )
        .await;
    assert_eq!(missing.status, 200, "{}", missing.json);
    let add_id = missing.json["correction"]["id"].as_i64().unwrap();
    assert_eq!(missing.json["correction"]["entity_type"], "AddWorkPeriod");
    assert_eq!(missing.json["correction"]["entity_id"], 0);

    let rejected = boss
        .post(
            &format!("{BASE}/corrections/{add_id}/review"),
            json!({"action": "reject", "review_comment": "No"}),
        )
        .await;
    assert_eq!(rejected.status, 200, "{}", rejected.json);
    assert_eq!(rejected.json["message"], "Correction rejected");
    assert_eq!(rejected.json["applied"], false);
    assert_eq!(rejected.json["correction"]["status"], "rejected");
    let page = history(&ann).await;
    assert_eq!(page["records"].as_array().unwrap().len(), 1);
    let reviewed_again = boss
        .post(
            &format!("{BASE}/corrections/{add_id}/review"),
            json!({"reject": true}),
        )
        .await;
    assert_eq!(reviewed_again.status, 409, "{}", reviewed_again.json);
}

#[tokio::test]
async fn a_locked_day_refuses_changes() {
    let app = app().await;
    let ann = app.member().await;
    let uid = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO daily_attendance_records (user_id, work_date, status, locked_at, locked_by, created_at, updated_at)
             VALUES (?1, '2026-03-04', 'present', ?2, ?1, ?2, ?2)",
            params![uid, now],
        )?;
        Ok(())
    })
    .await;
    let refused = start(&ann, json!({})).await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    assert_eq!(refused.json["code"], "attendance_locked");
    assert_eq!(
        refused.json["error"],
        "Attendance record is locked for this date"
    );

    let missing = ann
        .post(
            &format!("{BASE}/corrections/request"),
            json!({"entity_type": "AddWorkPeriod", "work_date": "2026-03-04", "start_time": "2026-03-04T09:00", "reason": "Late"}),
        )
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert_eq!(
        missing.json["error"],
        "Attendance record is locked for this date"
    );
}

#[tokio::test]
async fn a_closed_timesheet_period_locks_the_day() {
    let app = app().await;
    let ann = app.member().await;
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
    let refused = start(&ann, json!({})).await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    assert_eq!(refused.json["code"], "attendance_locked");
}

#[tokio::test]
async fn a_working_time_violation_is_created_and_justified() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.admin().await;
    app.write(|tx| {
        tx.set_setting("app_base_url", "https://time.example.test")?;
        Ok(())
    })
    .await;
    app.set_now("2026-03-04T08:00:00Z");
    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-04T19:00:00Z");
    assert_eq!(end(&ann, json!({})).await.status, 200);
    app.run_job("check_working_time_limits").await;

    let mine = ann.get(&format!("{BASE}/violations")).await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    assert_eq!(mine.json["total"], 1);
    let violation = &mine.json["items"][0];
    assert_eq!(violation["period_type"], "daily");
    assert_eq!(violation["period_start"], "2026-03-04");
    assert_eq!(violation["period_end"], "2026-03-04");
    assert_eq!(violation["limit_hours"], 10);
    assert_eq!(violation["actual_hours"], 11);
    assert_eq!(violation["hours_over"], 1);
    assert_eq!(violation["status"], "pending");
    assert!(violation["notified_at"].is_string());
    let id = violation["id"].as_i64().unwrap();

    let mails = app.mails().await;
    let mail = mails
        .iter()
        .find(|m| m.subject == "Working time limit exceeded (daily)")
        .expect("the limit mail");
    assert_eq!(
        mail.to,
        vec![format!(
            "member{}@example.test",
            ann.username.trim_start_matches("member")
        )]
    );
    assert!(mail.text.contains("Period: 2026-03-04 to 2026-03-04"));
    assert!(mail.text.contains("Limit: 10.0 hours"));
    assert!(mail.text.contains("Over by: 1.0 hours"));
    assert!(mail.text.contains(&format!(
        "https://time.example.test/working-time/violations/{id}"
    )));

    assert_eq!(
        bob.get(&format!("{BASE}/violations/{id}")).await.status,
        404
    );
    assert_eq!(
        ann.get(&format!("{BASE}/violations/{id}")).await.status,
        200
    );
    let empty = ann
        .post(
            &format!("{BASE}/violations/{id}/justify"),
            json!({"justification": "  "}),
        )
        .await;
    assert_eq!(empty.status, 400, "{}", empty.json);
    assert_eq!(
        empty.json["fields"]["justification"],
        "Justification is required"
    );

    let submitted = ann
        .post(
            &format!("{BASE}/violations/{id}/justify"),
            json!({"justification": "  Client release night  "}),
        )
        .await;
    assert_eq!(submitted.status, 200, "{}", submitted.json);
    assert_eq!(submitted.json["message"], "Justification submitted");
    assert_eq!(submitted.json["violation"]["status"], "submitted");
    assert_eq!(
        submitted.json["violation"]["justification"],
        "Client release night"
    );

    assert_eq!(
        ann.get(&format!("{BASE}/admin/violations")).await.status,
        403
    );
    assert_eq!(
        ann.post(
            &format!("{BASE}/admin/violations/{id}/acknowledge"),
            json!({})
        )
        .await
        .status,
        403
    );
    let pending = boss.get(&format!("{BASE}/admin/violations")).await;
    assert_eq!(pending.status, 200, "{}", pending.json);
    assert_eq!(pending.json["status"], "submitted");
    assert_eq!(pending.json["total"], 1);
    assert_eq!(pending.json["items"][0]["id"], id);
    assert_eq!(
        pending.json["items"][0]["justification"],
        "Client release night"
    );
    assert!(pending.json["items"][0]["user_name"].is_string());

    let all = boss
        .get(&format!("{BASE}/admin/violations?status=all"))
        .await;
    assert_eq!(all.json["total"], 1);
    let acknowledged = boss
        .post(
            &format!("{BASE}/admin/violations/{id}/acknowledge"),
            json!({}),
        )
        .await;
    assert_eq!(acknowledged.status, 200, "{}", acknowledged.json);
    assert_eq!(acknowledged.json["message"], "Violation acknowledged");
    assert_eq!(acknowledged.json["violation"]["status"], "acknowledged");
    assert_eq!(
        acknowledged.json["violation"]["acknowledged_by_user_id"],
        boss.user_id
    );
    assert_eq!(
        boss.get(&format!("{BASE}/admin/violations")).await.json["total"],
        0
    );
    let mine = ann.get(&format!("{BASE}/violations")).await;
    assert_eq!(mine.json["total"], 0);
}

#[tokio::test]
async fn the_missed_clock_in_reminder_mails_once_a_day() {
    let app = app().await;
    let ann = app.member().await;
    let uid = ann.user_id;
    app.write(move |tx| {
        tx.set_setting("app_base_url", "https://time.example.test")?;
        tx.set_person_setting(uid, "notification_missed_clock_in", "true")?;
        Ok(())
    })
    .await;
    // Wednesday 09:30 in the office zone.
    app.set_now("2026-03-04T09:30:00Z");
    app.run_job("process_missed_clock_in").await;
    let mails = app.mails().await;
    let sent: Vec<_> = mails
        .iter()
        .filter(|m| m.subject == "Reminder: start your workday")
        .collect();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0]
            .text
            .contains("You have not started your workday yet.")
    );
    assert!(
        sent[0]
            .text
            .contains("Dashboard: https://time.example.test/")
    );
    assert!(sent[0].text.contains(
        "Attendance history (request a correction if needed): https://time.example.test/workday"
    ));
    assert!(sent[0].html.is_some());

    // The second run in the same slot sends nothing.
    app.run_job("process_missed_clock_in").await;
    assert_eq!(
        app.mails()
            .await
            .iter()
            .filter(|m| m.subject == "Reminder: start your workday")
            .count(),
        1
    );

    // Saturday: no reminder.
    app.set_now("2026-03-07T09:35:00Z");
    app.run_job("process_missed_clock_in").await;
    assert_eq!(
        app.mails()
            .await
            .iter()
            .filter(|m| m.subject == "Reminder: start your workday")
            .count(),
        1
    );

    // Monday: a started workday means no reminder.
    app.set_now("2026-03-09T08:00:00Z");
    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-09T09:35:00Z");
    app.run_job("process_missed_clock_in").await;
    assert_eq!(
        app.mails()
            .await
            .iter()
            .filter(|m| m.subject == "Reminder: start your workday")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_holiday_or_approved_time_off_skips_the_missed_clock_in_reminder() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let (ann_id, bob_id) = (ann.user_id, bob.user_id);
    app.write(move |tx| {
        let now = tx.now();
        tx.set_person_setting(ann_id, "notification_missed_clock_in", "true")?;
        tx.set_person_setting(bob_id, "notification_missed_clock_in", "true")?;
        tx.execute(
            "INSERT INTO leave_types (name, code, created_at, updated_at) VALUES ('Holiday', 'HOL', ?1, ?1)",
            [now],
        )?;
        let leave_type_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04', '2026-03-04', 'approved', ?3, ?3)",
            params![bob_id, leave_type_id, now],
        )?;
        tx.execute(
            "INSERT INTO company_holidays (name, start_date, end_date, enabled, created_at, updated_at)
             VALUES ('Office day', '2026-03-05', '2026-03-05', 1, ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    // Ann is off on a holiday; Bob has approved time off the day before.
    app.set_now("2026-03-05T09:30:00Z");
    app.run_job("process_missed_clock_in").await;
    assert_eq!(
        app.mails()
            .await
            .iter()
            .filter(|m| m.subject == "Reminder: start your workday")
            .count(),
        0
    );
}

#[tokio::test]
async fn a_geofence_warns_or_blocks_a_clock_in() {
    let app = app().await;
    let ann = app.member().await;
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO geofences (name, lat, lng, radius_m, is_active, policy, created_at, updated_at)
             VALUES ('Main site', 0.0, 0.0, 100.0, 1, 'warn', ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    // About 111 metres north: outside the 100 metre radius.
    let warned = start(&ann, json!({"latitude": 0.001, "longitude": 0.0})).await;
    assert_eq!(warned.status, 200, "{}", warned.json);
    let geofence = &warned.json["data"]["geofence"];
    assert_eq!(geofence["action"], "warn");
    assert_eq!(geofence["status"], "outside");
    assert_eq!(geofence["violation"]["nearest_geofence_name"], "Main site");
    assert_eq!(geofence["message"], "You are 111 m outside Main site.");
    let session = &warned.json["data"]["session"];
    assert_eq!(session["latitude"], 0.001);
    assert_eq!(session["geofence_status"], "outside");
    assert_eq!(end(&ann, json!({})).await.status, 200);

    // A blocking policy refuses the next clock-in outside the fence.
    app.write(|tx| {
        tx.execute(
            "UPDATE geofences SET policy = 'block' WHERE name = 'Main site'",
            [],
        )?;
        Ok(())
    })
    .await;
    let blocked = start(&ann, json!({"latitude": 0.001, "longitude": 0.0})).await;
    assert_eq!(blocked.status, 403, "{}", blocked.json);
    assert_eq!(blocked.json["code"], "geofence_blocked");
    assert_eq!(blocked.json["details"]["action"], "block");

    // No location with a blocking fence is refused too.
    let missing = start(&ann, json!({})).await;
    assert_eq!(missing.status, 403, "{}", missing.json);
    assert_eq!(
        missing.json["error"],
        "Location is required for geofenced attendance."
    );

    // Inside the fence the clock-in is allowed.
    let inside = start(&ann, json!({"latitude": 0.0001, "longitude": 0.0001})).await;
    assert_eq!(inside.status, 200, "{}", inside.json);
    assert_eq!(inside.json["data"]["geofence"], Value::Null);
    assert_eq!(inside.json["data"]["session"]["geofence_status"], "inside");
    assert!(inside.json["data"]["session"]["geofence_id"].is_number());

    // Clocking out outside the fence is blocked.
    let blocked_end = end(&ann, json!({"latitude": 0.001, "longitude": 0.0})).await;
    assert_eq!(blocked_end.status, 403, "{}", blocked_end.json);
    assert_eq!(blocked_end.json["code"], "geofence_blocked");
    assert_eq!(
        blocked_end.json["error"],
        "You are 111 m outside Main site."
    );
    // Clocking out without a location is blocked with the missing-location text.
    let missing_end = end(&ann, json!({})).await;
    assert_eq!(missing_end.status, 403);
    assert_eq!(
        missing_end.json["error"],
        "Location is required for geofenced attendance."
    );
    // Inside the fence the clock-out works.
    let ended = end(&ann, json!({"latitude": 0.0, "longitude": 0.0})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);
}

#[tokio::test]
async fn the_widget_shows_an_overnight_session_and_the_hours() {
    let app = app().await;
    let ann = app.member().await;
    app.set_now("2026-03-04T22:00:00Z");
    assert_eq!(start(&ann, json!({})).await.status, 200);
    app.set_now("2026-03-05T08:00:00Z");
    let widget = ann.get(&format!("{BASE}/widget")).await;
    assert_eq!(widget.status, 200, "{}", widget.json);
    assert_eq!(widget.json["work_active"], true);
    assert_eq!(widget.json["break_active"], false);
    assert_eq!(widget.json["overnight_open_workday"], true);
    assert_eq!(widget.json["suggested_leave_time"], "2026-03-04T23:00");
    assert_eq!(widget.json["auto_closed_session"], Value::Null);
    // Today's share of the open session: 00:00 to 08:00.
    assert_eq!(widget.json["workday_today_hours"], 8);
    assert_eq!(widget.json["today_hours"], 0);
    assert_eq!(
        widget.json["active_session"]["duration_formatted"],
        "10h 0m"
    );
}

#[tokio::test]
async fn a_switched_off_module_refuses_the_doors() {
    let app = app().await;
    let ann = app.member().await;
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["workday"]"#))
        .await;
    let reply = ann.get(&format!("{BASE}/status")).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    assert_eq!(reply.json["code"], "module_disabled");
    assert_eq!(
        app.anonymous().get(&format!("{BASE}/status")).await.status,
        401
    );
}

#[tokio::test]
async fn an_api_key_needs_the_time_entry_scopes() {
    let app = app().await;
    let ann = app.member().await;
    let reader = app.api_key(&ann, &["read:time_entries"]).await;
    assert_eq!(reader.get(&format!("{BASE}/status")).await.status, 200);
    assert_eq!(reader.get(&format!("{BASE}/widget")).await.status, 403);
    assert_eq!(
        reader
            .post(&format!("{BASE}/start"), json!({}))
            .await
            .status,
        403
    );
    let writer = app.api_key(&ann, &["write:time_entries"]).await;
    assert_eq!(
        writer
            .post(&format!("{BASE}/start"), json!({}))
            .await
            .status,
        200
    );
    assert_eq!(
        writer.post(&format!("{BASE}/end"), json!({})).await.status,
        200
    );
}

#[tokio::test]
async fn the_break_rules_and_reminders_are_settings_of_the_office_and_the_person() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let page = "/api/v1/settings/workday";
    assert_eq!(
        ann.get(page).await.json,
        json!({
            "smart_notify_break_reminder": false,
            "smart_notify_break_interval_minutes": 60,
            "smart_notify_missed_clock_in": false,
            "smart_notify_missed_clock_in_at": "",
            "notification_missed_clock_in": false
        })
    );
    let saved = ann
        .put(
            page,
            json!({
                "notification_missed_clock_in": true,
                "smart_notify_missed_clock_in_at": "08:15",
                "smart_notify_break_interval_minutes": 30
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["notification_missed_clock_in"], true);
    assert_eq!(saved.json["smart_notify_missed_clock_in_at"], "08:15");
    assert_eq!(saved.json["smart_notify_break_interval_minutes"], 30);

    let office = "/api/v1/settings/workday_breaks";
    assert_eq!(ann.get(office).await.status, 403);
    assert_eq!(
        boss.get(office).await.json,
        json!({
            "break_after_hours_1": 6,
            "break_minutes_1": 30,
            "break_after_hours_2": 9,
            "break_minutes_2": 45
        })
    );
    let changed = boss
        .put(
            office,
            json!({"break_after_hours_1": "6.5", "break_minutes_1": 45}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["break_after_hours_1"], 6.5);
    assert_eq!(changed.json["break_minutes_1"], 45);
}

#[tokio::test]
async fn a_member_cannot_review_another_persons_attendance() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let bob_id = bob.user_id;
    let ann_id = ann.user_id;
    let day_id = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO daily_attendance_records (user_id, work_date, status, created_at, updated_at)
                 VALUES (?1, '2026-03-04', 'present', ?2, ?2)",
                params![ann_id, now],
            )?;
            let day_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO attendance_work_periods (attendance_day_id, user_id, start_time, end_time, duration_seconds, source, auto_closed, created_at, updated_at)
                 VALUES (?1, ?2, '2026-03-04T08:00:00Z', '2026-03-04T09:00:00Z', 3600, 'manual', 0, ?3, ?3)",
                params![day_id, ann_id, now],
            )?;
            let period_id = tx.last_insert_rowid();
            let _ = bob_id;
            Ok((day_id, period_id))
        })
        .await;
    let (day_id, period_id) = day_id;

    // Bob may not ask for a change on Ann's day, nor review corrections.
    let refused = bob
        .post(
            &format!("{BASE}/corrections/request"),
            json!({
                "entity_type": "AttendanceWorkPeriod",
                "attendance_day_id": day_id,
                "entity_id": period_id,
                "start_time": "2026-03-04T08:30",
                "reason": "Test"
            }),
        )
        .await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    assert_eq!(
        refused.json["error"],
        "You can only request corrections for your own attendance"
    );
    assert_eq!(bob.get(&format!("{BASE}/corrections")).await.status, 403);
    assert_eq!(
        bob.post(
            &format!("{BASE}/corrections/1/review"),
            json!({"approve": true})
        )
        .await
        .status,
        403
    );
    // An admin may ask for a change on Ann's day.
    let boss = app.admin().await;
    let allowed = boss
        .post(
            &format!("{BASE}/corrections/request"),
            json!({
                "entity_type": "AttendanceWorkPeriod",
                "attendance_day_id": day_id,
                "entity_id": period_id,
                "start_time": "2026-03-04T08:30",
                "reason": "Admin fix"
            }),
        )
        .await;
    assert_eq!(allowed.status, 200, "{}", allowed.json);
}
