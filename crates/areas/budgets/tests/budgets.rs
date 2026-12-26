//! Budgets and alerts, through the real doors.

use twb_core::Dec4;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const NOW: &str = "2026-03-04T10:00:00Z";

async fn app() -> TestApp {
    let app = TestApp::new(vec![twb_settings::area(), twb_budgets::area()]).await;
    app.write(|tx| tx.set_setting("company_email", "office@example.test"))
        .await;
    app
}

async fn worker(app: &TestApp) -> Client {
    app.with_permissions(&[
        "view_all_projects",
        "view_all_clients",
        "create_time_entries",
    ])
    .await
}

async fn world(app: &TestApp, admin_id: i64, budget: &str, hours: &str) {
    let budget = Dec4::parse(budget).unwrap();
    let hours = Dec4::parse(hours).unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, default_hourly_rate, status, billable, portal_enabled,
                 portal_issues_enabled, prepaid_reset_day, created_at, updated_at)
             VALUES (1, 'Acme', 1000000, 'active', 1, 1, 1, 1, ?1, ?1)",
            [NOW],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, hourly_rate, status,
                 estimated_hours, budget_amount, budget_threshold_percent, created_by, created_at, updated_at)
             VALUES (1, 'Site', 1, 1, 0, 1000000, 'active', ?1, ?2, 80, ?3, ?4, ?4)",
            params![hours, budget, admin_id, NOW],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (1, 1, 'Draw', 'todo', 'medium', ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (2, 1, 'Build', 'todo', 'medium', ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        Ok(())
    })
    .await
}

async fn work(
    app: &TestApp,
    user_id: i64,
    task_id: Option<i64>,
    date: &str,
    seconds: i64,
    rate: Option<&str>,
) {
    let rate = rate.map(|r| Dec4::parse(r).unwrap());
    let date = date.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                 duration_seconds, billable, billable_rate, created_at, updated_at)
             VALUES (?1, 1, ?2, ?3, ?3 || 'T09:00:00Z', ?3 || 'T17:00:00Z', ?4, 1, ?5, ?6, ?6)",
            params![user_id, task_id, date, seconds, rate, NOW],
        )?;
        Ok(())
    })
    .await
}

async fn project_cost(app: &TestApp, amount: &str, date: &str, billable: bool) {
    let amount = Dec4::parse(amount).unwrap();
    let date = date.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO project_costs (project_id, user_id, description, category, amount,
                 currency_code, billable, cost_date, created_at, updated_at)
             VALUES (1, 1, 'Hosting', 'hosting', ?1, 'EUR', ?2, ?3, ?4, ?4)",
            params![amount, billable, date, NOW],
        )?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_budget_status_counts_hours_and_money() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = worker(&app).await;
    world(&app, admin.user_id, "1000", "40").await;
    work(&app, ann.user_id, None, "2026-03-02", 4 * 3600, Some("100")).await;

    let reply = ann.get("/api/budget/status/1").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let status = &reply.json;
    assert_eq!(status["project_name"], "Site");
    // 4 h x 100 = 400 of 1000 = 40%; 4 of 40 h = 10%.
    assert_eq!(status["consumed_percentage"], json!(40));
    assert_eq!(status["status"], "healthy");
    assert_eq!(status["threshold_percent"], 80);
    assert_eq!(status["hours_percentage"], json!(10));
    assert_eq!(status["hours_status"], "healthy");
    // A member without see_prices gets no amount.
    assert_eq!(status["budget_amount"], Value::Null);
    assert_eq!(status["consumed_amount"], Value::Null);
    assert_eq!(status["consumed_hours"], json!(4));

    work(&app, ann.user_id, None, "2026-03-03", 5 * 3600, Some("100")).await;
    let reply = admin.get("/api/budget/status/1").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let status = &reply.json;
    assert_eq!(status["budget_amount"], json!(1000));
    assert_eq!(status["consumed_amount"], json!(900));
    assert_eq!(status["remaining_amount"], json!(100));
    assert_eq!(status["consumed_percentage"], json!(90));
    assert_eq!(status["status"], "critical");
    assert_eq!(status["consumed_hours"], json!(9));

    let summary = admin.get("/api/budget/summary").await;
    assert_eq!(summary.status, 200, "{}", summary.json);
    assert_eq!(summary.json["total_projects"], 1);
    assert_eq!(summary.json["critical"], 1);
    assert_eq!(summary.json["total_budget"], json!(1000));
    assert_eq!(summary.json["total_consumed"], json!(900));
    assert_eq!(summary.json["projects"][0]["project_id"], 1);
}

