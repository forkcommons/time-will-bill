use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    // The tasks area brings the task events and settings that save_task needs.
    TestApp::new(vec![
        twb_settings::area(),
        twb_tasks::area(),
        twb_planning::area(),
        twb_ai::area(),
    ])
    .await
}

async fn new_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_at, updated_at) VALUES (?1, ?2, ?2)",
            (&name, now),
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

struct ProjectSpec {
    name: &'static str,
    client_id: i64,
    created_by: Option<i64>,
    hourly_rate: Option<i64>,
    estimated_hours: Option<i64>,
    budget_amount: Option<i64>,
}

async fn new_project(app: &TestApp, spec: ProjectSpec) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO projects (name, client_id, hourly_rate, estimated_hours, budget_amount,
                 created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            twb_core::rusqlite::params![
                spec.name,
                spec.client_id,
                spec.hourly_rate,
                spec.estimated_hours,
                spec.budget_amount,
                spec.created_by,
                now
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn simple_project(
    app: &TestApp,
    name: &'static str,
    created_by: Option<i64>,
    hourly_rate: Option<i64>,
) -> i64 {
    let client_id = new_client(app, name).await;
    new_project(
        app,
        ProjectSpec {
            name,
            client_id,
            created_by,
            hourly_rate,
            estimated_hours: None,
            budget_amount: None,
        },
    )
    .await
}

async fn work(
    app: &TestApp,
    user_id: i64,
    project_id: Option<i64>,
    date: &'static str,
    seconds: i64,
    billable: bool,
    rate: Option<i64>,
) {
    app.write(move |tx| {
        let now = tx.now();
        let start = format!("{date}T08:00:00Z");
        let end = format!("{date}T18:00:00Z");
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                 duration_seconds, billable, billable_rate, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            twb_core::rusqlite::params![
                user_id, project_id, date, start, end, seconds, billable, rate, now
            ],
        )?;
        Ok(())
    })
    .await;
}

async fn new_task(
    app: &TestApp,
    project_id: i64,
    name: &'static str,
    created_by: i64,
    estimated_hours: Option<i64>,
    due_date: Option<&'static str>,
    status: &'static str,
) -> i64 {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, created_by, created_at, updated_at,
                 estimated_hours, due_date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7)",
            twb_core::rusqlite::params![
                project_id,
                name,
                status,
                created_by,
                now,
                estimated_hours,
                due_date
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn assign_task(app: &TestApp, task_id: i64, user_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
            twb_core::rusqlite::params![task_id, user_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

fn names(json: &Value) -> Vec<String> {
    json["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_owned())
        .collect()
}

// ---------------------------------------------------------------------------
// Utilization and capacity
// ---------------------------------------------------------------------------

#[tokio::test]
async fn utilization_report_groups_hours_by_user_and_project_for_people_who_see_all() {
    let app = app().await;
    let manager = app.manager().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(manager.user_id), None).await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-02",
        4 * 3600,
        true,
        None,
    )
    .await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-03",
        2 * 3600,
        false,
        None,
    )
    .await;
    work(
        &app,
        bob.user_id,
        Some(project),
        "2026-03-02",
        8 * 3600,
        true,
        None,
    )
    .await;
    work(&app, bob.user_id, None, "2026-03-03", 3600, false, None).await;
    // Outside the range, and one still running: both ignored.
    work(
        &app,
        bob.user_id,
        Some(project),
        "2026-02-28",
        5 * 3600,
        true,
        None,
    )
    .await;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, duration_seconds, billable, created_at, updated_at)
             VALUES (?1, '2026-03-02', '2026-03-02T08:00:00Z', 3600, 1, ?2, ?2)",
            twb_core::rusqlite::params![ann.user_id, tx.now()],
        )?;
        Ok(())
    })
    .await;

    let reply = manager
        .get("/api/v1/reports/utilization?start_date=2026-03-01&end_date=2026-03-04")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let rows = &reply.json["rows"];
    assert_eq!(rows.as_array().unwrap().len(), 2);
    // bob: 8 billable of 9 total -> 88.9%; ann: 4 of 6 -> 66.7%.
    assert_eq!(rows[0]["name"], "member3");
    assert_eq!(rows[0]["billable_hours"], json!(8));
    assert_eq!(rows[0]["non_billable_hours"], json!(1));
    assert_eq!(rows[0]["total_hours"], json!(9));
    assert_eq!(rows[0]["utilization_rate"], json!(88.9));
    assert_eq!(rows[1]["name"], "member2");
    assert_eq!(rows[1]["billable_hours"], json!(4));
    assert_eq!(rows[1]["non_billable_hours"], json!(2));
    assert_eq!(rows[1]["total_hours"], json!(6));
    assert_eq!(rows[1]["utilization_rate"], json!(66.7));
    assert_eq!(reply.json["total_hours"], json!(15));
    assert_eq!(reply.json["billable_hours"], json!(12));
    assert_eq!(reply.json["non_billable_hours"], json!(3));
    assert_eq!(reply.json["avg_rate"], json!(80));
    assert_eq!(reply.json["can_view_all"], true);
    assert_eq!(reply.json["group_by"], "user");

    let by_project = manager
        .get("/api/v1/reports/utilization?start_date=2026-03-01&end_date=2026-03-04&group_by=project")
        .await;
    assert_eq!(by_project.status, 200, "{}", by_project.json);
    assert_eq!(by_project.json["rows"][0]["name"], "Harbour");
    assert_eq!(by_project.json["rows"][0]["total_hours"], json!(14));
    assert_eq!(by_project.json["rows"][1]["name"], "Unassigned");
    assert_eq!(by_project.json["rows"][1]["id"], Value::Null);
    assert_eq!(by_project.json["rows"][1]["billable_hours"], json!(0));

    let only_ann = manager
        .get(&format!(
            "/api/v1/reports/utilization?start_date=2026-03-01&end_date=2026-03-04&user_id={}",
            ann.user_id
        ))
        .await;
    assert_eq!(only_ann.status, 200);
    assert_eq!(names(&only_ann.json), vec!["member2"]);
    assert_eq!(only_ann.json["selected_user_ids"], json!([ann.user_id]));

    let bad = manager
        .get("/api/v1/reports/utilization?start_date=oops&end_date=2026-03-04")
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["start_date"].is_string());
}

