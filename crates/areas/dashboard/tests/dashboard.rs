use twb_core::Dec4;
use twb_core::serde_json::json;
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/dashboard";

struct World {
    app: TestApp,
    admin: Client,
    bob: Client,
    admin_id: i64,
    bob_id: i64,
    p1: i64,
    p2: i64,
}

async fn world() -> World {
    let app = TestApp::new(vec![twb_dashboard::area(), twb_timerules::area()]).await;
    let admin = app.admin().await;
    let bob = app.member().await;
    let admin_id = admin.user_id;
    let bob_id = bob.user_id;
    let (p1, p2) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('Acme', 'active', ?1, ?1)",
                [now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, hourly_rate, created_at, updated_at)
                 VALUES ('Website', ?1, 'active', 1, ?2, ?3, ?3)",
                twb_core::rusqlite::params![client, Dec4::parse("100")?, now],
            )?;
            let p1 = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, hourly_rate, created_at, updated_at)
                 VALUES ('Report', ?1, 'active', 1, ?2, ?3, ?3)",
                twb_core::rusqlite::params![client, Dec4::parse("50")?, now],
            )?;
            let p2 = tx.last_insert_rowid();
            Ok((p1, p2))
        })
        .await;
    World {
        app,
        admin,
        bob,
        admin_id,
        bob_id,
        p1,
        p2,
    }
}

fn seconds(hours: &str) -> i64 {
    (Dec4::parse(hours).unwrap().raw() * 3600) / 10_000
}

async fn add_entry(
    app: &TestApp,
    user: i64,
    project: i64,
    date: &str,
    hours: &str,
    billable: bool,
    rate: &str,
) {
    let date = date.to_owned();
    let seconds = seconds(hours);
    let rate = Dec4::parse(rate).unwrap();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, billable_rate, paid, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, 0, ?8, ?8)",
            twb_core::rusqlite::params![user, project, date, format!("{date}T09:00:00Z"), seconds, billable, rate, now],
        )?;
        Ok(())
    })
    .await;
}

async fn seeded() -> World {
    let w = world().await;
    add_entry(&w.app, w.admin_id, w.p1, "2026-03-02", "2", true, "100").await;
    add_entry(&w.app, w.admin_id, w.p1, "2026-03-03", "1", false, "100").await;
    add_entry(&w.app, w.admin_id, w.p1, "2026-03-04", "0.5", true, "100").await;
    add_entry(&w.app, w.bob_id, w.p2, "2026-03-03", "1.5", true, "50").await;
    w
}

#[tokio::test]
async fn stats_use_calendar_periods_overtime_and_sparklines() {
    let w = seeded().await;
    let stats = w.admin.get(&format!("{BASE}/stats")).await;
    assert_eq!(stats.status, 200, "{}", stats.json);
    assert_eq!(stats.json["success"], true);
    assert_eq!(stats.json["today_hours"], json!(0.5));
    assert_eq!(stats.json["week_hours"], json!(3.5));
    assert_eq!(stats.json["month_hours"], json!(3.5));
    assert_eq!(stats.json["standard_hours_per_day"], json!(8));
    assert!(stats.json.get("today_regular_hours").is_some());
    assert!(stats.json.get("today_overtime_hours").is_some());
    assert!(stats.json.get("week_regular_hours").is_some());
    assert!(stats.json.get("week_overtime_hours").is_some());
    assert!(stats.json.get("overtime_ytd_hours").is_some());
    // The old path keeps the old shape.
    let old = w.admin.get("/api/dashboard/stats").await;
    assert_eq!(old.status, 200, "{}", old.json);
    assert_eq!(old.json["today_hours"], json!(0.5));

    let spark = w.admin.get(&format!("{BASE}/sparklines")).await;
    assert_eq!(spark.status, 200, "{}", spark.json);
    assert_eq!(spark.json["success"], true);
    assert_eq!(spark.json["today"], json!([0, 0, 0, 0, 2, 1, 0.5]));
    assert_eq!(spark.json["week"], spark.json["today"]);
    assert_eq!(spark.json["month"], spark.json["today"]);
    let old_spark = w.admin.get("/api/dashboard/sparklines").await;
    assert_eq!(old_spark.status, 200, "{}", old_spark.json);
}