#[tokio::test]
async fn burn_rate_and_completion_use_time_and_clean_costs() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = worker(&app).await;
    world(&app, admin.user_id, "1000", "40").await;
    work(&app, ann.user_id, None, "2026-03-04", 4 * 3600, Some("100")).await;
    project_cost(&app, "100", "2026-03-04", true).await;
    project_cost(&app, "999", "2026-03-04", false).await; // not billable: not counted

    let burn = admin.get("/api/budget/burn-rate/1?days=30").await;
    assert_eq!(burn.status, 200, "{}", burn.json);
    assert_eq!(burn.json["period_total"], json!(500));
    assert_eq!(burn.json["period_days"], 30);
    assert_eq!(burn.json["start_date"], "2026-02-02");
    assert_eq!(burn.json["end_date"], "2026-03-04");
    assert_eq!(burn.json["daily_burn_rate"], json!(16.67));
    assert_eq!(burn.json["weekly_burn_rate"], json!(116.67));
    assert_eq!(burn.json["monthly_burn_rate"], json!(500));

    let estimate = admin.get("/api/budget/completion-estimate/1?days=30").await;
    assert_eq!(estimate.status, 200, "{}", estimate.json);
    assert_eq!(estimate.json["budget_amount"], json!(1000));
    assert_eq!(estimate.json["consumed_amount"], json!(400));
    assert_eq!(estimate.json["remaining_budget"], json!(600));
    assert_eq!(estimate.json["daily_burn_rate"], json!(16.67));
    assert_eq!(estimate.json["days_remaining"], 35);
    assert_eq!(estimate.json["confidence"], "low");
    assert_eq!(estimate.json["estimated_completion_date"], "2026-04-08");
    assert_eq!(estimate.json["message"], "Based on 30 days of activity");

    // No entries: no estimate.
    let app2 = TestApp::new(vec![twb_settings::area(), twb_budgets::area()]).await;
    let admin2 = app2.admin().await;
    world(&app2, admin2.user_id, "1000", "40").await;
    let none = admin2
        .get("/api/budget/completion-estimate/1?days=30")
        .await;
    assert_eq!(none.status, 200, "{}", none.json);
    assert_eq!(none.json["estimated_completion_date"], Value::Null);
    assert_eq!(none.json["days_remaining"], Value::Null);
    assert_eq!(none.json["confidence"], "low");
    assert_eq!(
        none.json["message"],
        "No recent activity to estimate completion date"
    );
    // No budget: the status door says not found.
    assert_eq!(admin2.get("/api/budget/status/2").await.status, 404);
}

