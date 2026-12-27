use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_issues::area(),
        twb_tasks::area(),
        twb_clients::area(),
    ])
    .await
}

#[tokio::test]
async fn api_update_refuses_a_client_and_project_the_person_may_not_see() {
    let app = app().await;
    let admin = app.admin().await;
    let worker = app
        .with_permissions(&[
            "view_own_clients",
            "edit_own_clients",
            "create_issues",
            "view_own_issues",
            "edit_own_issues",
        ])
        .await;
    let admin_id = admin.user_id;
    let worker_id = worker.user_id;
    let (client_a, client_b, project_b) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Worker Client', 'active', ?1, ?2, ?2)",
                params![worker_id, now],
            )?;
            let ca = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Hidden Client', 'active', ?1, ?2, ?2)",
                params![admin_id, now],
            )?;
            let cb = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Hidden Project', ?1, 'active', ?2, ?3, ?3)",
                params![cb, admin_id, now],
            )?;
            let pb = tx.last_insert_rowid();
            Ok((ca, cb, pb))
        })
        .await;
    let created = worker
        .post(
            "/api/v1/issues",
            json!({"title": "Keep me", "client_id": client_a}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["issue"]["id"].as_i64().unwrap();
    let moved = worker
        .put(
            &format!("/api/v1/issues/{id}"),
            json!({"client_id": client_b, "project_id": project_b}),
        )
        .await;
    assert_eq!(moved.status, 404, "{}", moved.json);
    let (db_client, db_project): (i64, Option<i64>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT client_id, project_id FROM issues WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!(db_client, client_a);
    assert_eq!(db_project, None);
    let still = worker.get(&format!("/api/v1/issues/{id}")).await;
    assert_eq!(still.status, 200, "{}", still.json);
    assert_eq!(still.json["issue"]["client_id"], client_a);
}

#[tokio::test]
async fn api_update_refuses_a_project_from_another_client() {
    let app = app().await;
    let admin = app.admin().await;
    let worker = app
        .with_permissions(&[
            "view_own_clients",
            "edit_own_clients",
            "view_own_projects",
            "edit_own_projects",
            "create_issues",
            "view_own_issues",
            "edit_own_issues",
        ])
        .await;
    let worker_id = worker.user_id;
    let (client_a, own_project, other_project) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Worker Client', 'active', ?1, ?2, ?2)",
                params![worker_id, now],
            )?;
            let client = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO clients (name, status, created_by, created_at, updated_at)
                 VALUES ('Other Own Client', 'active', ?1, ?2, ?2)",
                params![worker_id, now],
            )?;
            let other = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Own Project', ?1, 'active', ?2, ?3, ?3)",
                params![client, worker_id, now],
            )?;
            let own_project = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, created_by, created_at, updated_at)
                 VALUES ('Other Project', ?1, 'active', ?2, ?3, ?3)",
                params![other, worker_id, now],
            )?;
            Ok((client, own_project, tx.last_insert_rowid()))
        })
        .await;
    let _ = own_project;
    let _ = admin;
    let created = worker
        .post(
            "/api/v1/issues",
            json!({"title": "Keep client", "client_id": client_a}),
        )
        .await;
    let id = created.json["issue"]["id"].as_i64().unwrap();
    let moved = worker
        .put(
            &format!("/api/v1/issues/{id}"),
            json!({"client_id": client_a, "project_id": other_project}),
        )
        .await;
    assert_eq!(moved.status, 400, "{}", moved.json);
    let still = worker.get(&format!("/api/v1/issues/{id}")).await;
    assert_eq!(still.json["issue"]["client_id"], client_a);
    assert_eq!(
        still.json["issue"]["project_id"],
        twb_core::serde_json::Value::Null
    );
}