#[tokio::test]
async fn value_dashboard_aggregates_and_hides_the_estimated_value() {
    let w = seeded().await;
    let reply = w.admin.get("/api/v1/stats/value-dashboard").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["total_hours"], json!(3.5));
    assert_eq!(reply.json["entries_count"], 3);
    assert_eq!(reply.json["active_days"], 3);
    assert_eq!(reply.json["avg_session_length"], json!(1.17));
    assert_eq!(reply.json["most_productive_day"], "Monday");
    assert_eq!(reply.json["this_week_hours"], json!(3.5));
    assert_eq!(reply.json["this_month_hours"], json!(3.5));
    let days = reply.json["last_7_days"].as_array().unwrap();
    assert_eq!(days.len(), 7);
    assert_eq!(days[0]["date"], "2026-02-26");
    assert_eq!(days[4]["date"], "2026-03-02");
    assert_eq!(days[4]["hours"], json!(2));
    assert_eq!(days[6]["hours"], json!(0.5));
    assert_eq!(reply.json["estimated_value_tracked"], json!(250));
    assert_eq!(reply.json["estimated_value_currency"], "EUR");
    let old = w.admin.get("/api/stats/value-dashboard").await;
    assert_eq!(old.status, 200, "{}", old.json);

    // A member does not see the estimated value (price key).
    let member = w.bob.get("/api/v1/stats/value-dashboard").await;
    assert_eq!(member.status, 200, "{}", member.json);
    assert_eq!(member.json["total_hours"], json!(1.5));
    assert!(member.json["estimated_value_tracked"].is_null());
    assert_eq!(member.json["entries_count"], 1);
}