#[tokio::test]
async fn resource_allocation_and_cost_trends_hide_money_without_see_prices() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = worker(&app).await;
    let bob = worker(&app).await;
    world(&app, admin.user_id, "1000", "40").await;
    work(
        &app,
        ann.user_id,
        Some(1),
        "2026-03-02",
        4 * 3600,
        Some("100"),
    )
    .await;
    work(
        &app,
        bob.user_id,
        Some(2),
        "2026-03-03",
        2 * 3600,
        Some("100"),
    )
    .await;
    project_cost(&app, "50", "2026-03-03", true).await;

    let alloc = admin.get("/api/budget/resource-allocation/1?days=30").await;
    assert_eq!(alloc.status, 200, "{}", alloc.json);
    assert_eq!(alloc.json["total_hours"], json!(6));
    assert_eq!(alloc.json["total_cost"], json!(600));
    assert_eq!(alloc.json["hourly_rate"], json!(100));
    assert_eq!(alloc.json["users"][0]["username"], ann.username);
    assert_eq!(alloc.json["users"][0]["hours"], json!(4));
    assert_eq!(alloc.json["users"][0]["cost"], json!(400));
    assert_eq!(alloc.json["users"][0]["cost_percentage"], json!(66.7));
    assert_eq!(alloc.json["users"][1]["cost"], json!(200));

    // A member without see_prices gets no cost.
    let own = ann.get("/api/budget/resource-allocation/1?days=30").await;
    assert_eq!(own.status, 200, "{}", own.json);
    assert_eq!(own.json["users"][0]["hours"], json!(4));
    assert_eq!(own.json["total_cost"], Value::Null);
    assert_eq!(own.json["hourly_rate"], Value::Null);
    assert_eq!(own.json["users"][0]["cost"], Value::Null);

    let trends = admin
        .get("/api/budget/cost-trends/1?days=90&granularity=week")
        .await;
    assert_eq!(trends.status, 200, "{}", trends.json);
    assert_eq!(trends.json["granularity"], "week");
    assert_eq!(trends.json["periods"][0]["period"], "2026-W10");
    assert_eq!(trends.json["periods"][0]["cost"], json!(650));
    assert_eq!(trends.json["trend_direction"], "insufficient_data");
    assert_eq!(trends.json["period_count"], 1);
    assert_eq!(trends.json["average_cost_per_period"], json!(650));

    let bad = admin
        .get("/api/budget/cost-trends/1?granularity=hour")
        .await;
    assert_eq!(bad.status, 400);
    let month = admin
        .get("/api/budget/cost-trends/1?days=90&granularity=month")
        .await;
    assert_eq!(month.json["periods"][0]["period"], "2026-03");
    let day = admin
        .get("/api/budget/cost-trends/1?days=90&granularity=day")
        .await;
    assert_eq!(day.json["periods"][0]["period"], "2026-03-02");
}

#[tokio::test]
async fn alerts_are_made_once_per_limit_and_period_and_mailed() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = worker(&app).await;
    world(&app, admin.user_id, "1000", "40").await;
    work(&app, ann.user_id, None, "2026-03-02", 8 * 3600, Some("100")).await;

    let check = admin.post("/api/budget/check-alerts/1", json!({})).await;
    assert_eq!(check.status, 200, "{}", check.json);
    assert_eq!(check.json["alerts_created"], 1);
    assert_eq!(check.json["alerts"][0]["alert_type"], "warning_80");
    assert_eq!(check.json["alerts"][0]["alert_level"], "warning");
    assert_eq!(
        check.json["alerts"][0]["budget_consumed_percent"],
        json!(80)
    );
    assert_eq!(
        check.json["alerts"][0]["message"],
        "Warning: Project has consumed 80.0% of budget ($800.00 of $1000.00)"
    );
    let mail = app.mails().await;
    assert_eq!(mail.len(), 1);
    assert_eq!(mail[0].to, vec!["office@example.test".to_owned()]);
    assert!(mail[0].text.contains("80.0% of budget"));

    // A second check does nothing.
    let again = admin.post("/api/budget/check-alerts/1", json!({})).await;
    assert_eq!(again.json["alerts_created"], 0);
    assert_eq!(app.mails().await.len(), 1);

    // Only an admin may check.
    assert_eq!(
        ann.post("/api/budget/check-alerts/1", json!({}))
            .await
            .status,
        403
    );

    // The alert is listed and can be acknowledged.
    let list = admin.get("/api/budget/alerts").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["count"], 1);
    let id = list.json["alerts"][0]["id"].as_i64().unwrap();
    // A member who worked on the project sees the alert without money words.
    let own = ann.get("/api/budget/alerts").await;
    assert_eq!(own.json["count"], 1);
    assert_eq!(own.json["alerts"][0]["budget_amount"], Value::Null);
    assert!(
        !own.json["alerts"][0]["message"]
            .as_str()
            .unwrap()
            .contains('$')
    );

    let ack = admin
        .post(&format!("/api/budget/alerts/{id}/acknowledge"), json!({}))
        .await;
    assert_eq!(ack.status, 200, "{}", ack.json);
    assert_eq!(ack.json["message"], "Alert acknowledged successfully");
    assert_eq!(ack.json["alert"]["is_acknowledged"], true);
    assert_eq!(ack.json["alert"]["acknowledged_by"], admin.user_id);
    let again = admin
        .post(&format!("/api/budget/alerts/{id}/acknowledge"), json!({}))
        .await;
    assert_eq!(again.json["message"], "Alert already acknowledged");
    assert_eq!(admin.get("/api/budget/alerts").await.json["count"], 0);
    assert_eq!(
        admin.get("/api/budget/alerts?acknowledged=true").await.json["count"],
        1
    );

    // The job checks every active project with a budget.
    app.set_now("2026-03-04T12:00:00Z");
    work(&app, ann.user_id, None, "2026-03-04", 4 * 3600, Some("100")).await; // 1200 of 1000 = 120%
    app.run_job("budgets.check_budget_alerts").await;
    let list = admin.get("/api/budget/alerts").await;
    assert_eq!(list.json["count"], 1);
    assert_eq!(list.json["alerts"][0]["alert_type"], "over_budget");
    assert_eq!(list.json["alerts"][0]["alert_level"], "critical");
    assert_eq!(
        list.json["alerts"][0]["message"],
        "Critical: Project is over budget by $200.00 (120.0% consumed)"
    );
    // A second run of the job changes nothing.
    app.run_job("budgets.check_budget_alerts").await;
    assert_eq!(admin.get("/api/budget/alerts").await.json["count"], 1);
}

