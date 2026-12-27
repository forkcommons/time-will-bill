//! Test for the fault of review rev2 in approvals/workday: closing a timesheet period must lock
//! the attendance days of that period.
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_approvals::area(),
        twb_workday::area(),
        twb_belgium::area(),
        twb_links::area(),
    ])
    .await;
    app.set_now("2026-03-04T08:00:00Z");
    app
}

#[tokio::test]
async fn closing_a_period_locks_the_attendance_days() {
    let app = app().await;
    let ann = app.member().await;
    let started = ann
        .post("/api/v1/workday/start", json!({"source": "web"}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    app.set_now("2026-03-04T16:00:00Z");
    let ended = ann.post("/api/v1/workday/end", json!({})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);
    let period = ann
        .post(
            "/api/v1/timesheet-periods",
            json!({"reference_date": "2026-03-04"}),
        )
        .await;
    assert_eq!(period.status, 201, "{}", period.json);
    let period_id = period.json["timesheet_period"]["id"].as_i64().unwrap();
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let closed = admin
        .post(
            &format!("/api/v1/timesheet-periods/{period_id}/close"),
            json!({}),
        )
        .await;
    assert_eq!(closed.status, 200, "{}", closed.json);
    assert_eq!(closed.json["timesheet_period"]["status"], "closed");
    let (locked_at, locked_by, period_ref) = read_day(&app, ann.user_id).await;
    assert!(
        locked_at.is_some(),
        "the closed period locked the attendance day"
    );
    assert_eq!(locked_by, Some(admin_id));
    assert_eq!(period_ref, Some(period_id));
    let history = ann.get("/api/v1/workday/history?days=30").await;
    assert_eq!(history.status, 200, "{}", history.json);
    let record = &history.json["records"][0];
    assert_eq!(record["is_locked"], true);
    assert_eq!(record["locked_at"], locked_at.clone().unwrap());
    // A second delivery of the event changes nothing.
    let _ = ann.get("/api/v1/workday/status").await;
    let (locked_again, _, _) = read_day(&app, ann.user_id).await;
    assert_eq!(locked_again, locked_at);
}

async fn read_day(app: &TestApp, user_id: i64) -> (Option<String>, Option<i64>, Option<i64>) {
    app.read(move |r| {
        Ok(r.query_row(
            "SELECT locked_at, locked_by, timesheet_period_id FROM daily_attendance_records
             WHERE user_id = ?1 AND work_date = '2026-03-04'",
            [user_id],
            |x| {
                Ok((
                    x.get::<_, Option<String>>(0)?,
                    x.get::<_, Option<i64>>(1)?,
                    x.get::<_, Option<i64>>(2)?,
                ))
            },
        )?)
    })
    .await
}
