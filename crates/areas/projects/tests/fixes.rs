//! Repairs from review rev4: hidden prices kept, archive right, internal comments.

use serde_json::{Value, json};
use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

async fn add_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, billable, status, created_at, updated_at)
             VALUES (?1, 1, 'active', ?2, ?2)",
            params![name, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

#[tokio::test]
async fn a_hidden_price_sent_back_as_null_leaves_the_rate_and_the_budget() {
    let app = TestApp::new(vec![twb_projects::area(), twb_prices::area()]).await;
    let admin = app.admin().await;
    let editor = app
        .with_permissions(&["view_projects", "view_clients", "edit_projects"])
        .await;
    let client_id = add_client(&app, "Harbour").await;
    let created = admin
        .post(
            "/api/v1/projects",
            json!({
                "name": "Priced",
                "client_id": client_id,
                "hourly_rate": 80,
                "budget_amount": 1000
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["project"]["id"].as_i64().unwrap();

    let seen = editor.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["project"]["hourly_rate"], Value::Null);
    assert_eq!(seen.json["project"]["budget_amount"], Value::Null);

    // The edit screen sends the whole form back, with the two hidden fields as null.
    let saved = editor
        .patch(
            &format!("/api/v1/projects/{id}"),
            json!({
                "name": "Priced",
                "description": null,
                "client_id": client_id,
                "billing_type": "hourly",
                "hourly_rate": null,
                "billing_ref": null,
                "budget_amount": null,
                "budget_threshold_percent": 80,
                "color": null,
                "code": null,
                "custom_fields": {}
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);

    // A value that the person types is taken and written (the old program let a project editor
    // set these, so the door names them in `takes`).
    let changed = editor
        .patch(
            &format!("/api/v1/projects/{id}"),
            json!({"hourly_rate": 99, "budget_amount": 5}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);

    let after = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(after.status, 200, "{}", after.json);
    assert_eq!(after.json["project"]["hourly_rate"], json!(99));
    assert_eq!(after.json["project"]["budget_amount"], json!(5));
}

#[tokio::test]
async fn an_editor_without_the_archive_right_cannot_archive_through_patch() {
    let app = TestApp::new(vec![twb_projects::area(), twb_prices::area()]).await;
    let admin = app.admin().await;
    let editor = app
        .with_permissions(&["view_projects", "view_clients", "edit_projects"])
        .await;
    let client_id = add_client(&app, "Harbour").await;
    let created = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Keep open", "client_id": client_id}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["project"]["id"].as_i64().unwrap();

    let refused = editor
        .patch(
            &format!("/api/v1/projects/{id}"),
            json!({"status": "archived"}),
        )
        .await;
    assert_eq!(refused.status, 403, "{}", refused.json);
    let after = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(after.json["project"]["status"], "active");
    assert_eq!(after.json["project"]["is_archived"], false);

    // The bulk door says no for this project too and names it.
    let bulk = editor
        .post(
            "/api/v1/projects/bulk-status-change",
            json!({"project_ids": [id], "new_status": "archived"}),
        )
        .await;
    assert_eq!(bulk.status, 200, "{}", bulk.json);
    assert_eq!(bulk.json["updated_count"], 0);
    assert_eq!(bulk.json["errors"].as_array().unwrap().len(), 1);

    // A person with the archive right still archives through patch.
    let archiver = app
        .with_permissions(&[
            "view_projects",
            "view_clients",
            "edit_projects",
            "archive_projects",
        ])
        .await;
    let done = archiver
        .patch(
            &format!("/api/v1/projects/{id}"),
            json!({"status": "archived"}),
        )
        .await;
    assert_eq!(done.status, 200, "{}", done.json);
    assert_eq!(done.json["project"]["status"], "archived");
}

#[tokio::test]
async fn a_client_portal_user_never_reads_internal_staff_comments() {
    let app = TestApp::new(vec![twb_projects::area(), twb_prices::area()]).await;
    let admin = app.admin().await;
    let portal = app.with_permissions(&[]).await;
    let client_id = add_client(&app, "Harbour").await;
    let created = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Portal", "client_id": client_id}),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let id = created.json["project"]["id"].as_i64().unwrap();
    let (uid, cid) = (portal.user_id, client_id);
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_portal_enabled = 1, client_id = ?1 WHERE id = ?2",
            params![cid, uid],
        )?;
        let now = tx.now();
        for (content, internal, from_client) in [
            ("Secret note", 1, 0),
            ("Hello", 0, 0),
            ("Client wrote", 1, 1),
        ] {
            tx.execute(
                "INSERT INTO comments (content, project_id, user_id, is_internal, is_client_comment,
                     created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![content, id, uid, internal, from_client, now],
            )?;
        }
        Ok(())
    })
    .await;

    let seen = portal.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    let contents: Vec<&str> = seen.json["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["content"].as_str().unwrap())
        .collect();
    assert_eq!(contents, vec!["Hello", "Client wrote"]);

    let staff = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(staff.json["comments"].as_array().unwrap().len(), 3);
}