#[tokio::test]
async fn utilization_report_keeps_a_member_to_own_hours_and_exports_csv() {
    let app = app().await;
    let manager = app.manager().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(manager.user_id), None).await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-02",
        3 * 3600,
        true,
        None,
    )
    .await;
    work(
        &app,
        bob.user_id,
        Some(project),
        "2026-03-02",
        5 * 3600,
        true,
        None,
    )
    .await;

    let reply = ann
        .get(&format!(
            "/api/v1/reports/utilization?start_date=2026-03-01&end_date=2026-03-04&user_id={}",
            bob.user_id
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["can_view_all"], false);
    assert_eq!(names(&reply.json), vec!["member2"]);
    assert_eq!(reply.json["rows"][0]["total_hours"], json!(3));
    assert_eq!(reply.json["selected_user_ids"], json!([ann.user_id]));

    let csv = manager
        .get("/api/v1/reports/utilization?start_date=2026-03-01&end_date=2026-03-04&export=csv")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.json);
    assert!(
        csv.headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("utilization.csv"))
    );
    let text = csv.text();
    assert!(text.contains("Name,Billable Hours,Non-billable Hours,Total Hours,Utilization %"));
    assert!(text.contains("member2,3,0,3,100"));
    assert!(text.contains("member3,5,0,5,100"));

    // Switched off reports module: nobody may use the door.
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["reports"]"#))
        .await;
    let closed = manager
        .get("/api/v1/reports/utilization?start_date=2026-03-01&end_date=2026-03-04")
        .await;
    assert_eq!(closed.status, 403);
    assert_eq!(closed.json["code"], "module_disabled");
}

#[tokio::test]
async fn capacity_report_counts_working_days_holidays_leave_and_exports_csv() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(admin.user_id), None).await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-02",
        8 * 3600,
        true,
        None,
    )
    .await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-03",
        4 * 3600,
        true,
        None,
    )
    .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO company_holidays (name, start_date, end_date, enabled, created_at, updated_at)
             VALUES ('Office day', '2026-03-04', '2026-03-04', 1, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO leave_types (name, code, created_at, updated_at) VALUES ('Vacation', 'VAC', ?1, ?1)",
            [now],
        )?;
        let leave_type = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, requested_hours,
                 status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-02', '2026-03-02', 80000, 'approved', ?3, ?3)",
            twb_core::rusqlite::params![ann.user_id, leave_type, now],
        )?;
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, requested_hours,
                 status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-05', '2026-03-05', 40000, 'pending', ?3, ?3)",
            twb_core::rusqlite::params![ann.user_id, leave_type, now],
        )?;
        Ok(())
    })
    .await;

    let url = format!(
        "/api/v1/reports/capacity?start_date=2026-03-02&end_date=2026-03-06&user_ids={},{}",
        ann.user_id, bob.user_id
    );
    let reply = admin.get(&url).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["start_date"], "2026-03-02");
    assert_eq!(reply.json["end_date"], "2026-03-06");
    let rows = reply.json["capacity"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    // Four working days (Mon, Tue, Thu, Fri; Wednesday is a holiday) -> 32 expected hours.
    assert_eq!(rows[0]["user_id"], ann.user_id);
    assert_eq!(rows[0]["expected_hours"], json!(32));
    assert_eq!(rows[0]["allocated_hours"], json!(12));
    assert_eq!(rows[0]["time_off_hours"], json!(8));
    assert_eq!(rows[0]["available_hours"], json!(12));
    assert_eq!(rows[0]["utilization_pct"], json!(37.5));
    assert_eq!(rows[1]["user_id"], bob.user_id);
    assert_eq!(rows[1]["expected_hours"], json!(32));
    assert_eq!(rows[1]["allocated_hours"], json!(0));
    assert_eq!(rows[1]["available_hours"], json!(32));
    assert_eq!(rows[1]["utilization_pct"], json!(0));

    // A member sees only their own row, whatever ids they send.
    let own = ann.get(&url).await;
    assert_eq!(own.status, 200, "{}", own.json);
    let mine = own.json["capacity"].as_array().unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["user_id"], ann.user_id);

    let missing = admin.get("/api/v1/reports/capacity").await;
    assert_eq!(missing.status, 400);
    assert_eq!(
        missing.json["error"],
        "start_date and end_date are required"
    );

    let csv_url = url.replace("capacity?", "capacity.csv?");
    let csv = admin.get(&csv_url).await;
    assert_eq!(csv.status, 200, "{}", csv.json);
    let text = csv.text();
    assert!(text.contains("user_id,username,expected_hours,allocated_hours,time_off_hours,available_hours,utilization_pct"));
    assert!(text.contains("member2,32,12,8,12,37.5"));
    assert!(
        csv.headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("capacity_report_2026-03-02_2026-03-06.csv"))
    );
}

// ---------------------------------------------------------------------------
// Project forecast
// ---------------------------------------------------------------------------

