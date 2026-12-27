//! Repairs from review rev4: the planning board keeps the project scope on milestones and assignments.

use twb_core::User;
use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

async fn two_clients(app: &TestApp, admin_id: i64, user_id: i64) {
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_by, created_at, updated_at)
             VALUES (1, 'Her client', ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Other client', ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![user_id, admin_id],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, status, created_by, created_at, updated_at)
             VALUES (1, 'Her project', 1, 'active', ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Other project', 2, 'active', ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![user_id, admin_id],
        )?;
        tx.execute(
            "INSERT INTO milestones (id, project_id, name, due_date, status, created_by, created_at, updated_at)
             VALUES (1, 2, 'Other release', '2026-03-05', 'upcoming', ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 1, 'Her release', '2026-03-05', 'upcoming', ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![admin_id, user_id],
        )?;
        tx.execute(
            "INSERT INTO planning_assignments (project_id, title, start_date, end_date, hours_per_day,
                 created_by, created_at, updated_at)
             VALUES (1, 'Her work', '2026-03-04', '2026-03-04', 80000, ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Other work', '2026-03-04', '2026-03-04', 80000, ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![user_id, admin_id],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn the_board_shows_only_milestones_of_projects_the_person_may_open() {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_tasks::area(),
        twb_planning::area(),
        twb_ai::area(),
    ])
    .await;
    let admin = app.admin().await;
    let user = app
        .with_permissions(&["view_projects", "view_own_clients"])
        .await;
    two_clients(&app, admin.user_id, user.user_id).await;

    let scope_projects: Option<Vec<i64>> = app
        .read(move |r| {
            let loaded = User::load(r, user.user_id)?.expect("user");
            Ok(loaded.scope(r)?.projects)
        })
        .await;
    assert_eq!(scope_projects, Some(vec![1]));

    let reply = user
        .get("/api/v1/planning/schedule?week_of=2026-03-04")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let choices: Vec<&str> = reply.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(choices, vec!["Her project"]);
    let milestones: Vec<&str> = reply.json["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(milestones, vec!["Her release"]);
}

#[tokio::test]
async fn the_board_shows_only_assignments_of_projects_the_person_may_open() {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_tasks::area(),
        twb_planning::area(),
        twb_ai::area(),
    ])
    .await;
    let admin = app.admin().await;
    let user = app
        .with_permissions(&["view_all_time_entries", "view_projects", "view_own_clients"])
        .await;
    two_clients(&app, admin.user_id, user.user_id).await;

    let reply = user
        .get("/api/v1/planning/schedule?week_of=2026-03-04")
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let mut titles: Vec<&str> = Vec::new();
    for lane in reply.json["lanes"].as_array().unwrap() {
        for cell in lane["cells"].as_array().unwrap() {
            for assignment in cell["assignments"].as_array().unwrap() {
                titles.push(assignment["title"].as_str().unwrap());
            }
        }
    }
    assert!(titles.contains(&"Her work"), "{titles:?}");
    assert!(!titles.contains(&"Other work"), "{titles:?}");
}

#[tokio::test]
async fn the_forecast_ai_text_uses_the_ai_area_only_when_it_is_there() {
    use twb_core::serde_json::json;
    // No `ai` area: the forecast says the AI helper is not configured instead of calling a provider.
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_tasks::area(),
        twb_planning::area(),
    ])
    .await;
    let admin = app.admin().await;
    let admin_id = admin.user_id;
    let project = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (id, name, status, billable, created_at, updated_at)
                 VALUES (1, 'Acme', 'active', 1, ?1, ?1)",
                [now],
            )?;
            tx.execute(
                "INSERT INTO projects (id, name, client_id, hourly_rate, estimated_hours, budget_amount,
                     created_by, created_at, updated_at)
                 VALUES (1, 'Harbour', 1, 500000, 80000, 8000000, ?1, ?2, ?2)",
                twb_core::rusqlite::params![admin_id, now],
            )?;
            Ok(1i64)
        })
        .await;
    app.write(|tx| {
        tx.execute(
            "UPDATE settings SET ai_enabled = 1, ai_provider = 'openai_compatible',
                 ai_base_url = 'https://ai.example.test', ai_model = 'm', ai_api_key = 'key'",
            [],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .get(&format!(
            "/api/projects/{project}/forecast?ai=true&refresh=true"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["ai"]["ok"], false);
    assert_eq!(reply.json["ai"]["error_code"], "ai_not_configured");
    assert_eq!(reply.json["forecast"]["total_logged_hours"], json!(0));
}