#[tokio::test]
async fn the_widget_layout_is_saved_read_and_reset_per_person() {
    let w = world().await;
    let default = w.admin.get(&format!("{BASE}/preferences")).await;
    assert_eq!(default.status, 200, "{}", default.json);
    assert_eq!(default.json["widget_ids"].as_array().unwrap().len(), 13);
    assert_eq!(default.json["widget_ids"][0], "workday");
    assert_eq!(default.json["widget_ids"], default.json["widget_order"]);
    assert_eq!(default.json["grid"].as_array().unwrap().len(), 13);
    let old_get = w.admin.get("/dashboard/preferences").await;
    assert_eq!(old_get.status, 200, "{}", old_get.json);
    assert_eq!(old_get.json["widget_ids"][0], "workday");

    // Save a freeform grid.
    let saved = w
        .admin
        .post(
            &format!("{BASE}/preferences"),
            json!({"grid": [
                {"id": "insights", "x": 0, "y": 0, "w": 20, "h": 1},
                {"id": "workday", "x": 10, "y": 0, "w": 4, "h": 2},
                {"id": "nonsense", "x": 0, "y": 0, "w": 4, "h": 4}
            ]}),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    assert_eq!(saved.json["widget_ids"], json!(["insights", "workday"]));
    assert_eq!(saved.json["grid"].as_array().unwrap().len(), 2);
    assert_eq!(saved.json["grid"][0]["w"], 12);
    assert_eq!(saved.json["grid"][1]["x"], 8);
    let again = w.admin.get(&format!("{BASE}/preferences")).await;
    assert_eq!(again.json["widget_ids"], json!(["insights", "workday"]));
    // Another person keeps the default layout.
    let other = w.bob.get(&format!("{BASE}/preferences")).await;
    assert_eq!(other.json["widget_ids"].as_array().unwrap().len(), 13);

    // Legacy ids and order are packed into a grid.
    let legacy = w
        .admin
        .post(
            &format!("{BASE}/preferences"),
            json!({"widget_ids": ["quick_log", "workday"], "widget_order": ["quick_log", "workday"]}),
        )
        .await;
    assert_eq!(legacy.status, 200, "{}", legacy.json);
    assert_eq!(legacy.json["widget_order"], json!(["quick_log", "workday"]));
    assert_eq!(legacy.json["grid"].as_array().unwrap().len(), 2);
    assert_eq!(legacy.json["grid"][0]["id"], "quick_log");
    assert_eq!(legacy.json["grid"][0]["y"], 0);

    // The old door works the same way.
    let old_post = w
        .admin
        .post("/dashboard/preferences", json!({"reset": true}))
        .await;
    assert_eq!(old_post.status, 200, "{}", old_post.json);
    assert_eq!(old_post.json["widget_ids"].as_array().unwrap().len(), 13);

    // Wrong input is refused.
    assert_eq!(
        w.admin
            .post(&format!("{BASE}/preferences"), json!({"grid": []}))
            .await
            .status,
        400
    );
    assert_eq!(
        w.admin
            .post(
                &format!("{BASE}/preferences"),
                json!({"widget_ids": ["nope"]})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        w.admin
            .post(&format!("{BASE}/preferences"), json!({"widget_ids": []}))
            .await
            .status,
        400
    );
    assert_eq!(
        w.admin
            .post(
                &format!("{BASE}/preferences"),
                json!({"widget_ids": "workday"})
            )
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn overview_has_projects_recent_entries_tasks_deadlines_focus_and_overdue() {
    let w = seeded().await;
    let admin_id = w.admin_id;
    let p1 = w.p1;
    let p2 = w.p2;
    // A fourth entry with a task for the quick start combos.
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, due_date, created_by, created_at, updated_at)
                 VALUES (?1, 'Today task', 'todo', 'high', '2026-03-04', ?2, ?3, ?3)",
                twb_core::rusqlite::params![p1, admin_id, now],
            )?;
            let today_task = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                twb_core::rusqlite::params![today_task, admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, due_date, created_by, created_at, updated_at)
                 VALUES (?1, 'Late task', 'in_progress', 'urgent', '2026-03-01', ?2, ?3, ?3)",
                twb_core::rusqlite::params![p1, admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, due_date, created_by, created_at, updated_at)
                 VALUES (?1, 'Soon task', 'todo', 'medium', '2026-03-06', ?2, ?3, ?3)",
                twb_core::rusqlite::params![p1, admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, due_date, created_by, created_at, updated_at)
                 VALUES (?1, 'Done task', 'done', 'medium', '2026-03-05', ?2, ?3, ?3)",
                twb_core::rusqlite::params![p1, admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, due_date, created_by, created_at, updated_at)
                 VALUES (?1, 'Bob task', 'todo', 'low', '2026-03-04', ?2, ?3, ?3)",
                twb_core::rusqlite::params![p1, w.bob_id, now],
            )?;
            tx.execute(
                "INSERT INTO milestones (project_id, name, due_date, status, created_at, updated_at)
                 VALUES (?1, 'Launch', '2026-03-07', 'upcoming', ?2, ?2)",
                twb_core::rusqlite::params![p1, now],
            )?;
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_id, client_name, issue_date, due_date, status,
                     total_amount, currency_code, payment_status, amount_paid, created_by, created_at, updated_at)
                 VALUES ('INV-1', 1, 'Acme', '2026-02-01', '2026-03-01', 'sent', ?1, 'EUR', 'partially_paid', ?2, ?3, ?4, ?4)",
                twb_core::rusqlite::params![Dec4::parse("100")?, Dec4::parse("20")?, admin_id, now],
            )?;
            let invoice = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO credit_notes (invoice_id, credit_number, amount, total_amount, created_by, created_at, updated_at, status)
                 VALUES (?1, 'CN-1', ?2, ?2, ?3, ?4, ?4, 'issued')",
                twb_core::rusqlite::params![invoice, Dec4::parse("10")?, admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO focus_sessions (user_id, started_at, ended_at, cycles_completed, created_at, updated_at)
                 VALUES (?1, '2026-03-04T08:00:00Z', '2026-03-04T08:50:00Z', 2, ?2, ?2)",
                twb_core::rusqlite::params![admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO focus_sessions (user_id, started_at, ended_at, cycles_completed, created_at, updated_at)
                 VALUES (?1, '2026-03-03T08:00:00Z', '2026-03-03T09:00:00Z', 3, ?2, ?2)",
                twb_core::rusqlite::params![admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO workday_sessions (user_id, start_time, end_time, duration_seconds, created_at, updated_at)
                 VALUES (?1, '2026-03-04T07:00:00Z', '2026-03-04T09:00:00Z', 7200, ?2, ?2)",
                twb_core::rusqlite::params![admin_id, now],
            )?;
            tx.execute(
                "INSERT INTO workday_sessions (user_id, start_time, end_time, duration_seconds, created_at, updated_at)
                 VALUES (?1, '2026-03-02T07:00:00Z', '2026-03-02T11:00:00Z', 14400, ?2, ?2)",
                twb_core::rusqlite::params![admin_id, now],
            )?;
            Ok(())
        })
        .await;
    // An entry with a task on the project for quick start.
    w.app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO tasks (project_id, name, status, priority, created_by, created_at, updated_at)
                 VALUES (?1, 'Build', 'todo', 'medium', ?2, ?3, ?3)",
                twb_core::rusqlite::params![p2, admin_id, now],
            )?;
            let task = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                     duration_seconds, billable, billable_rate, paid, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-03-04', '2026-03-04T09:30:00Z', '2026-03-04T10:00:00Z', 1800, 1, ?4, 0, ?5, ?5)",
                twb_core::rusqlite::params![admin_id, p2, task, Dec4::parse("50")?, now],
            )?;
            Ok(())
        })
        .await;

    let reply = w.admin.get(&format!("{BASE}/overview")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let o = &reply.json;
    // 0.5h + 0.5h today; week 4h.
    assert_eq!(o["stats"]["today_hours"], json!(1));
    assert_eq!(o["stats"]["week_hours"], json!(4));
    assert_eq!(o["standard_hours_per_day"], json!(8));
    assert_eq!(o["workday_hours"]["today"], json!(2));
    assert_eq!(o["workday_hours"]["week"], json!(6));
    assert_eq!(o["workday_hours"]["month"], json!(6));
    assert_eq!(o["week_utilization"]["total_hours"], json!(4));
    assert_eq!(o["week_utilization"]["billable_hours"], json!(3));
    assert_eq!(o["week_utilization"]["rate"], json!(75));
    assert_eq!(o["month_utilization"]["rate"], json!(75));

    // Recent entries: newest first, with names.
    let recent = o["recent_entries"].as_array().unwrap();
    assert_eq!(recent.len(), 4);
    assert_eq!(recent[0]["project_name"], "Report");
    assert_eq!(recent[0]["task_name"], "Build");
    // Quick start context and combos.
    assert_eq!(o["last_timer_context"]["project_id"], p2);
    assert_eq!(o["last_timer_context"]["task_id"], recent[0]["task_id"]);
    let combos = o["recent_combos"].as_array().unwrap();
    assert_eq!(combos.len(), 2);
    assert_eq!(combos[0]["project_id"], p2);
    assert_eq!(combos[0]["task_name"], "Build");
    assert_eq!(combos[1]["project_id"], p1);
    assert!(combos[1]["task_id"].is_null());

    // Tasks due today or overdue, urgent first; the done one is left out.
    let due = o["tasks_due_today"].as_array().unwrap();
    let names: Vec<&str> = due.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["Late task", "Today task", "Bob task"]);
    assert_eq!(due[0]["is_overdue"], true);
    assert_eq!(due[1]["is_overdue"], false);
    // Bob only sees tasks assigned to or made by him.
    let bob_due = w.bob.get(&format!("{BASE}/tasks-due")).await;
    assert_eq!(bob_due.status, 200, "{}", bob_due.json);
    let bob_names: Vec<&str> = bob_due
        .json
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(bob_names, vec!["Bob task"]);

    // Upcoming deadlines: the task and the milestone in the next seven days.
    let up = o["upcoming_deadlines"].as_array().unwrap();
    assert_eq!(up.len(), 2);
    assert_eq!(up[0]["kind"], "task");
    assert_eq!(up[0]["name"], "Soon task");
    assert_eq!(up[1]["kind"], "milestone");
    assert_eq!(up[1]["name"], "Launch");
    let up_door = w.admin.get(&format!("{BASE}/upcoming-deadlines")).await;
    assert_eq!(up_door.json.as_array().unwrap().len(), 2);
    let bob_up = w.bob.get(&format!("{BASE}/upcoming-deadlines")).await;
    assert_eq!(bob_up.json.as_array().unwrap().len(), 0);

    // Top projects and the chart.
    let top = o["top_projects"].as_array().unwrap();
    assert_eq!(top[0]["project_name"], "Website");
    assert_eq!(top[0]["hours"], json!(3.5));
    assert_eq!(top[0]["billable_hours"], json!(2.5));
    assert_eq!(top[1]["project_name"], "Report");
    let top_door = w
        .admin
        .get(&format!("{BASE}/top-projects?days=30&limit=5"))
        .await;
    assert_eq!(top_door.json.as_array().unwrap().len(), 2);
    let chart = o["time_by_project"]["series"].as_array().unwrap();
    assert_eq!(chart[0]["label"], "Website");
    assert_eq!(chart[0]["hours"], json!(3.5));
    assert_eq!(o["time_by_project"]["chart_labels"][0], "Website");
    let chart_door = w
        .admin
        .get(&format!("{BASE}/time-by-project?days=7&limit=10"))
        .await;
    assert_eq!(chart_door.json["chart_hours"][0], json!(3.5));

    // Focus today only counts today's session.
    assert_eq!(o["focus_today"]["sessions"], 1);
    assert_eq!(o["focus_today"]["cycles"], 2);
    assert_eq!(o["focus_today"]["minutes"], 50);
    let focus = w.admin.get(&format!("{BASE}/focus-today")).await;
    assert_eq!(focus.json["minutes"], 50);

    // Overdue bills: 100 + 0 late - 20 paid - 10 credited = 70.
    assert_eq!(o["overdue_invoices"]["count"], 1);
    assert_eq!(o["overdue_invoices"]["total_outstanding"], json!(70));
    assert_eq!(o["overdue_invoices"]["url"], "/invoices?status=overdue");
    let overdue = w.admin.get(&format!("{BASE}/overdue-invoices")).await;
    assert_eq!(overdue.json["total_outstanding"], json!(70));
    // Bob may not create bills, so he gets no overdue summary.
    let bob_overview = w.bob.get(&format!("{BASE}/overview")).await;
    assert_eq!(bob_overview.status, 200, "{}", bob_overview.json);
    assert!(bob_overview.json["overdue_invoices"].is_null());
    assert!(bob_overview.json["stats"]["today_hours"].is_number());
}