#[tokio::test]
async fn project_forecast_projects_velocity_budget_and_tasks() {
    let app = app().await;
    let admin = app.admin().await;
    let client_id = new_client(&app, "Client A").await;
    let project = new_project(
        &app,
        ProjectSpec {
            name: "Forecast project",
            client_id,
            created_by: Some(admin.user_id),
            hourly_rate: None,
            estimated_hours: Some(100_000),
            budget_amount: Some(10_000_000),
        },
    )
    .await;
    work(
        &app,
        admin.user_id,
        Some(project),
        "2026-03-02",
        4 * 3600,
        true,
        None,
    )
    .await;
    work(
        &app,
        admin.user_id,
        Some(project),
        "2026-03-03",
        2 * 3600,
        true,
        None,
    )
    .await;
    new_task(
        &app,
        project,
        "Done task",
        admin.user_id,
        None,
        None,
        "done",
    )
    .await;
    new_task(
        &app,
        project,
        "Late task",
        admin.user_id,
        None,
        Some("2026-03-01"),
        "todo",
    )
    .await;
    new_task(
        &app,
        project,
        "Dropped",
        admin.user_id,
        None,
        None,
        "cancelled",
    )
    .await;

    let reply = admin
        .get(&format!("/api/projects/{project}/forecast?refresh=true"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ok"], true);
    assert_eq!(reply.json["project_id"], project);
    assert_eq!(reply.json["ai_enabled"], false);
    assert!(reply.json.get("ai").is_none());
    let f = &reply.json["forecast"];
    assert_eq!(f["has_data"], true);
    assert_eq!(f["total_logged_hours"], json!(6));
    assert_eq!(f["days_with_entries"], 2);
    assert_eq!(f["avg_hours_per_active_day"], json!(3));
    assert_eq!(f["first_entry_date"], "2026-03-02");
    assert_eq!(f["last_entry_date"], "2026-03-03");
    assert_eq!(f["elapsed_calendar_days"], 2);
    assert_eq!(f["avg_hours_per_calendar_day"], json!(3));
    assert_eq!(f["velocity_hours_per_day"], json!(3));
    assert_eq!(f["budget_hours"], json!(10));
    assert_eq!(f["budget_amount"], json!(1000));
    assert_eq!(f["hourly_rate"], json!(100));
    assert_eq!(f["hours_remaining"], json!(4));
    assert_eq!(f["budget_used_percent"], 60);
    assert_eq!(f["budget_amount_used"], json!(600));
    assert_eq!(f["budget_amount_remaining"], json!(400));
    assert_eq!(f["at_risk"], false);
    assert_eq!(f["days_to_completion"], 2);
    assert_eq!(f["projected_completion_date"], "2026-03-06");
    assert_eq!(f["project_deadline"], Value::Null);
    assert_eq!(f["days_until_deadline"], Value::Null);
    assert_eq!(f["deadline_risk"], "on_track");
    assert_eq!(f["total_tasks"], 3);
    assert_eq!(f["completed_tasks"], 1);
    assert_eq!(f["open_tasks"], 1);
    assert_eq!(f["overdue_tasks"], 1);
    assert_eq!(f["task_completion_percent"], 33);
    assert_eq!(f["recent_hours_7d"], json!(6));
    assert_eq!(f["prior_hours_7d"], json!(0));
    assert_eq!(f["burn_rate_trend"], "increasing");
    assert_eq!(f["today"], "2026-03-04");
    let daily = f["daily_hours"].as_array().unwrap();
    assert_eq!(daily.len(), 14);
    assert_eq!(daily[0]["date"], "2026-02-19");
    assert_eq!(daily[11], json!({"date": "2026-03-02", "hours": 4}));
    assert_eq!(daily[12], json!({"date": "2026-03-03", "hours": 2}));
    assert_eq!(daily[13], json!({"date": "2026-03-04", "hours": 0}));

    // Same door under /api/v1/.
    let again = admin
        .get(&format!("/api/projects/{project}/forecast?refresh=true"))
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json["forecast"]["total_logged_hours"], json!(6));

    // A project without entries and budget still answers every key.
    let empty_client = new_client(&app, "Client B").await;
    let empty = new_project(
        &app,
        ProjectSpec {
            name: "Empty",
            client_id: empty_client,
            created_by: Some(admin.user_id),
            hourly_rate: None,
            estimated_hours: None,
            budget_amount: None,
        },
    )
    .await;
    let empty_reply = admin
        .get(&format!("/api/projects/{empty}/forecast?refresh=true"))
        .await;
    assert_eq!(empty_reply.status, 200);
    let f = &empty_reply.json["forecast"];
    assert_eq!(f["has_data"], false);
    assert_eq!(f["deadline_risk"], "no_data");
    assert_eq!(f["budget_used_percent"], 0);
    assert_eq!(f["days_to_completion"], Value::Null);
    assert_eq!(f["burn_rate_trend"], "stable");
    assert_eq!(f["daily_hours"].as_array().unwrap().len(), 14);
}

#[tokio::test]
async fn project_forecast_hides_money_and_refuses_a_project_the_person_cannot_see() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let client_id = new_client(&app, "Client A").await;
    let admin_project = new_project(
        &app,
        ProjectSpec {
            name: "Admin project",
            client_id,
            created_by: Some(admin.user_id),
            hourly_rate: Some(500_000),
            estimated_hours: Some(80_000),
            budget_amount: Some(8_000_000),
        },
    )
    .await;

    // The admin warms the short cache of the forecast; the member still may not receive it: 404, not 403.
    assert_eq!(
        admin
            .get(&format!(
                "/api/projects/{admin_project}/forecast?refresh=true"
            ))
            .await
            .status,
        200
    );
    let hidden = ann
        .get(&format!("/api/projects/{admin_project}/forecast"))
        .await;
    assert_eq!(hidden.status, 404);

    let own_client = new_client(&app, "Own client").await;
    let own = new_project(
        &app,
        ProjectSpec {
            name: "Own project",
            client_id: own_client,
            created_by: Some(ann.user_id),
            hourly_rate: Some(500_000),
            estimated_hours: Some(80_000),
            budget_amount: Some(8_000_000),
        },
    )
    .await;
    work(
        &app,
        ann.user_id,
        Some(own),
        "2026-03-02",
        8 * 3600,
        true,
        None,
    )
    .await;

    let reply = ann
        .get(&format!("/api/projects/{own}/forecast?refresh=true"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let f = &reply.json["forecast"];
    // Prices and amounts are hidden for a person without see_prices.
    assert_eq!(f["budget_amount"], Value::Null);
    assert_eq!(f["hourly_rate"], Value::Null);
    assert_eq!(f["budget_amount_used"], Value::Null);
    assert_eq!(f["budget_amount_remaining"], Value::Null);
    // Hours and shares stay.
    assert_eq!(f["budget_hours"], json!(8));
    assert_eq!(f["total_logged_hours"], json!(8));
    assert_eq!(f["budget_used_percent"], 100);
    assert_eq!(f["at_risk"], true);
    assert_eq!(f["hours_remaining"], json!(0));
    assert_eq!(f["days_to_completion"], 0);
    assert_eq!(f["projected_completion_date"], "2026-03-04");

    let missing = admin.get("/api/projects/999/forecast").await;
    assert_eq!(missing.status, 404);
}

#[tokio::test]
async fn project_forecast_cache_ai_narrative_and_parse_errors() {
    use twb_core::axum::routing::post;

    let app = app().await;
    let admin = app.admin().await;
    let client_id = new_client(&app, "Client A").await;
    // A high id, so that the short cache of the program cannot mix it with other tests.
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO projects (id, name, client_id, hourly_rate, estimated_hours, budget_amount,
                     created_by, created_at, updated_at)
                 VALUES (9001, 'Cached', ?1, 500000, 80000, 8000000, ?2, ?3, ?3)",
                twb_core::rusqlite::params![client_id, admin.user_id, now],
            )?;
            Ok(9001i64)
        })
        .await;
    work(
        &app,
        admin.user_id,
        Some(project),
        "2026-03-02",
        4 * 3600,
        true,
        None,
    )
    .await;

    let first = admin
        .get(&format!("/api/projects/{project}/forecast?refresh=true"))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["forecast"]["total_logged_hours"], json!(4));
    // A new entry does not show until the cache is refreshed.
    work(
        &app,
        admin.user_id,
        Some(project),
        "2026-03-03",
        2 * 3600,
        true,
        None,
    )
    .await;
    let cached = admin
        .get(&format!("/api/projects/{project}/forecast"))
        .await;
    assert_eq!(cached.json["forecast"]["total_logged_hours"], json!(4));
    let fresh = admin
        .get(&format!("/api/projects/{project}/forecast?refresh=true"))
        .await;
    assert_eq!(fresh.json["forecast"]["total_logged_hours"], json!(6));

    // AI helper off: a clear error code, still with the numbers.
    let off = admin
        .get(&format!(
            "/api/projects/{project}/forecast?ai=true&refresh=true"
        ))
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    assert_eq!(off.json["ai"]["ok"], false);
    assert_eq!(off.json["ai"]["error"], "ai_disabled");
    assert_eq!(off.json["ai"]["error_code"], "ai_disabled");
    assert_eq!(off.json["ai"]["narrative"], Value::Null);
    assert_eq!(off.json["ai"]["risks"], json!([]));

    // Switched on but not configured.
    app.write(|tx| {
        tx.execute(
            "UPDATE settings SET ai_enabled = 1, ai_provider = 'openai_compatible',
                 ai_base_url = '', ai_model = '', ai_api_key = ''",
            [],
        )?;
        Ok(())
    })
    .await;
    let unconfigured = admin
        .get(&format!(
            "/api/projects/{project}/forecast?ai=true&refresh=true"
        ))
        .await;
    assert_eq!(unconfigured.json["ai"]["error_code"], "ai_not_configured");
    assert_eq!(unconfigured.json["ai_enabled"], true);

    // A stand-in model answers with a fenced JSON object.
    let stand_in = app
        .stand_in(
            twb_core::axum::Router::new().route(
                "/v1/chat/completions",
                post(|| async {
                    twb_core::serde_json::json!({
                        "choices": [{"message": {"content":
                            "```json\n{\"narrative\": \" Looks fine. \", \"risks\": [\"r1\", \"r2\", \"r3\", \"r4\"], \"recommendations\": [\"c1\"]}\n```"
                        }}]
                    })
                    .to_string()
                }),
            ),
        )
        .await;
    assert!(stand_in.starts_with("http://127.0.0.1:"));
    app.write(|tx| {
        tx.execute(
            "UPDATE settings SET ai_enabled = 1, ai_provider = 'openai_compatible',
                 ai_base_url = 'https://ai.example.test', ai_model = 'test-model', ai_api_key = 'key'",
            [],
        )?;
        Ok(())
    })
    .await;
    let with_ai = admin
        .get(&format!(
            "/api/projects/{project}/forecast?ai=true&refresh=true"
        ))
        .await;
    assert_eq!(with_ai.status, 200, "{}", with_ai.json);
    assert_eq!(with_ai.json["ai"]["ok"], true);
    assert_eq!(with_ai.json["ai"]["narrative"], "Looks fine.");
    assert_eq!(with_ai.json["ai"]["risks"], json!(["r1", "r2", "r3"]));
    assert_eq!(with_ai.json["ai"]["recommendations"], json!(["c1"]));
    assert_eq!(with_ai.json["ai"]["error"], Value::Null);
    assert_eq!(with_ai.json["ai"]["error_code"], Value::Null);

    // A reply that is not JSON is reported, not kept as the narrative.
    let stand_in = app
        .stand_in(twb_core::axum::Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                twb_core::serde_json::json!({
                    "choices": [{"message": {"content": "I cannot help with that."}}]
                })
                .to_string()
            }),
        ))
        .await;
    assert!(stand_in.starts_with("http://127.0.0.1:"));
    let bad = admin
        .get(&format!(
            "/api/projects/{project}/forecast?ai=true&refresh=true"
        ))
        .await;
    assert_eq!(bad.json["ai"]["ok"], false);
    assert_eq!(bad.json["ai"]["error_code"], "ai_parse_error");
    assert_eq!(bad.json["ai"]["error"], "ai_parse_error");
    assert_eq!(bad.json["ai"]["narrative"], Value::Null);
}

