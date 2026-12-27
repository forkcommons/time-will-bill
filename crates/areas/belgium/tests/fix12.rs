//! Repair list line 4 (F00040): attendance records cannot be deleted for good.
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
async fn attendance_records_cannot_be_deleted() {
    let app = app().await;
    let ann = app.member().await;
    let started = ann
        .post("/api/v1/workday/start", json!({"source": "web"}))
        .await;
    assert_eq!(started.status, 200, "{}", started.json);
    let brk = ann
        .post("/api/v1/workday/break/start", json!({"break_type": "rest"}))
        .await;
    assert_eq!(brk.status, 200, "{}", brk.json);
    let break_id = brk.json["break"]["id"].as_i64().unwrap();
    let ended_break = ann.post("/api/v1/workday/break/end", json!({})).await;
    assert_eq!(ended_break.status, 200, "{}", ended_break.json);
    app.set_now("2026-03-04T16:00:00Z");
    let ended = ann.post("/api/v1/workday/end", json!({})).await;
    assert_eq!(ended.status, 200, "{}", ended.json);

    let user_id = ann.user_id;
    let (day_id, period_id) = app
        .read(move |r| {
            let day: i64 = r.query_row(
                "SELECT id FROM daily_attendance_records WHERE user_id = ?1 AND work_date = '2026-03-04'",
                [user_id],
                |x| x.get(0),
            )?;
            let period: i64 = r.query_row(
                "SELECT id FROM attendance_work_periods WHERE attendance_day_id = ?1 ORDER BY id LIMIT 1",
                [day],
                |x| x.get(0),
            )?;
            Ok((day, period))
        })
        .await;

    // Each of the three immutable tables refuses a hard delete with the old hook's words.
    let day_error = app
        .app
        .write(
            move |tx| match twb_belgium::attendance::delete_day(tx, day_id) {
                Err(e) => Err(e),
                Ok(()) => Ok(()),
            },
        )
        .await
        .expect_err("the day delete must refuse");
    assert_eq!(day_error.code, "immutable_attendance");
    assert_eq!(
        day_error.message,
        "Hard delete of DailyAttendanceRecord is not allowed. Use the attendance correction workflow."
    );
    let period_error = app
        .app
        .write(
            move |tx| match twb_workday::store::delete_work_period(tx, period_id) {
                Err(e) => Err(e),
                Ok(()) => Ok(()),
            },
        )
        .await
        .expect_err("the work period delete must refuse");
    assert_eq!(period_error.code, "immutable_attendance");
    assert_eq!(
        period_error.message,
        "Hard delete of AttendanceWorkPeriod is not allowed. Use the attendance correction workflow."
    );
    let break_error = app
        .app
        .write(
            move |tx| match twb_workday::store::delete_break(tx, break_id) {
                Err(e) => Err(e),
                Ok(()) => Ok(()),
            },
        )
        .await
        .expect_err("the break delete must refuse");
    assert_eq!(break_error.code, "immutable_attendance");
    assert_eq!(
        break_error.message,
        "Hard delete of AttendanceBreak is not allowed. Use the attendance correction workflow."
    );
    // A missing row is a plain not found.
    let missing = app
        .app
        .write(
            move |tx| match twb_belgium::attendance::delete_day(tx, 999_999) {
                Err(e) => Err(e),
                Ok(()) => Ok(()),
            },
        )
        .await
        .expect_err("a missing row is not found");
    assert_eq!(missing.code, "not_found");

    // Nothing was deleted.
    let (days, periods, breaks): (i64, i64, i64) = app
        .read(|r| {
            Ok((
                r.query_row("SELECT count(*) FROM daily_attendance_records", [], |x| {
                    x.get(0)
                })?,
                r.query_row("SELECT count(*) FROM attendance_work_periods", [], |x| {
                    x.get(0)
                })?,
                r.query_row("SELECT count(*) FROM attendance_breaks", [], |x| x.get(0))?,
            ))
        })
        .await;
    assert_eq!((days, periods, breaks), (1, 1, 1));
}