#[tokio::test]
async fn the_old_v1_api_lists_creates_and_acknowledges() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id, "1000", "40").await;
    let reader = app.api_key(&admin, &["read:budget_alerts"]).await;
    let writer = app.api_key(&admin, &["write:budget_alerts"]).await;
    let all = app.api_key(&admin, &["admin:all"]).await;

    let payload = json!({
        "project_id": 1,
        "alert_type": "warning_80",
        "budget_consumed_percent": 80.0,
        "budget_amount": 1000.0,
        "consumed_amount": 800.0,
        "message": "80% consumed",
    });
    assert_eq!(
        reader
            .post("/api/v1/budget-alerts", payload.clone())
            .await
            .status,
        403
    );
    let created = all.post("/api/v1/budget-alerts", payload).await;
    assert_eq!(created.status, 201, "{}", created.json);
    assert_eq!(created.json["alert"]["alert_level"], "info");
    assert_eq!(created.json["alert"]["project_name"], "Site");
    let id = created.json["alert"]["id"].as_i64().unwrap();

    let missing = all
        .post("/api/v1/budget-alerts", json!({"project_id": 1}))
        .await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    assert!(
        missing.json["error"]
            .as_str()
            .unwrap()
            .contains("Missing required fields")
    );

    let list = reader.get("/api/v1/budget-alerts?per_page=10").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["alerts"].as_array().unwrap().len(), 1);
    assert_eq!(list.json["pagination"]["total"], 1);
    assert_eq!(list.json["pagination"]["pages"], 1);
    assert_eq!(list.json["pagination"]["has_next"], false);

    assert_eq!(
        reader
            .post(&format!("/api/v1/budget-alerts/{id}/ack"), json!({}))
            .await
            .status,
        403
    );
    let ack = writer
        .post(&format!("/api/v1/budget-alerts/{id}/ack"), json!({}))
        .await;
    assert_eq!(ack.status, 200, "{}", ack.json);
    assert_eq!(ack.json["message"], "Alert acknowledged");
}