// ---------------------------------------------------------------------------
// Analytics forecasts and resource allocation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn analytics_forecasts_are_admin_only_for_the_org_and_scope_hours() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(admin.user_id), None).await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-02",
        4 * 3600,
        true,
        None,
    )
    .await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-03",
        2 * 3600,
        false,
        None,
    )
    .await;
    work(
        &app,
        bob.user_id,
        Some(project),
        "2026-03-03",
        4 * 3600,
        true,
        None,
    )
    .await;

    let org = admin
        .get("/api/analytics/org-forecast?days=10&forecast_weeks=2")
        .await;
    assert_eq!(org.status, 200, "{}", org.json);
    assert_eq!(org.json["historical_billable_ratio"], json!(0.8));
    assert_eq!(org.json["avg_weekly_hours"], json!(7));
    assert_eq!(
        org.json["projected_billable_hours_per_week"],
        json!([5.6, 5.6])
    );

    let not_admin = ann.get("/api/v1/analytics/org-forecast?days=10").await;
    assert_eq!(not_admin.status, 403);
    let bad = admin.get("/api/analytics/org-forecast?days=x").await;
    assert_eq!(bad.status, 400);

    // Hours forecast: the admin sees everybody, a member only their own hours.
    let all = admin
        .get("/api/v1/analytics/hours-forecast?days=9&forecast_days=2")
        .await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert_eq!(all.json["method"], "linear_regression");
    let labels = all.json["historical"]["labels"].as_array().unwrap();
    assert_eq!(labels.len(), 10);
    assert_eq!(labels[0], "2026-02-23");
    assert_eq!(labels[9], "2026-03-04");
    assert_eq!(all.json["historical"]["data"][7], json!(4));
    assert_eq!(all.json["historical"]["data"][8], json!(6));
    assert_eq!(all.json["historical"]["data"][9], json!(0));
    assert_eq!(all.json["avg_daily_hours"], json!(1.43));
    assert_eq!(
        all.json["forecast"]["labels"],
        json!(["2026-03-05", "2026-03-06"])
    );
    assert_eq!(all.json["forecast"]["data"], json!([3.07, 3.44]));
    assert_eq!(all.json["forecast"]["lower"], json!([0.45, 0.71]));
    assert_eq!(all.json["forecast"]["upper"], json!([5.68, 6.17]));

    let mine = ann
        .get("/api/analytics/hours-forecast?days=9&forecast_days=2")
        .await;
    assert_eq!(mine.status, 200, "{}", mine.json);
    assert_eq!(mine.json["historical"]["data"][7], json!(4));
    assert_eq!(mine.json["historical"]["data"][8], json!(2));
    assert_eq!(mine.json["avg_daily_hours"], json!(0.86));
    assert_eq!(mine.json["forecast"]["data"], json!([1.73, 1.94]));

    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["analytics"]"#))
        .await;
    let closed = admin.get("/api/analytics/hours-forecast").await;
    assert_eq!(closed.status, 403);
    assert_eq!(closed.json["code"], "module_disabled");
}