#[tokio::test]
async fn the_doors_need_a_signed_in_person() {
    let w = world().await;
    let anon = w.app.anonymous();
    for path in [
        format!("{BASE}/overview"),
        format!("{BASE}/stats"),
        format!("{BASE}/preferences"),
        format!("{BASE}/top-projects"),
    ] {
        assert_eq!(anon.get(&path).await.status, 401, "{path}");
    }
    assert_eq!(
        anon.post(&format!("{BASE}/preferences"), json!({"reset": true}))
            .await
            .status,
        401
    );
    // The old doors work too.
    assert_eq!(anon.get("/api/dashboard/stats").await.status, 401);
    assert_eq!(anon.get("/dashboard/preferences").await.status, 401);
    // Wrong query values are refused.
    let bad = w.admin.get(&format!("{BASE}/top-projects?days=abc")).await;
    assert_eq!(bad.status, 400, "{}", bad.json);
}

#[tokio::test]
async fn money_totals_round_to_the_currency_decimals() {
    let app = TestApp::new(vec![twb_dashboard::area(), twb_timerules::area()]).await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        tx.set_setting("currency", "BHD")?;
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('Acme', 'active', ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, billable, hourly_rate, created_at, updated_at)
             VALUES ('Website', ?1, 'active', 1, ?2, ?3, ?3)",
            twb_core::rusqlite::params![client, Dec4::parse("1.23")?, now],
        )?;
        let project = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status,
                 payment_status, subtotal, tax_amount, total_amount, currency_code, created_by, created_at, updated_at)
             VALUES ('INV-1', 'Acme', ?1, '2026-02-01', '2026-02-15', 'sent', 'unpaid', ?4, 0, ?4,
                 'BHD', ?2, ?3, ?3)",
            twb_core::rusqlite::params![client, admin_id, now, Dec4::parse("10.555")?],
        )?;
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, billable_rate, paid, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-03', '2026-03-03T08:59:24Z', '2026-03-03T10:00:00Z', 3636, 1, ?3, 0, ?4, ?4)",
            twb_core::rusqlite::params![admin_id, project, Dec4::parse("1.23")?, now],
        )?;
        Ok(())
    })
    .await;
    let due = app
        .read(move |r| {
            let user = twb_core::User::load(r, admin_id)?.expect("user");
            twb_dashboard::store::overdue_invoices(r, &user)
        })
        .await
        .expect("overdue summary");
    assert_eq!(due.total_outstanding, Dec4::parse("10.555").unwrap());
    let value: twb_dashboard::ValueDashboard = app
        .read(move |r| {
            let user = twb_core::User::load(r, admin_id)?.expect("user");
            twb_dashboard::store::value_dashboard(r, &user)
        })
        .await;
    assert_eq!(
        value.estimated_value_tracked,
        Some(Dec4::parse("1.242").unwrap())
    );
    assert_eq!(twb_core::currency_decimals("BHD"), 3);
}

#[tokio::test]
async fn week_overtime_counts_only_up_to_today() {
    let w = world().await;
    // Today is Wednesday 2026-03-04; Friday is later in the same week.
    add_entry(&w.app, w.admin_id, w.p1, "2026-03-04", "10", true, "100").await;
    add_entry(&w.app, w.admin_id, w.p1, "2026-03-06", "10", true, "100").await;
    let stats = w.admin.get(&format!("{BASE}/stats")).await;
    assert_eq!(stats.status, 200, "{}", stats.json);
    assert_eq!(stats.json["week_overtime_hours"], json!(2));
    assert_eq!(stats.json["week_hours"], json!(20));
}