#[tokio::test]
async fn person_and_task_budgets_reset_each_month_and_warn_on_the_timesheet() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = worker(&app).await;
    world(&app, admin.user_id, "10000", "100").await;

    // The project budget resets each month.
    let set = admin
        .put(
            "/api/v1/budgets/projects/1/settings",
            json!({"resets_monthly": true}),
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.json);
    assert_eq!(set.json["resets_monthly"], true);

    let person = admin
        .put(
            &format!("/api/v1/budgets/projects/1/people/{}", ann.user_id),
            json!({"budget_hours": "10", "budget_amount": "500"}),
        )
        .await;
    assert_eq!(person.status, 200, "{}", person.json);
    assert_eq!(person.json["person_budget"]["budget_amount"], json!(500));
    assert_eq!(person.json["person_budget"]["budget_hours"], json!(10));

    let task = admin
        .put(
            "/api/v1/budgets/projects/1/tasks/1",
            json!({"budget_hours": "5", "budget_amount": "200", "threshold_percent": 80}),
        )
        .await;
    assert_eq!(task.status, 200, "{}", task.json);
    assert_eq!(task.json["task_budget"]["threshold_percent"], 80);

    // February does not count in March when the budget resets each month.
    work(
        &app,
        ann.user_id,
        Some(1),
        "2026-02-20",
        8 * 3600,
        Some("100"),
    )
    .await;
    work(
        &app,
        ann.user_id,
        Some(1),
        "2026-03-02",
        4 * 3600,
        Some("100"),
    )
    .await;

    let view = admin.get("/api/v1/budgets/projects/1").await;
    assert_eq!(view.status, 200, "{}", view.json);
    assert_eq!(view.json["resets_monthly"], true);
    assert_eq!(view.json["people"][0]["consumed_amount"], json!(400));
    assert_eq!(view.json["people"][0]["amount_percentage"], json!(80));
    assert_eq!(view.json["people"][0]["status"], "critical");
    assert_eq!(view.json["tasks"][0]["consumed_amount"], json!(400));
    assert_eq!(view.json["tasks"][0]["hours_percentage"], json!(80));
    assert_eq!(view.json["tasks"][0]["status"], "over_budget");

    // Checks make the alerts of the limits that are crossed, once per month.
    let check = admin
        .post("/api/v1/budgets/projects/1/check-alerts", json!({}))
        .await;
    assert_eq!(check.status, 200, "{}", check.json);
    let mut kinds: Vec<String> = check.json["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["alert_type"].as_str().unwrap().to_owned())
        .collect();
    kinds.sort();
    assert_eq!(
        kinds,
        vec![
            "hours_warning_80".to_owned(),
            "over_budget".to_owned(),
            "warning_80".to_owned()
        ]
    );
    let mails = app.mails().await;
    assert_eq!(mails.len(), 3);
    let again = admin
        .post("/api/v1/budgets/projects/1/check-alerts", json!({}))
        .await;
    assert_eq!(again.json["alerts_created"], 0);
    assert_eq!(app.mails().await.len(), 3);

    // Next month, the same limits can alert again.
    app.set_now("2026-04-05T10:00:00Z");
    work(
        &app,
        ann.user_id,
        Some(1),
        "2026-04-02",
        4 * 3600,
        Some("100"),
    )
    .await;
    let april = admin
        .post("/api/v1/budgets/projects/1/check-alerts", json!({}))
        .await;
    assert_eq!(april.json["alerts_created"], 3, "{}", april.json);

    // A warning on the timesheet when the entry goes over a budget.
    let warn = ann
        .get(
            "/api/v1/budgets/timesheet-warning?project_id=1&task_id=1&work_date=2026-04-05&hours=2",
        )
        .await;
    assert_eq!(warn.status, 200, "{}", warn.json);
    let warnings = warn.json["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1); // member without see_prices sees only the hours warning
    assert_eq!(warnings[0]["scope"], "task");
    assert_eq!(warnings[0]["unit"], "hours");
    assert_eq!(warnings[0]["level"], "critical");
    assert_eq!(warnings[0]["percentage"], json!(120));
    assert!(
        warnings[0]["message"]
            .as_str()
            .unwrap()
            .contains("120.0% of its hours budget")
    );

    // With see_prices, the same person also sees the money warnings.
    let ann_id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at)
             SELECT ur.role_id, p.id, ?1 FROM user_roles ur, permissions p
             WHERE ur.user_id = ?2 AND p.name = 'see_prices'",
            params![NOW, ann_id],
        )?;
        Ok(())
    })
    .await;
    let warn_admin = ann
        .get(
            "/api/v1/budgets/timesheet-warning?project_id=1&task_id=1&work_date=2026-04-05&hours=2",
        )
        .await;
    assert_eq!(warn_admin.status, 200, "{}", warn_admin.json);
    let units: Vec<(&str, &str)> = warn_admin.json["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| (w["scope"].as_str().unwrap(), w["unit"].as_str().unwrap()))
        .collect();
    assert!(units.contains(&("person", "money")));
    assert!(units.contains(&("task", "money")));
    assert!(units.contains(&("task", "hours")));

    let delete = admin.delete("/api/v1/budgets/projects/1/tasks/1").await;
    assert_eq!(delete.status, 204);
    assert_eq!(
        admin
            .delete(&format!(
                "/api/v1/budgets/projects/1/people/{}",
                ann.user_id
            ))
            .await
            .status,
        204
    );
    let view = admin.get("/api/v1/budgets/projects/1").await;
    assert!(view.json["tasks"].as_array().unwrap().is_empty());
    assert!(view.json["people"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn a_wrong_input_is_refused_and_rights_are_checked() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = worker(&app).await;
    let bob = worker(&app).await;
    world(&app, admin.user_id, "1000", "40").await;
    work(&app, ann.user_id, Some(1), "2026-03-02", 3600, Some("100")).await;

    // Wrong input.
    assert_eq!(
        admin
            .put(
                &format!("/api/v1/budgets/projects/1/people/{}", ann.user_id),
                json!({"budget_amount": "-5"})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .put(
                "/api/v1/budgets/projects/1/people/999",
                json!({"budget_amount": "50"})
            )
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .put(
                "/api/v1/budgets/projects/1/tasks/2",
                json!({"budget_hours": 0})
            )
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .get("/api/v1/budgets/timesheet-warning?project_id=1")
            .await
            .status,
        400
    );
    assert_eq!(
        admin
            .get("/api/v1/budgets/timesheet-warning?project_id=1&hours=lots")
            .await
            .status,
        400
    );

    // No permission to change a budget.
    assert_eq!(
        ann.put(
            &format!("/api/v1/budgets/projects/1/people/{}", ann.user_id),
            json!({"budget_amount": "50"})
        )
        .await
        .status,
        403
    );
    assert_eq!(
        ann.put(
            "/api/v1/budgets/projects/1/settings",
            json!({"resets_monthly": true})
        )
        .await
        .status,
        403
    );
    // Another person who did not work on the project cannot open its budget.
    assert_eq!(bob.get("/api/v1/budgets/projects/1").await.status, 404);
    assert_eq!(bob.get("/api/budget/status/1").await.status, 404);
    assert_eq!(bob.get("/api/budget/alerts").await.json["count"], 0);
    // Nobody without sign-in.
    assert_eq!(app.anonymous().get("/api/budget/summary").await.status, 401);
    assert_eq!(
        app.anonymous().get("/api/v1/budgets/summary").await.status,
        401
    );
}

#[tokio::test]
async fn notify_budget_alert_writes_a_client_notification() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id, "1000", "40").await;
    let id = app
        .write(|tx| twb_budgets::store::notify_budget_alert(tx, 1, 1, Dec4::parse("85").unwrap()))
        .await
        .unwrap();
    let (kind, title, message): (String, String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT type, title, message FROM client_notifications WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?)
        })
        .await;
    assert_eq!(kind, "budget_alert");
    assert_eq!(title, "Budget Alert: Site");
    assert_eq!(message, "Project Site has reached 85% of its budget.");
}

