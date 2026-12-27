//! Repair from review rev4: the board never shows tasks of projects outside the person's scope.

use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

#[tokio::test]
async fn the_board_shows_only_tasks_of_projects_the_person_may_open() {
    let app = TestApp::new(vec![twb_tasks::area(), twb_kanban::area()]).await;
    let admin = app.admin().await;
    let user = app
        .with_permissions(&["view_all_tasks", "view_own_clients", "view_own_projects"])
        .await;
    let (uid, aid) = (user.user_id, admin.user_id);
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_by, created_at, updated_at)
             VALUES (1, 'Her client', ?1, ?2, ?2), (2, 'Other client', ?3, ?2, ?2)",
            params![uid, "2026-01-01T00:00:00Z", aid],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, status, created_by, created_at, updated_at)
             VALUES (1, 'Her project', 1, 'active', ?1, ?2, ?2),
                    (2, 'Other project', 2, 'active', ?3, ?2, ?2)",
            params![uid, "2026-01-01T00:00:00Z", aid],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, created_by, created_at, updated_at)
             VALUES (1, 1, 'Her task', 'todo', 'medium', ?1, ?2, ?2),
                    (2, 2, 'Other task', 'todo', 'medium', ?3, ?2, ?2)",
            params![uid, "2026-01-01T00:00:00Z", aid],
        )?;
        Ok(())
    })
    .await;

    let ids = |reply: &twb_core::testing::Reply| -> Vec<i64> {
        reply.json["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_i64().unwrap())
            .collect()
    };
    let board = user.get("/api/v1/kanban/board").await;
    assert_eq!(board.status, 200, "{}", board.json);
    assert_eq!(ids(&board), vec![1]);
    // The explicit project filter does not get around the scope.
    let other = user.get("/api/v1/kanban/board?project_ids=2").await;
    assert_eq!(other.status, 200, "{}", other.json);
    assert!(ids(&other).is_empty(), "{}", other.json);
    // The admin still sees both.
    let all = admin.get("/api/v1/kanban/board").await;
    assert_eq!(ids(&all), vec![1, 2]);
}