#[tokio::test]
async fn resource_allocation_shows_people_cost_to_editors_and_hides_it_from_others() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(admin.user_id), Some(500_000)).await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-02",
        2 * 3600,
        true,
        Some(600_000),
    )
    .await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-03",
        3600,
        true,
        None,
    )
    .await;
    work(
        &app,
        bob.user_id,
        Some(project),
        "2026-03-02",
        4 * 3600,
        true,
        None,
    )
    .await;
    // Not billable and too old: left out.
    work(
        &app,
        bob.user_id,
        Some(project),
        "2026-03-02",
        5 * 3600,
        false,
        None,
    )
    .await;
    work(
        &app,
        bob.user_id,
        Some(project),
        "2026-02-20",
        5 * 3600,
        true,
        None,
    )
    .await;

    let reply = admin
        .get(&format!("/api/budget/resource-allocation/{project}?days=7"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["period_days"], 7);
    assert_eq!(reply.json["start_date"], "2026-02-25");
    assert_eq!(reply.json["end_date"], "2026-03-04");
    assert_eq!(reply.json["hourly_rate"], json!(50));
    assert_eq!(reply.json["total_hours"], json!(7));
    assert_eq!(reply.json["total_cost"], json!(370));
    let users = reply.json["users"].as_array().unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[0]["user_id"], bob.user_id);
    assert_eq!(users[0]["hours"], json!(4));
    assert_eq!(users[0]["cost"], json!(200));
    assert_eq!(users[0]["entry_count"], 1);
    assert_eq!(users[0]["average_hours_per_entry"], json!(4));
    assert_eq!(users[0]["cost_percentage"], json!(54.1));
    assert_eq!(users[0]["hours_percentage"], json!(57.1));
    assert_eq!(users[1]["user_id"], ann.user_id);
    assert_eq!(users[1]["hours"], json!(3));
    assert_eq!(users[1]["cost"], json!(170));
    assert_eq!(users[1]["entry_count"], 2);
    assert_eq!(users[1]["average_hours_per_entry"], json!(1.5));
    assert_eq!(users[1]["cost_percentage"], json!(45.9));
    assert_eq!(users[1]["hours_percentage"], json!(42.9));

    // The member has time on the project but may not open it: 404.
    let hidden = ann
        .get(&format!("/api/budget/resource-allocation/{project}"))
        .await;
    assert_eq!(hidden.status, 404);
    assert_eq!(
        admin
            .get("/api/budget/resource-allocation/999")
            .await
            .status,
        404
    );

    // The member's own project: allowed, but hours x project rate; the money is hidden.
    let own = simple_project(&app, "Own", Some(ann.user_id), Some(500_000)).await;
    work(
        &app,
        ann.user_id,
        Some(own),
        "2026-03-02",
        2 * 3600,
        true,
        None,
    )
    .await;
    let own_reply = ann
        .get(&format!("/api/budget/resource-allocation/{own}?days=7"))
        .await;
    assert_eq!(own_reply.status, 200, "{}", own_reply.json);
    assert_eq!(own_reply.json["users"][0]["hours"], json!(2));
    assert_eq!(own_reply.json["users"][0]["cost"], Value::Null);
    assert_eq!(own_reply.json["total_cost"], Value::Null);
    assert_eq!(own_reply.json["hourly_rate"], Value::Null);
    assert_eq!(own_reply.json["total_hours"], json!(2));
    assert_eq!(own_reply.json["users"][0]["hours_percentage"], json!(100));

    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["budget_alerts"]"#))
        .await;
    let closed = admin
        .get(&format!("/api/budget/resource-allocation/{project}"))
        .await;
    assert_eq!(closed.status, 403);
    assert_eq!(closed.json["code"], "module_disabled");
}