#[tokio::test]
async fn estimates_are_compared_with_the_logged_hours() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    world(&app, admin.user_id, "1000", "40").await;
    // Task 1 has an estimate of 4 h and gets 5 h; the project estimate is 40 h.
    app.write(move |tx| {
        tx.execute("UPDATE tasks SET estimated_hours = 40000 WHERE id = 1", [])?;
        tx.execute("UPDATE tasks SET estimated_hours = 60000 WHERE id = 2", [])?;
        Ok(())
    })
    .await;
    work(
        &app,
        ann.user_id,
        Some(1),
        "2026-03-02",
        5 * 3600,
        Some("100"),
    )
    .await;
    let reply = admin.get("/api/v1/budgets/estimates-vs-actuals").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let projects = reply.json["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1);
    let site = projects
        .iter()
        .find(|p| p["project_name"] == "Site")
        .unwrap();
    assert_eq!(site["estimated_hours"], json!(40));
    assert_eq!(site["actual_hours"], json!(5));
    assert_eq!(site["variance_hours"], json!(-35));
    assert_eq!(site["task_count"], 2);
    let tasks = reply.json["tasks"].as_array().unwrap();
    let draw = tasks.iter().find(|t| t["task_name"] == "Draw").unwrap();
    assert_eq!(draw["estimated_hours"], json!(4));
    assert_eq!(draw["actual_hours"], json!(5));
    assert_eq!(draw["variance_hours"], json!(1));
}
