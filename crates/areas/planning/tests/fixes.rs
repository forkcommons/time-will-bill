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
    let app = TestApp::new(vec![twb_tasks::area(), twb_planning::area()]).await;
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
    let app = TestApp::new(vec![twb_tasks::area(), twb_planning::area()]).await;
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