// ---------------------------------------------------------------------------
// Team schedule and planning board
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_old_team_schedule_lists_due_tasks_and_allocates_a_task() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(admin.user_id), None).await;
    let t1 = new_task(
        &app,
        project,
        "Design",
        admin.user_id,
        Some(40_000),
        Some("2026-03-03"),
        "todo",
    )
    .await;
    let t2 = new_task(
        &app,
        project,
        "Test",
        admin.user_id,
        None,
        Some("2026-03-05"),
        "todo",
    )
    .await;
    assign_task(&app, t1, ann.user_id).await;
    assign_task(&app, t1, bob.user_id).await;
    assign_task(&app, t2, ann.user_id).await;
    work(
        &app,
        ann.user_id,
        Some(project),
        "2026-03-03",
        2 * 3600,
        true,
        None,
    )
    .await;
    // A task due next week is not in this week.
    new_task(
        &app,
        project,
        "Later",
        admin.user_id,
        Some(100_000),
        Some("2026-03-10"),
        "todo",
    )
    .await;

    let reply = manager
        .get("/api/v1/resource-scheduling?week_of=2026-03-04")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["week_start"], "2026-03-02");
    let days = reply.json["days"].as_array().unwrap();
    assert_eq!(days.len(), 7);
    assert_eq!(days[0], "2026-03-02");
    assert_eq!(days[6], "2026-03-08");
    let lanes = reply.json["lanes"].as_array().unwrap();
    let ann_lane = lanes.iter().find(|l| l["user_id"] == ann.user_id).unwrap();
    assert_eq!(ann_lane["username"], "member3");
    let cells = ann_lane["cells"].as_array().unwrap();
    assert_eq!(cells[1]["date"], "2026-03-03");
    assert_eq!(cells[1]["task_ids"], json!([t1]));
    assert_eq!(cells[1]["planned_hours"], json!(4));
    assert_eq!(cells[1]["actual_hours"], json!(2));
    assert_eq!(cells[1]["capacity"], json!(8));
    assert_eq!(cells[1]["over_capacity"], false);
    assert_eq!(cells[3]["task_ids"], json!([t2]));
    assert_eq!(cells[3]["planned_hours"], json!(0));
    let bob_lane = lanes.iter().find(|l| l["user_id"] == bob.user_id).unwrap();
    assert_eq!(bob_lane["cells"][1]["planned_hours"], json!(4));
    let allocations = reply.json["allocations"].as_array().unwrap();
    assert_eq!(allocations.len(), 3);
    assert_eq!(
        allocations[0],
        json!({"user_id": ann.user_id, "task_id": t1, "project_id": project, "date": "2026-03-03",
               "planned_hours": 4, "task_name": "Design"})
    );

    // Filter by person; and a member sees only their own lane.
    let only_bob = manager
        .get(&format!(
            "/api/v1/resource-scheduling?week_of=2026-03-04&user_id={}",
            bob.user_id
        ))
        .await;
    assert_eq!(only_bob.status, 200);
    let lanes = only_bob.json["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0]["user_id"], bob.user_id);

    let own = ann
        .get(&format!(
            "/api/v1/resource-scheduling?week_of=2026-03-04&user_id={}",
            bob.user_id
        ))
        .await;
    assert_eq!(own.status, 200);
    let lanes = own.json["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0]["user_id"], ann.user_id);

    let bad = manager
        .get("/api/v1/resource-scheduling?week_of=soon")
        .await;
    assert_eq!(bad.status, 400);
    assert!(bad.json["fields"]["week_of"].is_string());

    // Allocating a task to a person moves the due date, adds the person and sets the hours.
    let made = manager
        .post(
            "/api/v1/resource-scheduling/allocations",
            json!({"task_id": t2, "user_id": bob.user_id, "date": "2026-03-06", "estimated_hours": 3}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(
        made.json["allocation"],
        json!({"user_id": bob.user_id, "task_id": t2, "project_id": project, "date": "2026-03-06",
               "planned_hours": 3, "task_name": "Test"})
    );
    let (due, hours): (String, i64) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT due_date, estimated_hours FROM tasks WHERE id = ?1",
                [t2],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(due, "2026-03-06");
    assert_eq!(hours, 3 * 10_000);
    let assigned = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT user_id FROM task_assignees WHERE task_id = ?1 ORDER BY user_id",
            )?;
            Ok(q.query_map([t2], |x| x.get::<_, i64>(0))?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await;
    assert!(assigned.contains(&bob.user_id));
    assert!(assigned.contains(&ann.user_id));

    let missing = manager
        .post("/api/v1/resource-scheduling/allocations", json!({}))
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json["fields"]["task_id"], "Required");
    assert_eq!(missing.json["fields"]["user_id"], "Required");
    assert_eq!(missing.json["fields"]["date"], "Required (YYYY-MM-DD)");

    let bad_date = manager
        .post(
            "/api/v1/resource-scheduling/allocations",
            json!({"task_id": t2, "user_id": bob.user_id, "date": "tomorrow"}),
        )
        .await;
    assert_eq!(bad_date.status, 400);
    assert_eq!(
        bad_date.json["fields"]["date"],
        "Invalid date; use YYYY-MM-DD"
    );

    let bad_hours = manager
        .post(
            "/api/v1/resource-scheduling/allocations",
            json!({"task_id": t2, "user_id": bob.user_id, "date": "2026-03-06", "estimated_hours": "many"}),
        )
        .await;
    assert_eq!(bad_hours.status, 400);
    assert_eq!(
        bad_hours.json["fields"]["estimated_hours"],
        "Must be a number"
    );

    let no_task = manager
        .post(
            "/api/v1/resource-scheduling/allocations",
            json!({"task_id": 999, "user_id": bob.user_id, "date": "2026-03-06"}),
        )
        .await;
    assert_eq!(no_task.status, 404);

    let no_user = manager
        .post(
            "/api/v1/resource-scheduling/allocations",
            json!({"task_id": t2, "user_id": 999, "date": "2026-03-06"}),
        )
        .await;
    assert_eq!(no_user.status, 404);

    // The member is assigned to the task but may not edit it: 403.
    let forbidden = ann
        .post(
            "/api/v1/resource-scheduling/allocations",
            json!({"task_id": t1, "user_id": bob.user_id, "due_date": "2026-03-09"}),
        )
        .await;
    assert_eq!(forbidden.status, 403);
}

#[tokio::test]
async fn planning_board_counts_real_hours_leave_holidays_milestones_and_open_places() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(admin.user_id), None).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO company_holidays (name, start_date, end_date, enabled, created_at, updated_at)
             VALUES ('Office day', '2026-03-04', '2026-03-04', 1, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO leave_types (name, code, created_at, updated_at) VALUES ('Vacation', 'VAC', ?1, ?1)",
            [now],
        )?;
        let leave_type = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, requested_hours,
                 status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-02', '2026-03-03', 160000, 'approved', ?3, ?3)",
            twb_core::rusqlite::params![ann.user_id, leave_type, now],
        )?;
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, requested_hours,
                 status, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-05', '2026-03-05', 80000, 'pending', ?3, ?3)",
            twb_core::rusqlite::params![bob.user_id, leave_type, now],
        )?;
        tx.execute(
            "INSERT INTO milestones (project_id, name, due_date, status, created_at, updated_at)
             VALUES (?1, 'Phase 1', '2026-03-05', 'upcoming', ?2, ?2)",
            twb_core::rusqlite::params![project, now],
        )?;
        Ok(())
    })
    .await;
    let task = new_task(
        &app,
        project,
        "Kickoff",
        admin.user_id,
        Some(20_000),
        Some("2026-03-02"),
        "todo",
    )
    .await;
    assign_task(&app, task, bob.user_id).await;

    let bob_assignment = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"user_id": bob.user_id, "project_id": project, "title": "  Build  ",
                   "start_date": "2026-03-02", "end_date": "2026-03-04", "hours_per_day": 4}),
        )
        .await;
    assert_eq!(bob_assignment.status, 201, "{}", bob_assignment.json);
    assert_eq!(bob_assignment.json["assignment"]["title"], "Build");
    assert_eq!(bob_assignment.json["assignment"]["project_name"], "Harbour");
    let bob_assignment_id = bob_assignment.json["assignment"]["id"].as_i64().unwrap();

    let ann_assignment = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"user_id": ann.user_id, "project_id": project, "task_id": task,
                   "start_date": "2026-03-05", "end_date": "2026-03-05", "hours_per_day": 2}),
        )
        .await;
    assert_eq!(ann_assignment.status, 201, "{}", ann_assignment.json);
    // Without a title the task name is shown.
    assert_eq!(ann_assignment.json["assignment"]["title"], "Kickoff");

    let open = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": project, "title": "Open slot",
                   "start_date": "2026-03-05", "end_date": "2026-03-06", "hours_per_day": 6}),
        )
        .await;
    assert_eq!(open.status, 201, "{}", open.json);
    assert_eq!(open.json["assignment"]["user_id"], Value::Null);

    let reply = manager
        .get("/api/v1/planning/schedule?week_of=2026-03-04&view=week")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["can_edit"], true);
    assert_eq!(reply.json["start_date"], "2026-03-02");
    assert_eq!(reply.json["end_date"], "2026-03-08");
    assert_eq!(reply.json["days"].as_array().unwrap().len(), 7);
    assert_eq!(reply.json["holidays"].as_array().unwrap().len(), 1);
    assert_eq!(reply.json["milestones"].as_array().unwrap().len(), 1);
    assert_eq!(reply.json["milestones"][0]["name"], "Phase 1");
    assert_eq!(reply.json["milestones"][0]["due_date"], "2026-03-05");
    assert!(
        reply.json["projects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == project && p["name"] == "Harbour")
    );
    let lanes = reply.json["lanes"].as_array().unwrap();
    // bob: 4h/day on Mon and Tue (Wed is a holiday) + 2h task due Monday.
    let bob_lane = lanes.iter().find(|l| l["user_id"] == bob.user_id).unwrap();
    let cells = bob_lane["cells"].as_array().unwrap();
    assert_eq!(cells[0]["date"], "2026-03-02");
    assert_eq!(cells[0]["planned_hours"], json!(6));
    assert_eq!(cells[0]["capacity_hours"], json!(8));
    assert_eq!(cells[0]["busy_percent"], 75);
    assert_eq!(cells[0]["over_capacity"], false);
    assert_eq!(cells[0]["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(cells[0]["assignments"][0]["title"], "Build");
    assert_eq!(cells[1]["planned_hours"], json!(4));
    assert_eq!(cells[1]["busy_percent"], 50);
    assert_eq!(cells[2]["is_holiday"], true);
    assert_eq!(cells[2]["holiday_name"], "Office day");
    assert_eq!(cells[2]["capacity_hours"], json!(0));
    assert_eq!(cells[2]["planned_hours"], json!(0));
    assert_eq!(cells[2]["busy_percent"], 0);
    assert_eq!(cells[3]["capacity_hours"], json!(8));
    assert_eq!(cells[3]["planned_hours"], json!(0));
    assert_eq!(bob_lane["capacity_hours"], json!(32));
    assert_eq!(bob_lane["planned_hours"], json!(10));

    // ann: 16h of approved leave over two working days -> 8h each day, no capacity left.
    let ann_lane = lanes.iter().find(|l| l["user_id"] == ann.user_id).unwrap();
    let cells = ann_lane["cells"].as_array().unwrap();
    assert_eq!(cells[0]["leave_hours"], json!(8));
    assert_eq!(cells[0]["capacity_hours"], json!(0));
    assert_eq!(cells[0]["leave"][0]["leave_type"], "Vacation");
    assert_eq!(cells[1]["leave_hours"], json!(8));
    assert_eq!(cells[3]["leave_hours"], json!(0));
    assert_eq!(cells[3]["planned_hours"], json!(2));
    assert_eq!(cells[3]["busy_percent"], 25);
    assert_eq!(cells[3]["assignments"][0]["title"], "Kickoff");

    // The open lane is last, with the place that has no person yet.
    let open_lane = lanes.iter().find(|l| l["is_open"] == true).unwrap();
    assert_eq!(open_lane["user_id"], Value::Null);
    let cells = open_lane["cells"].as_array().unwrap();
    assert_eq!(cells[3]["planned_hours"], json!(6));
    assert_eq!(cells[4]["planned_hours"], json!(6));
    assert_eq!(cells[5]["planned_hours"], json!(0));
    assert_eq!(cells[3]["assignments"][0]["title"], "Open slot");
    assert_eq!(open_lane["planned_hours"], json!(12));

    // Day view shows one day.
    let day = manager
        .get("/api/v1/planning/schedule?week_of=2026-03-02&view=day")
        .await;
    assert_eq!(day.status, 200, "{}", day.json);
    assert_eq!(day.json["view"], "day");
    assert_eq!(day.json["days"], json!(["2026-03-02"]));
    assert_eq!(day.json["start_date"], "2026-03-02");
    assert_eq!(day.json["end_date"], "2026-03-02");

    // A member sees only their own lane and assignments, and no open places.
    let as_ann = ann
        .get("/api/v1/planning/schedule?week_of=2026-03-04")
        .await;
    assert_eq!(as_ann.status, 200, "{}", as_ann.json);
    assert_eq!(as_ann.json["can_edit"], false);
    let lanes = as_ann.json["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0]["user_id"], ann.user_id);
    let titles: Vec<&str> = lanes[0]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["assignments"].as_array().unwrap())
        .map(|a| a["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, vec!["Kickoff"]);
    assert!(lanes.iter().all(|l| l["is_open"] == false));

    let as_bob = bob
        .get(&format!(
            "/api/v1/planning/schedule?week_of=2026-03-04&user_id={}",
            ann.user_id
        ))
        .await;
    assert_eq!(as_bob.status, 200);
    let lanes = as_bob.json["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0]["user_id"], bob.user_id);
    // Filtering one person as a planner hides the open lane too.
    let only_bob = manager
        .get(&format!(
            "/api/v1/planning/schedule?week_of=2026-03-04&user_id={}",
            bob.user_id
        ))
        .await;
    let lanes = only_bob.json["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0]["user_id"], bob.user_id);

    // More than one person: their lanes show together and the open lane is hidden.
    let two = manager
        .get(&format!(
            "/api/v1/planning/schedule?week_of=2026-03-04&user_id={}&user_id={}",
            ann.user_id, bob.user_id
        ))
        .await;
    assert_eq!(two.status, 200, "{}", two.json);
    let lanes = two.json["lanes"].as_array().unwrap();
    assert_eq!(lanes.len(), 2, "{}", two.json);
    let ids: Vec<i64> = lanes
        .iter()
        .map(|l| l["user_id"].as_i64().unwrap())
        .collect();
    assert!(
        ids.contains(&ann.user_id) && ids.contains(&bob.user_id),
        "{ids:?}"
    );
    assert!(lanes.iter().all(|l| l["is_open"] == false));
    let comma = manager
        .get(&format!(
            "/api/v1/planning/schedule?week_of=2026-03-04&user_ids={},{}",
            ann.user_id, bob.user_id
        ))
        .await;
    assert_eq!(comma.status, 200, "{}", comma.json);
    assert_eq!(comma.json["lanes"].as_array().unwrap().len(), 2);

    let _ = (bob_assignment_id, open);
}

#[tokio::test]
async fn planning_board_flags_a_person_who_has_too_much_work() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let ann = app.member().await;
    let project = simple_project(&app, "Overloaded", Some(admin.user_id), None).await;

    let created = manager
        .post(
            "/api/v1/planning/assignments",
            json!({
                "user_id": ann.user_id,
                "project_id": project,
                "title": "Crunch",
                "start_date": "2026-03-02",
                "end_date": "2026-03-02",
                "hours_per_day": 10
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);

    let board = manager
        .get("/api/v1/planning/schedule?week_of=2026-03-02")
        .await;
    assert_eq!(board.status, 200, "{}", board.json);
    let lanes = board.json["lanes"].as_array().unwrap();
    let ann_lane = lanes.iter().find(|l| l["user_id"] == ann.user_id).unwrap();
    let monday = &ann_lane["cells"][0];
    assert_eq!(monday["planned_hours"], json!(10));
    assert_eq!(monday["capacity_hours"], json!(8));
    assert_eq!(monday["busy_percent"], 125);
    assert_eq!(monday["over_capacity"], true);
}

#[tokio::test]
async fn planning_assignments_are_made_moved_assigned_and_deleted_by_planners_only() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let project = simple_project(&app, "Harbour", Some(admin.user_id), None).await;
    let other = simple_project(&app, "Other", Some(admin.user_id), None).await;
    let task = new_task(&app, project, "Build", admin.user_id, None, None, "todo").await;

    // A member may not write.
    let denied = ann
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": project, "start_date": "2026-03-02", "end_date": "2026-03-02", "hours_per_day": 8}),
        )
        .await;
    assert_eq!(denied.status, 403);

    // Wrong input says which field.
    let wrong_project = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": 999, "start_date": "2026-03-02", "end_date": "2026-03-02", "hours_per_day": 8}),
        )
        .await;
    assert_eq!(wrong_project.status, 400);
    assert!(wrong_project.json["fields"]["project_id"].is_string());
    let wrong_task = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": project, "task_id": {
                "placeholder": 1
            }}),
        )
        .await;
    assert_eq!(wrong_task.status, 400);
    let task_of_other = new_task(&app, other, "Elsewhere", admin.user_id, None, None, "todo").await;
    let wrong_task = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": project, "task_id": task_of_other,
                   "start_date": "2026-03-02", "end_date": "2026-03-02", "hours_per_day": 8}),
        )
        .await;
    assert_eq!(wrong_task.status, 400);
    assert!(wrong_task.json["fields"]["task_id"].is_string());
    let bad_end = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": project, "start_date": "2026-03-03", "end_date": "2026-03-02", "hours_per_day": 8}),
        )
        .await;
    assert_eq!(bad_end.status, 400);
    assert!(bad_end.json["fields"]["end_date"].is_string());
    let bad_hours = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": project, "start_date": "2026-03-02", "end_date": "2026-03-02", "hours_per_day": 25}),
        )
        .await;
    assert_eq!(bad_hours.status, 400);
    assert!(bad_hours.json["fields"]["hours_per_day"].is_string());

    let made = manager
        .post(
            "/api/v1/planning/assignments",
            json!({"user_id": bob.user_id, "project_id": project, "task_id": task,
                   "title": "Build", "notes": "  careful  ",
                   "start_date": "2026-03-02", "end_date": "2026-03-03", "hours_per_day": 6}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["assignment"]["id"].as_i64().unwrap();
    assert_eq!(made.json["assignment"]["notes"], "careful");

    // Move it to another person and longer days.
    let moved = manager
        .put(
            &format!("/api/v1/planning/assignments/{id}"),
            json!({"user_id": ann.user_id, "start_date": "2026-03-05", "end_date": "2026-03-06"}),
        )
        .await;
    assert_eq!(moved.status, 200, "{}", moved.json);
    assert_eq!(moved.json["assignment"]["user_id"], ann.user_id);
    assert_eq!(moved.json["assignment"]["start_date"], "2026-03-05");
    assert_eq!(moved.json["assignment"]["end_date"], "2026-03-06");
    assert_eq!(moved.json["assignment"]["hours_per_day"], json!(6));

    // Sending null for the person makes it an open place; null for the title clears it.
    let opened = manager
        .patch(
            &format!("/api/v1/planning/assignments/{id}"),
            json!({"user_id": null, "title": null}),
        )
        .await;
    assert_eq!(opened.status, 200, "{}", opened.json);
    assert_eq!(opened.json["assignment"]["user_id"], Value::Null);
    // No title and a task: the task name shows.
    assert_eq!(opened.json["assignment"]["title"], "Build");

    // Changing the project drops a task of the old project.
    let repointed = manager
        .put(
            &format!("/api/v1/planning/assignments/{id}"),
            json!({"project_id": other}),
        )
        .await;
    assert_eq!(repointed.status, 200, "{}", repointed.json);
    assert_eq!(repointed.json["assignment"]["task_id"], Value::Null);
    assert_eq!(repointed.json["assignment"]["title"], "Other");

    // Events were written for the board.
    let events = app.events().await;
    let names: Vec<&str> = events.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"planning.assignment.created"));
    assert!(names.contains(&"planning.assignment.updated"));
    assert!(
        events
            .iter()
            .any(|(name, data)| name == "planning.assignment.created" && data["id"] == id)
    );

    let deleted = manager
        .delete(&format!("/api/v1/planning/assignments/{id}"))
        .await;
    assert_eq!(deleted.status, 204);
    assert!(
        app.events()
            .await
            .iter()
            .any(|(name, _)| name == "planning.assignment.deleted")
    );
    let again = manager
        .delete(&format!("/api/v1/planning/assignments/{id}"))
        .await;
    assert_eq!(again.status, 404);
    let board = manager
        .get("/api/v1/planning/schedule?week_of=2026-03-04")
        .await;
    let found = board.json["lanes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|l| l["cells"].as_array().unwrap())
        .flat_map(|c| c["assignments"].as_array().unwrap())
        .any(|a| a["id"] == id);
    assert!(!found);
}

