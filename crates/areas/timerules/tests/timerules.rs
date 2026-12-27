//! Overtime and repeating blocks, through the real doors.

use twb_core::Dec4;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const NOW: &str = "2026-03-04T10:00:00Z";

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_time::area(),
        twb_approvals::area(),
        twb_timerules::area(),
    ])
    .await
}

async fn world(app: &TestApp, admin_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, status, billable, created_at, updated_at)
             VALUES (1, 'Acme', 'active', 1, ?1, ?1)",
            [NOW],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, hourly_rate, status,
                 budget_threshold_percent, created_by, created_at, updated_at)
             VALUES (1, 'Site', 1, 1, 0, 1000000, 'active', 80, ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (1, 1, 'Draw', 'todo', 'medium', ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        tx.execute("INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, budget_threshold_percent, created_by, created_at, updated_at) VALUES (2, 'Other', 1, 1, 0, 'active', 80, ?1, ?2, ?2)", params![admin_id, NOW])?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (2, 2, 'Other task', 'todo', 'medium', ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        Ok(())
    })
    .await;
}

async fn work(app: &TestApp, user_id: i64, date: &str, seconds: i64) {
    let date = date.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, billable_rate, created_at, updated_at)
             VALUES (?1, 1, ?2, ?2 || 'T09:00:00Z', ?2 || 'T17:00:00Z', ?3, 1, 1000000, ?4, ?4)",
            params![user_id, date, seconds, NOW],
        )?;
        Ok(())
    })
    .await;
}

async fn block(who: &Client, body: Value) -> Value {
    let reply = who.post("/api/recurring-blocks", body).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    reply.json["block"].clone()
}

