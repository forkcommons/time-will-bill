//! Repairs from review rev4: manager scope in budget alerts and estimates, one billable money rule.

use twb_core::Dec4;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

const NOW: &str = "2026-03-04T10:00:00Z";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_budgets::area(),
        twb_projects::area(),
        twb_prices::area(),
        twb_clients::area(),
    ])
    .await;
    app.write(|tx| tx.set_setting("company_email", "office@example.test"))
        .await;
    app
}

async fn world(app: &TestApp, admin_id: i64) {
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
             VALUES (1, 'Site', 1, 1, 0, 1000000, 'active', 400000, 10000000, 80, ?1, ?2, ?2)",
            params![admin_id, NOW],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn a_manager_who_may_open_every_project_gets_alerts_and_estimates() {
    let app = app().await;
    let admin = app.admin().await;
    let manager = app.manager().await;
    world(&app, admin.user_id).await;

    let created = admin
        .post(
            "/api/v1/budget-alerts",
            json!({
                "project_id": 1,
                "alert_type": "warning_80",
                "budget_consumed_percent": 85,
                "budget_amount": 1000,
                "consumed_amount": 850,
                "message": "Warning: Site has consumed 85% of budget"
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);

    let admin_alerts = admin.get("/api/v1/budget-alerts").await;
    let manager_alerts = manager.get("/api/v1/budget-alerts").await;
    assert_eq!(admin_alerts.json["alerts"].as_array().unwrap().len(), 1);
    assert_eq!(manager_alerts.json["alerts"].as_array().unwrap().len(), 1);

    let admin_est = admin.get("/api/v1/budgets/estimates-vs-actuals").await;
    let manager_est = manager.get("/api/v1/budgets/estimates-vs-actuals").await;
    assert_eq!(admin_est.json["projects"].as_array().unwrap().len(), 1);
    assert_eq!(manager_est.json["projects"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_scoped_person_gets_only_alerts_and_estimates_of_their_projects() {
    let app = app().await;
    let admin = app.admin().await;
    let user = app
        .with_permissions(&["view_projects", "view_own_clients"])
        .await;
    world(&app, admin.user_id).await;
    let (uid, aid) = (user.user_id, admin.user_id);
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_by, created_at, updated_at)
             VALUES (2, 'Other', ?1, ?2, ?2)",
            params![aid, NOW],
        )?;
        tx.execute(
            "UPDATE clients SET created_by = ?1 WHERE id = 1",
            [uid],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, hourly_rate, status,
                 estimated_hours, budget_amount, budget_threshold_percent, created_by, created_at, updated_at)
             VALUES (2, 'Other site', 2, 1, 0, 1000000, 'active', 400000, 10000000, 80, ?1, ?2, ?2)",
            params![aid, NOW],
        )?;
        Ok(())
    })
    .await;
    for project_id in [1, 2] {
        let created = admin
            .post(
                "/api/v1/budget-alerts",
                json!({
                    "project_id": project_id,
                    "alert_type": "warning_80",
                    "budget_consumed_percent": 85,
                    "budget_amount": 1000,
                    "consumed_amount": 850,
                    "message": "Warning"
                }),
            )
            .await;
        assert_eq!(created.status, 201, "{}", created.json);
    }

    let alerts = user.get("/api/v1/budget-alerts").await;
    let list = alerts.json["alerts"].as_array().unwrap();
    assert_eq!(list.len(), 1, "{}", alerts.json);
    assert_eq!(list[0]["project_id"], 1);
    let estimates = user.get("/api/v1/budgets/estimates-vs-actuals").await;
    let projects = estimates.json["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1, "{}", estimates.json);
    assert_eq!(projects[0]["project_id"], 1);
}

#[tokio::test]
async fn prepaid_hours_have_one_billable_money_on_the_project_budget_and_client_pages() {
    let app = app().await;
    let admin = app.admin().await;
    world(&app, admin.user_id).await;
    let rate = Dec4::parse("100").unwrap();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO time_entries (id, user_id, project_id, work_date, start_time, end_time,
                 duration_seconds, billable, billable_rate, created_at, updated_at)
             VALUES (1, ?1, 1, '2026-03-04', '2026-03-04T08:00:00Z', '2026-03-04T13:00:00Z',
                 18000, 1, ?2, ?3, ?3)",
            params![admin.user_id, rate, NOW],
        )?;
        tx.execute(
            "INSERT INTO client_prepaid_consumptions (client_id, time_entry_id, allocation_month,
                 seconds_consumed, created_at, updated_at)
             VALUES (1, 1, '2026-03-01', 7200, ?1, ?1)",
            [NOW],
        )?;
        Ok(())
    })
    .await;

    let project = admin.get("/api/v1/projects/1").await;
    assert_eq!(project.status, 200, "{}", project.json);
    assert_eq!(
        project.json["project"]["budget_consumed_amount"],
        json!(300),
        "{}",
        project.json
    );
    let budget = admin.get("/api/v1/budgets/projects/1").await;
    assert_eq!(budget.status, 200, "{}", budget.json);
    assert_eq!(budget.json["status"]["consumed_amount"], json!(300));
    let client = admin.get("/api/v1/clients/1").await;
    assert_eq!(client.status, 200, "{}", client.json);
    assert_eq!(
        client.json["client"]["estimated_total_cost"],
        json!(300),
        "{}",
        client.json
    );
    let _ = Value::Null;
}