#[tokio::test]
async fn api_key_scopes_and_disabled_modules_guard_the_planning_doors() {
    let app = app().await;
    let admin = app.admin().await;
    let client_id = new_client(&app, "Client A").await;
    let project = new_project(
        &app,
        ProjectSpec {
            name: "Scoped",
            client_id,
            created_by: Some(admin.user_id),
            hourly_rate: None,
            estimated_hours: None,
            budget_amount: None,
        },
    )
    .await;

    let read_reports = app.api_key(&admin, &["read:reports"]).await;
    assert_eq!(
        read_reports
            .get("/api/v1/reports/capacity?start_date=2026-03-02&end_date=2026-03-06")
            .await
            .status,
        200
    );
    let read_projects = app.api_key(&admin, &["read:projects"]).await;
    assert_eq!(
        read_projects
            .get("/api/v1/reports/capacity?start_date=2026-03-02&end_date=2026-03-06")
            .await
            .status,
        403
    );
    assert_eq!(
        read_projects
            .get("/api/v1/resource-scheduling")
            .await
            .status,
        200
    );
    // The forecast door takes no API key (as before).
    assert_eq!(
        read_projects
            .get(&format!("/api/projects/{project}/forecast"))
            .await
            .status,
        403
    );
    let write_tasks = app.api_key(&admin, &["write:tasks"]).await;
    assert_eq!(
        write_tasks.get("/api/v1/resource-scheduling").await.status,
        403
    );
    let allocated = write_tasks
        .post(
            "/api/v1/planning/assignments",
            json!({"project_id": project, "start_date": "2026-03-02", "end_date": "2026-03-02", "hours_per_day": 4}),
        )
        .await;
    assert_eq!(allocated.status, 201, "{}", allocated.json);
}