#[tokio::test]
async fn overtime_statistics_split_regular_overtime_and_double_time() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    world(&app, admin.user_id).await;
    work(&app, ann.user_id, "2026-03-02", 10 * 3600).await;
    work(&app, ann.user_id, "2026-03-03", 6 * 3600).await;
    work(&app, ann.user_id, "2026-03-04", 13 * 3600).await;

    let reply = ann
        .get("/api/analytics/overtime?start_date=2026-03-01&end_date=2026-03-04")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["period"], "range");
    assert_eq!(reply.json["start_date"], "2026-03-01");
    assert_eq!(reply.json["end_date"], "2026-03-04");
    let user = &reply.json["users"][0];
    assert_eq!(user["username"], ann.username);
    assert_eq!(user["regular_hours"], json!(22));
    assert_eq!(user["overtime_hours"], json!(6));
    assert_eq!(user["double_time_hours"], json!(1));
    assert_eq!(user["undertime_hours"], json!(2));
    assert_eq!(user["days_under"], 1);
    assert_eq!(user["total_hours"], json!(29));
    assert_eq!(user["days_with_overtime"], 2);
    let summary = &reply.json["summary"];
    assert_eq!(summary["total_regular_hours"], json!(22));
    assert_eq!(summary["total_overtime_hours"], json!(6));
    assert_eq!(summary["total_double_time_hours"], json!(1));
    assert_eq!(summary["total_undertime_hours"], json!(2));
    assert_eq!(summary["total_hours"], json!(29));
    assert_eq!(summary["overtime_percentage"], json!(20.7));
    assert_eq!(summary["total_weighted_hours"], json!(33));
    let day = &reply.json["daily_breakdown"][0];
    assert_eq!(day["date"], "2026-03-02");
    assert_eq!(day["regular_hours"], json!(8));
    assert_eq!(day["overtime_hours"], json!(2));
    assert_eq!(day["is_undertime"], false);
    assert_eq!(reply.json["daily_breakdown"][1]["is_undertime"], true);
    assert_eq!(
        reply.json["daily_breakdown"][2],
        json!({
            "date": "2026-03-04",
            "regular_hours": 8,
            "overtime_hours": 4,
            "double_time_hours": 1,
            "undertime_hours": 0,
            "is_undertime": false,
            "total_hours": 13
        })
    );

    // The year to date and the default 30 days count the same entries here.
    let ytd = ann.get("/api/analytics/overtime?period=ytd").await;
    assert_eq!(ytd.json["period"], "ytd");
    assert_eq!(ytd.json["start_date"], "2026-01-01");
    assert_eq!(ytd.json["summary"]["total_overtime_hours"], json!(6));
    let days = ann.get("/api/analytics/overtime?days=30").await;
    assert_eq!(days.json["start_date"], "2026-02-02");
    assert_eq!(days.json["summary"]["total_hours"], json!(29));

    // Wrong input.
    assert_eq!(
        ann.get("/api/analytics/overtime?start_date=2026-03-01&end_date=no")
            .await
            .status,
        400
    );
    assert_eq!(
        ann.get("/api/analytics/overtime?days=lots").await.status,
        400
    );

    // Direct rules and helpers of the old program.
    let ytd_direct = app
        .read(move |r| {
            let u = twb_core::User::load(r, ann_id)?.unwrap();
            twb_timerules::store::overtime_ytd(r, &u)
        })
        .await;
    assert_eq!(ytd_direct.overtime_hours, Dec4::parse("6").unwrap());
    let twelve = app
        .read(move |r| {
            let u = twb_core::User::load(r, ann_id)?.unwrap();
            twb_timerules::store::overtime_last_12_months(r, &u)
        })
        .await;
    assert_eq!(twelve.total_hours, Dec4::parse("29").unwrap());
    let stats = app
        .read(move |r| {
            let u = twb_core::User::load(r, ann_id)?.unwrap();
            let start = twb_core::Date::parse("2026-03-01").unwrap();
            let end = twb_core::Date::parse("2026-03-04").unwrap();
            twb_timerules::store::overtime_statistics(r, &u, start, end)
        })
        .await;
    assert_eq!(stats.period.days_in_period, 4);
    assert_eq!(stats.days_statistics.days_worked, 3);
    assert_eq!(stats.days_statistics.days_with_overtime, 2);
    assert_eq!(
        stats.days_statistics.percentage_overtime_days,
        Dec4::parse("66.7").unwrap()
    );
    assert_eq!(
        stats.averages.avg_hours_per_day,
        Dec4::parse("9.67").unwrap()
    );
    assert_eq!(
        stats.averages.avg_overtime_per_overtime_day,
        Dec4::parse("3").unwrap()
    );
    assert_eq!(stats.max_overtime.date.as_deref(), Some("2026-03-04"));
    assert_eq!(stats.max_overtime.hours, Dec4::parse("4").unwrap());
    let weeks = app
        .read(move |r| {
            let u = twb_core::User::load(r, ann_id)?.unwrap();
            twb_timerules::store::weekly_summary(r, &u, 4)
        })
        .await;
    assert_eq!(weeks.len(), 1);
    assert_eq!(weeks[0].week_label, "Mar 02 - Mar 08");
    assert_eq!(weeks[0].regular_hours, Dec4::parse("22").unwrap());
    assert_eq!(weeks[0].overtime_hours, Dec4::parse("6").unwrap());
    assert_eq!(weeks[0].double_time_hours, Dec4::parse("1").unwrap());
    assert_eq!(weeks[0].total_hours, Dec4::parse("29").unwrap());
    assert_eq!(weeks[0].days_worked, 3);
}

#[tokio::test]
async fn the_factors_of_the_three_levels_are_person_settings() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id).await;
    work(&app, ann.user_id, "2026-03-04", 13 * 3600).await;
    let page = "/api/v1/settings/timerules";
    assert_eq!(
        ann.get(page).await.json,
        json!({
            "normal_factor": 1,
            "overtime_factor": 1.5,
            "double_time_factor": 2,
            "double_time_after_hours": 12
        })
    );
    let saved = ann
        .put(
            page,
            json!({
                "normal_factor": "1",
                "overtime_factor": "2",
                "double_time_factor": "3",
                "double_time_after_hours": "10"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    // 13 h at 8 standard, double after 10: 8 normal, 2 overtime, 3 double.
    let reply = ann.get("/api/analytics/overtime?days=30").await;
    assert_eq!(reply.json["users"][0]["regular_hours"], json!(8));
    assert_eq!(reply.json["users"][0]["overtime_hours"], json!(2));
    assert_eq!(reply.json["users"][0]["double_time_hours"], json!(3));
    // 8*1 + 2*2 + 3*3 = 21.
    assert_eq!(reply.json["summary"]["total_weighted_hours"], json!(21));
    // The settings of the other person do not change.
    let bob = app.member().await;
    assert_eq!(bob.get(page).await.json["overtime_factor"], json!(1.5));
}

#[tokio::test]
async fn weekly_mode_splits_full_weeks_at_the_weekly_standard() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id).await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET overtime_calculation_mode = 'weekly', standard_hours_per_week = 200000 WHERE id = ?1",
            [ann.user_id],
        )?;
        Ok(())
    })
    .await;
    for date in [
        "2026-03-02",
        "2026-03-03",
        "2026-03-04",
        "2026-03-05",
        "2026-03-06",
    ] {
        work(&app, ann.user_id, date, 5 * 3600).await;
    }
    let reply = ann
        .get("/api/analytics/overtime?start_date=2026-03-02&end_date=2026-03-08")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["users"][0]["regular_hours"], json!(20));
    assert_eq!(reply.json["users"][0]["overtime_hours"], json!(5));
    assert_eq!(reply.json["users"][0]["total_hours"], json!(25));
    // In weekly mode a day has no regular/overtime split of its own.
    let day = &reply.json["daily_breakdown"][0];
    assert_eq!(day["total_hours"], json!(5));
    assert_eq!(day["regular_hours"], json!(0));
    assert_eq!(day["overtime_hours"], json!(0));
}

