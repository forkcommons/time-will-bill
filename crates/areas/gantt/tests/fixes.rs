//! Repair from review rev4: the Gantt keeps the project and client scope of the person.

use twb_core::User;
use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

#[tokio::test]
async fn a_person_with_view_projects_and_own_clients_sees_only_her_client_projects() {
    let app = TestApp::new(vec![twb_gantt::area()]).await;
    let admin = app.admin().await;
    let user = app
        .with_permissions(&["view_projects", "view_own_clients"])
        .await;
    let (uid, aid) = (user.user_id, admin.user_id);
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_by, created_at, updated_at)
             VALUES (1, 'Her client', ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Other client', ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![uid, aid],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, status, created_by, created_at, updated_at)
             VALUES (1, 'Her project', 1, 'active', ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                    (2, 'Other project', 2, 'active', ?2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![uid, aid],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, name, status, priority, due_date, created_by, created_at, updated_at)
             VALUES (1, 2, 'Other task', 'todo', 'medium', '2026-03-10', ?1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [aid],
        )?;
        Ok(())
    })
    .await;

    let scope_projects: Option<Vec<i64>> = app
        .read(move |r| {
            let loaded = User::load(r, uid)?.expect("user");
            Ok(loaded.scope(r)?.projects)
        })
        .await;
    assert_eq!(scope_projects, Some(vec![1]));

    let reply = user.get("/api/v1/gantt").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let names: Vec<&str> = reply.json["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["type"] == "project")
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Her project"]);
    assert!(
        reply.json["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["type"] != "task"),
        "{}",
        reply.json
    );
}