#[tokio::test]
async fn an_admin_sees_every_person_and_others_see_only_themselves() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    world(&app, admin.user_id).await;
    work(&app, ann.user_id, "2026-03-04", 9 * 3600).await;
    work(&app, bob.user_id, "2026-03-04", 7 * 3600).await;

    let mine = ann.get("/api/analytics/overtime?days=30").await;
    assert_eq!(mine.json["users"].as_array().unwrap().len(), 1);
    assert_eq!(mine.json["users"][0]["username"], ann.username);
    assert_eq!(mine.json["daily_breakdown"].as_array().unwrap().len(), 1);

    let all = admin.get("/api/analytics/overtime?days=30").await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert_eq!(all.json["users"].as_array().unwrap().len(), 2);
    assert_eq!(all.json["daily_breakdown"].as_array().unwrap().len(), 0);
    assert_eq!(all.json["summary"]["total_hours"], json!(16));
    // Nobody without sign-in.
    assert_eq!(
        app.anonymous().get("/api/analytics/overtime").await.status,
        401
    );
}

#[tokio::test]
async fn recurring_blocks_are_made_changed_deleted_and_generated_once() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    world(&app, admin.user_id).await;

    let created = block(
        &ann,
        json!({
            "name": "Standup",
            "project_id": 1,
            "task_id": 1,
            "recurrence": "weekly",
            "weekdays": "mon,wed",
            "start_time_local": "09:00",
            "end_time_local": "11:00",
            "starts_on": "2026-03-02",
            "ends_on": "2026-03-08",
            "notes": "  Daily standup  ",
            "billable": false
        }),
    )
    .await;
    let id = created["id"].as_i64().unwrap();
    assert_eq!(created["user_id"], ann.user_id);
    assert_eq!(created["project_name"], "Site");
    assert_eq!(created["name"], "Standup");
    assert_eq!(created["notes"], "Daily standup");
    assert_eq!(created["billable"], false);
    assert_eq!(created["is_active"], true);

    // Wrong input.
    for body in [
        json!({"name": "No project", "start_time_local": "09:00", "end_time_local": "10:00"}),
        json!({"name": "", "project_id": 1, "start_time_local": "09:00", "end_time_local": "10:00"}),
        json!({"project_id": 1, "start_time_local": "09:00", "end_time_local": "10:00"}),
    ] {
        let reply = ann.post("/api/recurring-blocks", body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(
            reply.json["error"],
            "name, project_id, start_time_local, end_time_local are required"
        );
    }
    let bad_date = ann
        .post(
            "/api/recurring-blocks",
            json!({"name": "X", "project_id": 1, "start_time_local": "09:00", "end_time_local": "10:00", "starts_on": "soon"}),
        )
        .await;
    assert_eq!(bad_date.status, 400);
    assert_eq!(
        bad_date.json["error"],
        "Invalid starts_on/ends_on date format"
    );
    let bad_task = ann
        .post(
            "/api/recurring-blocks",
            json!({"name": "X", "project_id": 1, "task_id": 2, "start_time_local": "09:00", "end_time_local": "10:00"}),
        )
        .await;
    assert_eq!(bad_task.status, 400);
    let other_project = ann
        .post(
            "/api/recurring-blocks",
            json!({"name": "X", "project_id": 99, "start_time_local": "09:00", "end_time_local": "10:00"}),
        )
        .await;
    assert_eq!(other_project.status, 404);

    // Only the own blocks are listed; another person cannot change them.
    assert_eq!(
        ann.get("/api/recurring-blocks").await.json["blocks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bob.get("/api/recurring-blocks").await.json["blocks"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        bob.get(&format!("/api/v1/recurring-blocks/{id}"))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.put(
            &format!("/api/recurring-blocks/{id}"),
            json!({"name": "Mine"})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        bob.delete(&format!("/api/recurring-blocks/{id}"))
            .await
            .status,
        404
    );

    // Change a field and clear the dates.
    let changed = ann
        .put(
            &format!("/api/v1/recurring-blocks/{id}"),
            json!({"name": "Morning standup", "weekdays": "", "is_active": true, "ends_on": null, "starts_on": null}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["block"]["name"], "Morning standup");
    assert_eq!(changed.json["block"]["weekdays"], "");
    assert_eq!(changed.json["block"]["ends_on"], Value::Null);
    // Now every day from today (2026-03-04) to 2026-03-11 gets an entry.
    let generated = ann
        .post("/api/v1/recurring-blocks/generate", json!({"days": 7}))
        .await;
    assert_eq!(generated.status, 200, "{}", generated.json);
    assert_eq!(generated.json["created"], 8);
    let again = ann
        .post("/api/v1/recurring-blocks/generate", json!({"days": 7}))
        .await;
    assert_eq!(again.json["created"], 0);

    let entries: Vec<(String, String, String, i64)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT work_date, start_time, end_time, duration_seconds FROM time_entries
                 WHERE user_id = ?1 ORDER BY start_time",
            )?;
            let rows = q.query_map([ann.user_id], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert_eq!(entries.len(), 8);
    assert_eq!(
        entries[0],
        (
            "2026-03-04".to_owned(),
            "2026-03-04T09:00:00Z".to_owned(),
            "2026-03-04T11:00:00Z".to_owned(),
            7200
        )
    );
    assert_eq!(entries[7].0, "2026-03-11");
    // The price and cost of the new hours are saved (none here: no price is set).
    let block_after = ann.get(&format!("/api/v1/recurring-blocks/{id}")).await;
    assert!(block_after.json["last_generated_at"].is_string());

    // An admin may delete the block of another person.
    let deleted = admin
        .delete(&format!("/api/v1/recurring-blocks/{id}"))
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["success"], true);
    assert_eq!(
        ann.get("/api/v1/recurring-blocks").await.json["blocks"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn the_job_makes_entries_and_leaves_closed_timesheets_alone() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    world(&app, admin.user_id).await;
    let id = block(
        &ann,
        json!({
            "name": "Every day",
            "project_id": 1,
            "weekdays": "mon",
            "start_time_local": "09:00",
            "end_time_local": "10:00"
        }),
    )
    .await["id"]
        .as_i64()
        .unwrap();

    // Next Monday is 2026-03-09. The job looks 7 days ahead.
    app.run_job("timerules.generate_recurring").await;
    let count: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1",
                [ann_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 1);
    app.run_job("timerules.generate_recurring").await;
    let count: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1",
                [ann_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 1);

    // Delete those entries and close Monday: the job leaves the closed day alone.
    app.write(move |tx| {
        tx.execute("DELETE FROM time_entries WHERE user_id = ?1", [ann.user_id])?;
        tx.execute(
            "INSERT INTO timesheet_periods (user_id, period_type, period_start, period_end, status, created_at, updated_at)
             VALUES (?1, 'weekly', '2026-03-09', '2026-03-09', 'closed', ?2, ?2)",
            params![ann.user_id, NOW],
        )?;
        Ok(())
    })
    .await;
    app.run_job("timerules.generate_recurring").await;
    let count: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM time_entries WHERE user_id = ?1",
                [ann_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(count, 0);
    // The block stays, so later days can still be made.
    assert!(
        ann.get(&format!("/api/v1/recurring-blocks/{id}"))
            .await
            .status
            == 200
    );
    assert_eq!(
        app.anonymous().get("/api/recurring-blocks").await.status,
        401
    );
}
