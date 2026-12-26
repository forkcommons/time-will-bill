//! The rules of projects, through the real doors.

use serde_json::{Value, json};
use twb_core::Dec4;
use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::testing::{Client, TestApp};

async fn add_client(app: &TestApp, name: &str, billable: bool) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, billable, status, created_at, updated_at)
             VALUES (?1, ?2, 'active', ?3, ?3)",
            params![name, billable, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn new_project(client: &Client, body: Value) -> i64 {
    let reply = client.post("/api/v1/projects", body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["project"]["id"].as_i64().expect("project id")
}

async fn add_expense_category(app: &TestApp, name: &str, code: &str) -> i64 {
    let (name, code) = (name.to_owned(), code.to_owned());
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO expense_categories (name, code, is_active, created_at, updated_at)
             VALUES (?1, ?2, 1, ?3, ?3)",
            params![name, code, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_task(
    app: &TestApp,
    project_id: i64,
    user_id: i64,
    name: &str,
    hourly_rate: Option<&str>,
) -> i64 {
    let name = name.to_owned();
    let rate = hourly_rate.map(|r| Dec4::parse(r).unwrap());
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, priority, hourly_rate, created_by, created_at, updated_at)
             VALUES (?1, ?2, 'todo', 'medium', ?3, ?4, ?5, ?5)",
            params![project_id, name, rate, user_id, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_entry(
    app: &TestApp,
    project_id: i64,
    user_id: i64,
    seconds: i64,
    rate: Option<&str>,
    billable: bool,
) -> i64 {
    let rate = rate.map(|r| Dec4::parse(r).unwrap());
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, billable_rate, created_at, updated_at)
             VALUES (?1, ?2, '2026-03-04', ?3, ?3, ?4, ?5, ?6, ?3, ?3)",
            params![user_id, project_id, now, seconds, billable, rate],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

#[tokio::test]
async fn a_project_is_made_with_its_type_and_its_totals() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;

    let reply = admin
        .post(
            "/api/v1/projects",
            json!({
                "name": "  Harbour lease  ",
                "client_id": client_id,
                "billing_type": "hourly",
                "hourly_rate": "75.50",
                "budget_amount": "1000",
                "budget_threshold_percent": 80,
                "code": "hl-1",
                "description": "  Annexes  ",
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let project = &reply.json["project"];
    let id = project["id"].as_i64().unwrap();
    assert_eq!(project["name"], "Harbour lease");
    assert_eq!(project["code"], "HL-1");
    assert_eq!(project["code_display"], "HL-1");
    assert_eq!(project["billing_type"], "hourly");
    assert_eq!(project["billable"], true);
    assert_eq!(project["is_fixed_fee"], false);
    assert_eq!(project["client"], "Harbour");
    assert_eq!(project["description"], "Annexes");
    assert_eq!(project["hourly_rate"], 75.5);
    assert_eq!(project["budget_amount"], 1000);
    assert_eq!(project["status"], "active");
    assert_eq!(project["total_hours"], 0);
    assert_eq!(project["budget_consumed_amount"], 0);
    assert_eq!(project["estimated_cost"], Value::Null);
    assert_eq!(project["is_favorite"], false);

    add_entry(&app, id, admin.user_id, 5400, Some("80.00"), true).await;
    let reply = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let p = &reply.json["project"];
    assert_eq!(p["total_hours"], 1.5);
    assert_eq!(p["total_billable_hours"], 1.5);
    assert_eq!(p["estimated_cost"], 120);
    assert_eq!(p["budget_consumed_amount"], 120);
    assert_eq!(p["total_project_value"], 120);
    assert_eq!(p["budget_threshold_exceeded"], false);

    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "project.created" && payload["id"] == id)
    );
}

#[tokio::test]
async fn a_wrong_input_is_refused() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let other_client = add_client(&app, "Second", true).await;

    let empty = admin
        .post("/api/v1/projects", json!({"client_id": client_id}))
        .await;
    assert_eq!(empty.status, 400);
    assert!(empty.json["fields"]["name"].as_str().is_some());

    let no_client = admin.post("/api/v1/projects", json!({"name": "X"})).await;
    assert_eq!(no_client.status, 400);
    assert!(no_client.json["fields"]["client_id"].as_str().is_some());

    let bad_client = admin
        .post("/api/v1/projects", json!({"name": "X", "client_id": 99999}))
        .await;
    assert_eq!(bad_client.status, 400);

    let ok = new_project(
        &admin,
        json!({"name": "Alpha", "client_id": client_id, "code": "A1"}),
    )
    .await;
    let _ = ok;

    let duplicate = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Alpha", "client_id": client_id}),
        )
        .await;
    assert_eq!(duplicate.status, 400);
    assert!(duplicate.json["fields"]["name"].as_str().is_some());

    let duplicate_code = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Beta", "client_id": client_id, "code": "a1"}),
        )
        .await;
    assert_eq!(duplicate_code.status, 400);
    assert!(duplicate_code.json["fields"]["code"].as_str().is_some());

    let same_name_other_client = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Alpha", "client_id": other_client}),
        )
        .await;
    assert_eq!(same_name_other_client.status, 201);

    // A mandatory custom field is required on create and update.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO custom_field_definitions (field_key, entity_type, label, is_mandatory, is_active, \"order\", created_by, created_at, updated_at)
             VALUES ('region', 'project', 'Region', 1, 1, 1, 1, ?1, ?1)",
            params![now],
        )?;
        Ok(())
    })
    .await;
    let missing_field = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Needs region", "client_id": client_id}),
        )
        .await;
    assert_eq!(missing_field.status, 400);
    assert!(
        missing_field.json["fields"]["custom_field_region"]
            .as_str()
            .is_some()
    );
    let with_field = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Has region", "client_id": client_id, "custom_fields": {"region": "North"}}),
        )
        .await;
    assert_eq!(with_field.status, 201, "{}", with_field.json);

    for bad in [
        json!({"name": "Bad", "client_id": client_id, "billing_type": "weekly"}),
        json!({"name": "Bad", "client_id": client_id, "hourly_rate": -1}),
        json!({"name": "Bad", "client_id": client_id, "budget_amount": -1}),
        json!({"name": "Bad", "client_id": client_id, "budget_threshold_percent": 101}),
        json!({"name": "Bad", "client_id": client_id, "color": "red"}),
    ] {
        let reply = admin.post("/api/v1/projects", bad).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
    }
}

#[tokio::test]
async fn a_non_billable_client_makes_nonbillable_projects() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Internal", false).await;

    let id = new_project(
        &admin,
        json!({"name": "Ops", "client_id": client_id, "billing_type": "hourly", "hourly_rate": 50}),
    )
    .await;
    let reply = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(reply.json["project"]["billing_type"], "nonbillable");
    assert_eq!(reply.json["project"]["billable"], false);
    assert_eq!(reply.json["project"]["is_fixed_fee"], false);

    let fixed = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Ops 2", "client_id": client_id, "billing_type": "fixed"}),
        )
        .await;
    assert_eq!(fixed.status, 201);
    assert_eq!(fixed.json["project"]["billing_type"], "nonbillable");
}

#[tokio::test]
async fn the_list_shows_only_projects_this_person_may_see() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let owner = app
        .with_permissions(&[
            "create_projects",
            "view_own_projects",
            "edit_own_projects",
            "delete_own_projects",
            "create_time_entries",
        ])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let admins_project =
        new_project(&admin, json!({"name": "Admin's", "client_id": client_id})).await;
    let owners_project = new_project(&owner, json!({"name": "Mine", "client_id": client_id})).await;

    let list = owner.get("/api/v1/projects").await;
    assert_eq!(list.status, 200);
    let names: Vec<String> = list.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["Mine"]);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["pagination"]["per_page"], 50);

    assert_eq!(
        owner
            .get(&format!("/api/v1/projects/{admins_project}"))
            .await
            .status,
        404
    );
    assert_eq!(
        owner
            .get(&format!("/api/v1/projects/{owners_project}"))
            .await
            .status,
        200
    );

    let all = admin.get("/api/v1/projects").await;
    assert_eq!(all.json["total"], 2);
    let by_code = admin
        .post(
            "/api/v1/projects",
            json!({"name": "Coded", "client_id": client_id, "code": "CD"}),
        )
        .await;
    assert_eq!(by_code.status, 201);
    let found = admin.get("/api/v1/projects?q=Coded").await;
    assert_eq!(found.json["total"], 1);
    let sorted = admin.get("/api/v1/projects?sort=name").await;
    assert_eq!(sorted.status, 200);
    let bad_sort = admin.get("/api/v1/projects?sort=nope").await;
    assert_eq!(bad_sort.status, 400);
}

#[tokio::test]
async fn a_project_without_prices_hides_them() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let viewer = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &admin,
        json!({"name": "Priced", "client_id": client_id, "hourly_rate": 90, "budget_amount": 500}),
    )
    .await;
    add_entry(&app, id, admin.user_id, 3600, Some("90"), true).await;
    // A fixed fee on the same project to check a nested amount.
    let fixed = new_project(
        &admin,
        json!({"name": "Fixed", "client_id": client_id, "billing_type": "fixed"}),
    )
    .await;
    let fee = admin
        .post(
            &format!("/api/v1/projects/{fixed}/fees"),
            json!({"name": "Stage 1", "fee_date": "2026-03-01", "amount": "100"}),
        )
        .await;
    assert_eq!(fee.status, 201, "{}", fee.json);

    let detail = viewer.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(detail.status, 200);
    let p = &detail.json["project"];
    assert_eq!(p["hourly_rate"], Value::Null);
    assert_eq!(p["budget_amount"], Value::Null);
    assert_eq!(p["estimated_cost"], Value::Null);
    assert_eq!(p["budget_consumed_amount"], Value::Null);
    assert_eq!(p["total_project_value"], Value::Null);
    assert_eq!(p["name"], "Priced");

    let fixed_detail = viewer.get(&format!("/api/v1/projects/{fixed}")).await;
    assert_eq!(fixed_detail.json["fees"][0]["amount"], Value::Null);
    assert_eq!(fixed_detail.json["project"]["id"], fixed);

    let bad_sort = viewer.get("/api/v1/projects?sort=hourly_rate").await;
    assert_eq!(bad_sort.status, 400);
    assert!(bad_sort.json["fields"]["sort"].as_str().is_some());

    let export = viewer.get("/api/v1/projects/export").await;
    assert_eq!(export.status, 200);
    let text = export.text();
    assert!(text.contains("Priced"));
    assert!(!text.contains("Hourly Rate"));
    let admin_export = admin.get("/api/v1/projects/export").await;
    assert!(admin_export.text().contains("Hourly Rate"));
}

#[tokio::test]
async fn archive_with_a_reason_and_back() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let viewer = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &admin,
        json!({"name": "Archive Me", "client_id": client_id}),
    )
    .await;

    let denied = viewer
        .post(
            &format!("/api/v1/projects/{id}/archive"),
            json!({"reason": "x"}),
        )
        .await;
    assert_eq!(denied.status, 403);

    let reply = admin
        .post(
            &format!("/api/v1/projects/{id}/archive"),
            json!({"reason": "Project completed successfully"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["project"]["status"], "archived");
    assert_eq!(reply.json["project"]["is_archived"], true);
    assert_eq!(
        reply.json["project"]["archived_reason"],
        "Project completed successfully"
    );
    assert_eq!(reply.json["project"]["archived_by"], admin.user_id);
    assert!(reply.json["project"]["archived_at"].as_str().is_some());

    let archived = admin.get("/api/v1/projects?status=archived").await;
    assert_eq!(archived.json["total"], 1);
    let active = admin.get("/api/v1/projects?status=active").await;
    assert_eq!(active.json["total"], 0);

    let again = admin
        .post(&format!("/api/v1/projects/{id}/archive"), json!({}))
        .await;
    assert_eq!(again.status, 200);
    assert_eq!(
        again.json["project"]["archived_reason"],
        "Project completed successfully"
    );

    let back = admin
        .post(&format!("/api/v1/projects/{id}/unarchive"), json!({}))
        .await;
    assert_eq!(back.status, 200);
    assert_eq!(back.json["project"]["status"], "active");
    assert_eq!(back.json["project"]["archived_at"], Value::Null);
    assert_eq!(back.json["project"]["archived_by"], Value::Null);
    assert_eq!(back.json["project"]["archived_reason"], Value::Null);

    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "project.archived" && payload["id"] == id)
    );
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "project.unarchived" && payload["id"] == id)
    );

    // The old API door archives too.
    let reply = admin.delete(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["message"], "Project archived successfully");
    let after = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(after.json["project"]["archived_reason"], "Archived via API");
}

#[tokio::test]
async fn only_a_permitted_person_edits_or_deletes() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let no_edit = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let owner = app
        .with_permissions(&[
            "create_projects",
            "view_own_projects",
            "edit_own_projects",
            "see_prices",
        ])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &owner,
        json!({"name": "Editable", "client_id": client_id, "hourly_rate": 50}),
    )
    .await;

    let denied = no_edit
        .patch(&format!("/api/v1/projects/{id}"), json!({"name": "Stolen"}))
        .await;
    assert_eq!(denied.status, 403);

    let patched = owner
        .patch(
            &format!("/api/v1/projects/{id}"),
            json!({"name": "Renamed", "hourly_rate": 65, "budget_amount": null}),
        )
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    assert_eq!(patched.json["project"]["name"], "Renamed");
    assert_eq!(patched.json["project"]["hourly_rate"], 65);
    assert_eq!(patched.json["project"]["budget_amount"], Value::Null);

    let deleted = owner
        .post(&format!("/api/v1/projects/{id}/delete"), json!({}))
        .await;
    assert_eq!(deleted.status, 403);

    let read_key = app.api_key(&admin, &["read:projects"]).await;
    assert_eq!(
        read_key
            .post(
                "/api/v1/projects",
                json!({"name": "X", "client_id": client_id})
            )
            .await
            .status,
        403
    );
    let write_key = app.api_key(&admin, &["write:projects"]).await;
    let made = write_key
        .post(
            "/api/v1/projects",
            json!({"name": "By API", "client_id": client_id}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let api_id = made.json["project"]["id"].as_i64().unwrap();
    let updated = write_key
        .put(
            &format!("/api/v1/projects/{api_id}"),
            json!({"name": "By API 2"}),
        )
        .await;
    assert_eq!(updated.status, 200);
    let no_key = app.anonymous().get("/api/v1/projects").await;
    assert_eq!(no_key.status, 401);
}

#[tokio::test]
async fn delete_refuses_a_project_with_time_or_a_billed_fee() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Delete Me", "client_id": client_id})).await;

    add_entry(&app, id, admin.user_id, 3600, Some("10"), true).await;
    let refused = admin
        .post(&format!("/api/v1/projects/{id}/delete"), json!({}))
        .await;
    assert_eq!(refused.status, 400);
    assert_eq!(refused.json["code"], "has_time_entries");

    app.write(move |tx| {
        tx.execute("DELETE FROM time_entries WHERE project_id = ?1", [id])?;
        Ok(())
    })
    .await;

    // A fee on a bill stops deletion of a fixed fee project.
    let fixed = new_project(
        &admin,
        json!({"name": "Fixed", "client_id": client_id, "billing_type": "fixed"}),
    )
    .await;
    let fee = admin
        .post(
            &format!("/api/v1/projects/{fixed}/fees"),
            json!({"name": "Build", "fee_date": "2026-03-01", "amount": "800"}),
        )
        .await;
    assert_eq!(fee.status, 201);
    let fee_id = fee.json["fee"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-1', 'Harbour', ?1, '2026-03-01', '2026-03-31', 'draft', 1, ?2, ?2)",
            params![client_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, created_at)
             VALUES (?1, 'Build', 10000, 8000000, 8000000, ?2)",
            params![invoice_id, now],
        )?;
        let item_id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE project_fees SET invoice_id = ?1, invoice_item_id = ?2 WHERE id = ?3",
            params![invoice_id, item_id, fee_id],
        )?;
        Ok(())
    })
    .await;
    let refused = admin
        .post(&format!("/api/v1/projects/{fixed}/delete"), json!({}))
        .await;
    assert_eq!(refused.status, 400);
    assert_eq!(refused.json["code"], "has_billed_fees");

    let ok = admin
        .post(&format!("/api/v1/projects/{id}/delete"), json!({}))
        .await;
    assert_eq!(ok.status, 200, "{}", ok.json);
    assert_eq!(
        admin.get(&format!("/api/v1/projects/{id}")).await.status,
        404
    );
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "project.deleted" && payload["id"] == id)
    );
}

#[tokio::test]
async fn bulk_status_delete_and_favorites_work() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let a = new_project(&admin, json!({"name": "A", "client_id": client_id})).await;
    let b = new_project(&admin, json!({"name": "B", "client_id": client_id})).await;
    let c = new_project(&admin, json!({"name": "C", "client_id": client_id})).await;

    let fav = admin
        .post(&format!("/api/v1/projects/{a}/favorite"), json!({}))
        .await;
    assert_eq!(fav.status, 200);
    assert_eq!(fav.json["success"], true);
    let again = admin
        .post(&format!("/api/v1/projects/{a}/favorite"), json!({}))
        .await;
    assert_eq!(again.json["success"], false);
    let favorites = admin.get("/api/v1/projects?favorites=true").await;
    assert_eq!(favorites.json["total"], 1);
    assert_eq!(favorites.json["projects"][0]["is_favorite"], true);
    let unfav = admin
        .post(&format!("/api/v1/projects/{a}/unfavorite"), json!({}))
        .await;
    assert_eq!(unfav.json["success"], true);

    let bulk = admin
        .post(
            "/api/v1/projects/bulk-status-change",
            json!({"project_ids": [a, b], "new_status": "archived", "archive_reason": "Done"}),
        )
        .await;
    assert_eq!(bulk.status, 200, "{}", bulk.json);
    assert_eq!(bulk.json["updated_count"], 2);
    let a_reply = admin.get(&format!("/api/v1/projects/{a}")).await;
    assert_eq!(a_reply.json["project"]["archived_reason"], "Done");
    let active = admin.get("/api/v1/projects").await;
    assert_eq!(active.json["total"], 1);
    assert_eq!(active.json["projects"][0]["id"], c);

    let bad = admin
        .post(
            "/api/v1/projects/bulk-status-change",
            json!({"project_ids": [a], "new_status": "wrong"}),
        )
        .await;
    assert_eq!(bad.status, 400);

    let deleted = admin
        .post(
            "/api/v1/projects/bulk-delete",
            json!({"project_ids": [a, c]}),
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    // `a` is archived but can be deleted; `c` too.
    assert_eq!(deleted.json["deleted_count"], 2);
    assert_eq!(
        admin.get(&format!("/api/v1/projects/{b}")).await.status,
        200
    );

    let deact = admin
        .post(&format!("/api/v1/projects/{b}/deactivate"), json!({}))
        .await;
    assert_eq!(deact.json["project"]["status"], "inactive");
    let act = admin
        .post(&format!("/api/v1/projects/{b}/activate"), json!({}))
        .await;
    assert_eq!(act.json["project"]["status"], "active");
}

#[tokio::test]
async fn members_decide_who_may_track_time() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let ann = app
        .with_permissions(&["create_time_entries", "view_projects", "view_clients"])
        .await;
    let bob = app
        .with_permissions(&["create_time_entries", "view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Team work", "client_id": client_id})).await;

    // No members: everybody who may log time may.
    let may = app
        .read(move |r| twb_projects::may_track(r, ann.user_id, id))
        .await;
    assert!(may);
    let may = app
        .read(move |r| twb_projects::may_track(r, bob.user_id, id))
        .await;
    assert!(may);

    let cleared = admin
        .put(
            &format!("/api/v1/projects/{id}/members"),
            json!({"members": [{"user_id": ann.user_id, "role": "member"}]}),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.json);
    assert_eq!(cleared.json["members"].as_array().unwrap().len(), 1);
    let may_ann = app
        .read(move |r| twb_projects::may_track(r, ann.user_id, id))
        .await;
    let may_bob = app
        .read(move |r| twb_projects::may_track(r, bob.user_id, id))
        .await;
    assert!(may_ann);
    assert!(!may_bob);

    let list = admin.get(&format!("/api/v1/projects/{id}/members")).await;
    assert_eq!(list.json["members"][0]["user_id"], ann.user_id);
    let trackable_bob = bob.get("/api/v1/projects/trackable").await;
    assert_eq!(trackable_bob.json["projects"].as_array().unwrap().len(), 0);
    let trackable_ann = ann.get("/api/v1/projects/trackable").await;
    assert_eq!(trackable_ann.json["projects"].as_array().unwrap().len(), 1);

    let denied = bob
        .put(
            &format!("/api/v1/projects/{id}/members"),
            json!({"members": []}),
        )
        .await;
    assert_eq!(denied.status, 403);

    let unknown = admin
        .put(
            &format!("/api/v1/projects/{id}/members"),
            json!({"members": [{"user_id": 99999}]}),
        )
        .await;
    assert_eq!(unknown.status, 400);

    // Empty list: everybody may again.
    let open = admin
        .put(
            &format!("/api/v1/projects/{id}/members"),
            json!({"members": []}),
        )
        .await;
    assert_eq!(open.status, 200);
    let may_bob = app
        .read(move |r| twb_projects::may_track(r, bob.user_id, id))
        .await;
    assert!(may_bob);

    // An archived project takes no new time.
    admin
        .post(&format!("/api/v1/projects/{id}/archive"), json!({}))
        .await;
    let may_ann = app
        .read(move |r| twb_projects::may_track(r, ann.user_id, id))
        .await;
    assert!(!may_ann);
}

#[tokio::test]
async fn duplicating_a_project_copies_tasks_rates_members_fees_and_budgets_not_hours() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let ann = app.with_permissions(&["create_time_entries"]).await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &admin,
        json!({
            "name": "Base",
            "client_id": client_id,
            "billing_type": "fixed",
            "hourly_rate": 75,
            "budget_amount": 2000,
            "budget_threshold_percent": 90,
            "description": "Base project",
        }),
    )
    .await;
    let task_id = add_task(&app, id, admin.user_id, "Plan", Some("80")).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at) VALUES (?1, ?2, ?3)",
            params![task_id, ann.user_id, now],
        )?;
        Ok(())
    })
    .await;
    let rate = admin
        .post(
            &format!("/api/v1/projects/{id}/rate-overrides"),
            json!({"hourly_rate": 95, "effective_from": "2026-01-01"}),
        )
        .await;
    assert_eq!(rate.status, 201, "{}", rate.json);
    let member = admin
        .put(
            &format!("/api/v1/projects/{id}/members"),
            json!({"members": [{"user_id": ann.user_id, "role": "member"}]}),
        )
        .await;
    assert_eq!(member.status, 200, "{}", member.json);
    let fee = admin
        .post(
            &format!("/api/v1/projects/{id}/fees"),
            json!({"name": "Stage", "fee_date": "2026-03-01", "amount": "500"}),
        )
        .await;
    assert_eq!(fee.status, 201, "{}", fee.json);
    add_entry(&app, id, admin.user_id, 3600, Some("75"), true).await;

    let copy = admin
        .post(&format!("/api/v1/projects/{id}/duplicate"), json!({}))
        .await;
    assert_eq!(copy.status, 201, "{}", copy.json);
    let new_id = copy.json["project"]["id"].as_i64().unwrap();
    assert_ne!(new_id, id);
    assert_eq!(copy.json["project"]["name"], "Base (copy)");
    assert_eq!(copy.json["project"]["billing_type"], "fixed");
    assert_eq!(copy.json["project"]["budget_amount"], 2000);
    assert_eq!(copy.json["project"]["budget_threshold_percent"], 90);
    assert_eq!(copy.json["project"]["total_hours"], 0);

    let detail = admin.get(&format!("/api/v1/projects/{new_id}")).await;
    assert_eq!(detail.status, 200);
    let d = &detail.json;
    assert_eq!(d["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(d["tasks"][0]["name"], "Plan");
    assert_eq!(d["tasks"][0]["assignee_ids"][0], ann.user_id);
    assert_eq!(d["rate_overrides"].as_array().unwrap().len(), 1);
    assert_eq!(d["rate_overrides"][0]["hourly_rate"], 95);
    assert_eq!(d["fees"].as_array().unwrap().len(), 1);
    assert_eq!(d["fees"][0]["amount"], 500);
    assert_eq!(d["fees"][0]["is_billed"], false);
    assert_eq!(d["entries"].as_array().unwrap().len(), 0);
    assert_eq!(d["project"]["total_hours"], 0);
    let members = admin
        .get(&format!("/api/v1/projects/{new_id}/members"))
        .await;
    assert_eq!(members.json["members"][0]["user_id"], ann.user_id);

    // The original still has its hours.
    let original = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(original.json["entries"].as_array().unwrap().len(), 1);

    let viewer = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    assert_eq!(
        viewer
            .post(&format!("/api/v1/projects/{id}/duplicate"), json!({}))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn rate_overrides_follow_their_rules() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let other = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Rates", "client_id": client_id})).await;
    let base = format!("/api/v1/projects/{id}/rate-overrides");

    let empty = admin.get(&base).await;
    assert_eq!(empty.status, 200);
    assert!(empty.json["rate_overrides"].as_array().unwrap().is_empty());

    let made = admin
        .post(
            &base,
            json!({"user_id": other.user_id, "hourly_rate": 120.5, "effective_from": "2024-01-01", "effective_to": "2024-06-30"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["rate_override"]["hourly_rate"], 120.5);
    let override_id = made.json["rate_override"]["id"].as_i64().unwrap();

    let got = admin
        .get(&format!("/api/v1/rate-overrides/{override_id}"))
        .await;
    assert_eq!(got.status, 200);
    assert_eq!(got.json["rate_override"]["username"], other.username);

    let patched = admin
        .patch(
            &format!("/api/v1/rate-overrides/{override_id}"),
            json!({"hourly_rate": 130}),
        )
        .await;
    assert_eq!(patched.status, 200);
    assert_eq!(patched.json["rate_override"]["hourly_rate"], 130);

    // Overlap refused, non-overlap allowed.
    let overlap = admin
        .post(
            &base,
            json!({"user_id": other.user_id, "hourly_rate": 110, "effective_from": "2024-06-01", "effective_to": "2024-12-31"}),
        )
        .await;
    assert_eq!(overlap.status, 400);
    assert!(overlap.json["fields"]["effective_from"].as_str().is_some());
    let next = admin
        .post(
            &base,
            json!({"user_id": other.user_id, "hourly_rate": 110, "effective_from": "2024-07-01", "effective_to": "2024-12-31"}),
        )
        .await;
    assert_eq!(next.status, 201);

    let negative = admin.post(&base, json!({"hourly_rate": -5})).await;
    assert_eq!(negative.status, 400);
    assert!(negative.json["fields"]["hourly_rate"].as_str().is_some());
    let inverted = admin
        .post(&base, json!({"hourly_rate": 80, "effective_from": "2024-06-01", "effective_to": "2024-01-01"}))
        .await;
    assert_eq!(inverted.status, 400);
    assert!(inverted.json["fields"]["effective_to"].as_str().is_some());

    let wide = admin
        .post(&base, json!({"hourly_rate": 90, "user_id": null}))
        .await;
    assert_eq!(wide.status, 201);
    assert_eq!(wide.json["rate_override"]["user_id"], Value::Null);

    let denied = other.post(&base, json!({"hourly_rate": 100})).await;
    assert_eq!(denied.status, 403);
    let read_only = app.api_key(&admin, &["read:projects"]).await;
    assert_eq!(
        read_only
            .post(&base, json!({"hourly_rate": 100}))
            .await
            .status,
        403
    );

    let removed = admin
        .delete(&format!("/api/v1/rate-overrides/{override_id}"))
        .await;
    assert_eq!(removed.status, 200);
    assert_eq!(
        admin
            .get(&format!("/api/v1/rate-overrides/{override_id}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn costs_can_be_added_changed_and_deleted() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let other = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Costed", "client_id": client_id})).await;
    let equipment = add_expense_category(&app, "Equipment", "equipment").await;
    let hosting = add_expense_category(&app, "Hosting", "hosting").await;
    let base = format!("/api/v1/projects/{id}/costs");

    let empty = admin.get(&base).await;
    assert_eq!(empty.status, 200);
    assert_eq!(empty.json["costs"].as_array().unwrap().len(), 0);

    let made = admin
        .post(
            &base,
            json!({"description": "Laptop", "category": "EQUIPMENT", "amount": 1200, "cost_date": "2026-03-01", "billable": true}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let cost = &made.json["cost"];
    assert_eq!(cost["category_id"], equipment);
    assert_eq!(cost["category"], "equipment");
    assert_eq!(cost["category_name"], "Equipment");
    let cost_id = cost["id"].as_i64().unwrap();

    let legacy = admin
        .post(
            &base,
            json!({"description": "Misc", "category": "misc-stuff", "amount": 10, "cost_date": "2026-03-02", "billable": false}),
        )
        .await;
    assert_eq!(legacy.status, 201);
    assert_eq!(legacy.json["cost"]["category_id"], Value::Null);
    assert_eq!(legacy.json["cost"]["category"], "misc-stuff");

    let by_id = admin
        .post(
            &base,
            json!({"description": "Server", "category_id": hosting, "amount": 20, "cost_date": "2026-03-02"}),
        )
        .await;
    assert_eq!(by_id.status, 201);
    assert_eq!(by_id.json["cost"]["category"], "hosting");
    let by_id_id = by_id.json["cost"]["id"].as_i64().unwrap();

    for bad in [
        json!({"description": "No cat", "amount": 1, "cost_date": "2026-03-01"}),
        json!({"description": "Bad cat", "category_id": 99999, "amount": 1, "cost_date": "2026-03-01"}),
        json!({"description": "Zero", "category": "equipment", "amount": 0, "cost_date": "2026-03-01"}),
        json!({"description": "Bad date", "category": "equipment", "amount": 1, "cost_date": "nope"}),
    ] {
        let reply = admin.post(&base, bad).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
    }

    let list = admin.get(&base).await;
    assert_eq!(list.json["costs"].as_array().unwrap().len(), 3);
    assert_eq!(list.json["total_costs"], 1230);
    assert_eq!(list.json["billable_costs"], 1220);
    assert_eq!(list.json["count"], 3);

    let patched = admin
        .patch(
            &format!("/api/v1/project-costs/{cost_id}"),
            json!({"notes": "Purchased", "category_id": hosting}),
        )
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    assert_eq!(patched.json["cost"]["notes"], "Purchased");
    assert_eq!(patched.json["cost"]["category_id"], hosting);

    let denied = other
        .patch(
            &format!("/api/v1/project-costs/{cost_id}"),
            json!({"notes": "mine"}),
        )
        .await;
    assert_eq!(denied.status, 403);

    // A cost on an issued invoice cannot change its money or be deleted.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-2', 'Harbour', ?1, '2026-03-01', '2026-03-31', 'issued', 1, ?2, ?2)",
            params![client_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE project_costs SET invoiced = 1, invoice_id = ?1 WHERE id = ?2",
            params![invoice_id, by_id_id],
        )?;
        Ok(())
    })
    .await;
    let locked = admin
        .patch(
            &format!("/api/v1/project-costs/{by_id_id}"),
            json!({"amount": 99}),
        )
        .await;
    assert_eq!(locked.status, 400);
    assert_eq!(locked.json["code"], "cost_locked");
    let locked_delete = admin
        .delete(&format!("/api/v1/project-costs/{by_id_id}"))
        .await;
    assert_eq!(locked_delete.status, 400);

    let removed = admin
        .delete(&format!("/api/v1/project-costs/{cost_id}"))
        .await;
    assert_eq!(removed.status, 200);
    assert_eq!(
        admin
            .get(&format!("/api/v1/project-costs/{cost_id}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn recurring_costs_generate_a_cost_and_move_to_their_next_date() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Recurring", "client_id": client_id})).await;
    let hosting = add_expense_category(&app, "Hosting", "hosting").await;
    let base = format!("/api/v1/projects/{id}/recurring-costs");

    let bad = admin
        .post(&base, json!({"description": "Bad", "category_id": hosting, "amount": 5, "frequency": "hourly", "next_run_date": "2026-03-01"}))
        .await;
    assert_eq!(bad.status, 400);

    let made = admin
        .post(
            &base,
            json!({"description": "Monthly hosting", "category_id": hosting, "amount": 20, "frequency": "monthly", "next_run_date": "2026-03-01"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let item = &made.json["recurring_cost"];
    assert_eq!(item["category_id"], hosting);
    assert_eq!(item["category"], "hosting");
    assert_eq!(item["frequency"], "monthly");
    let rid = item["id"].as_i64().unwrap();

    let list = admin.get(&base).await;
    assert_eq!(list.json["recurring_costs"].as_array().unwrap().len(), 1);

    let generated = admin
        .post(&format!("{base}/{rid}/generate-now"), json!({}))
        .await;
    assert_eq!(generated.status, 200, "{}", generated.json);
    assert_eq!(generated.json["success"], true);
    let cost_id = generated.json["cost_id"].as_i64().unwrap();
    let costs = admin.get(&format!("/api/v1/projects/{id}/costs")).await;
    assert_eq!(costs.json["count"], 1);
    assert_eq!(costs.json["costs"][0]["id"], cost_id);
    assert_eq!(costs.json["costs"][0]["recurring_cost_id"], rid);
    let recurring = admin.get(&format!("/api/v1/recurring-costs/{rid}")).await;
    assert_eq!(
        recurring.json["recurring_cost"]["next_run_date"],
        "2026-04-01"
    );

    // The clock job runs due templates once; running twice adds nothing.
    app.set_now("2026-04-02T03:00:00Z");
    app.run_job("projects.recurring_costs").await;
    let costs = admin.get(&format!("/api/v1/projects/{id}/costs")).await;
    assert_eq!(costs.json["count"], 2);
    app.run_job("projects.recurring_costs").await;
    let costs = admin.get(&format!("/api/v1/projects/{id}/costs")).await;
    assert_eq!(costs.json["count"], 2);

    let patched = admin
        .patch(
            &format!("/api/v1/recurring-costs/{rid}"),
            json!({"amount": 25}),
        )
        .await;
    assert_eq!(patched.status, 200);
    assert_eq!(patched.json["recurring_cost"]["amount"], 25);
    let removed = admin
        .delete(&format!("/api/v1/recurring-costs/{rid}"))
        .await;
    assert_eq!(removed.status, 200);
}

#[tokio::test]
async fn fixed_fees_are_added_monthly_and_locked_on_a_bill() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let hourly = new_project(&admin, json!({"name": "Hourly", "client_id": client_id})).await;
    let fixed = new_project(
        &admin,
        json!({"name": "Fixed", "client_id": client_id, "billing_type": "fixed"}),
    )
    .await;
    let fees = format!("/api/v1/projects/{fixed}/fees");

    let on_hourly = admin
        .post(
            &format!("/api/v1/projects/{hourly}/fees"),
            json!({"name": "No", "fee_date": "2026-03-01", "amount": 10}),
        )
        .await;
    assert_eq!(on_hourly.status, 404);

    let zero = admin
        .post(
            &fees,
            json!({"name": "Free", "fee_date": "2026-03-01", "amount": 0}),
        )
        .await;
    assert_eq!(zero.status, 201);
    assert_eq!(zero.json["fee"]["amount"], 0);
    let negative = admin
        .post(
            &fees,
            json!({"name": "Bad", "fee_date": "2026-03-01", "amount": -1}),
        )
        .await;
    assert_eq!(negative.status, 400);
    let blank = admin
        .post(
            &fees,
            json!({"name": "  ", "fee_date": "2026-03-01", "amount": 10}),
        )
        .await;
    assert_eq!(blank.status, 400);

    let monthly = admin
        .post(
            &format!("{fees}/monthly"),
            json!({"name": "Retainer", "amount": 500, "first_date": "2026-01-31", "months": 4}),
        )
        .await;
    assert_eq!(monthly.status, 201, "{}", monthly.json);
    let dates: Vec<String> = monthly.json["fees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["fee_date"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        dates,
        ["2026-01-31", "2026-02-28", "2026-03-31", "2026-04-30"]
    );
    let too_many = admin
        .post(
            &format!("{fees}/monthly"),
            json!({"name": "X", "amount": 1, "first_date": "2026-01-01", "months": 61}),
        )
        .await;
    assert_eq!(too_many.status, 400);

    let fee_id = monthly.json["fees"][0]["id"].as_i64().unwrap();
    let edited = admin
        .put(
            &format!("{fees}/{fee_id}"),
            json!({"name": "Retainer 2", "fee_date": "2026-01-30", "amount": 550}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["fee"]["amount"], 550);

    // Once the fee is on a bill line it stays, and the project cannot go back to hourly.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-F', 'Harbour', ?1, '2026-03-01', '2026-03-31', 'draft', 1, ?2, ?2)",
            params![client_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, created_at)
             VALUES (?1, 'Retainer', 10000, 5500000, 5500000, ?2)",
            params![invoice_id, now],
        )?;
        let item_id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE project_fees SET invoice_id = ?1, invoice_item_id = ?2 WHERE id = ?3",
            params![invoice_id, item_id, fee_id],
        )?;
        Ok(())
    })
    .await;
    let locked_edit = admin
        .put(
            &format!("{fees}/{fee_id}"),
            json!({"name": "New", "fee_date": "2026-01-30", "amount": 1}),
        )
        .await;
    assert_eq!(locked_edit.status, 400);
    assert_eq!(locked_edit.json["code"], "fee_billed");
    let locked_delete = admin.delete(&format!("{fees}/{fee_id}")).await;
    assert_eq!(locked_delete.status, 400);
    let to_hourly = admin
        .patch(
            &format!("/api/v1/projects/{fixed}"),
            json!({"billing_type": "hourly"}),
        )
        .await;
    assert_eq!(to_hourly.status, 400);
    assert_eq!(to_hourly.json["code"], "has_billed_fees");

    let detail = admin.get(&format!("/api/v1/projects/{fixed}")).await;
    assert_eq!(detail.json["fees"].as_array().unwrap().len(), 5);
    assert_eq!(detail.json["fees_total"], 2050);
}

#[tokio::test]
async fn extra_goods_are_added_and_totals_add_up() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let other = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Goods", "client_id": client_id})).await;
    let base = format!("/api/v1/projects/{id}/goods");

    let made = admin
        .post(
            &base,
            json!({"name": "Cable", "category": "material", "quantity": 2, "unit_price": "10.50", "billable": true}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let good = &made.json["good"];
    assert_eq!(good["total_amount"], 21);
    let good_id = good["id"].as_i64().unwrap();

    let free = admin
        .post(
            &base,
            json!({"name": "Manual", "unit_price": 5, "billable": false}),
        )
        .await;
    assert_eq!(free.status, 201);
    let list = admin.get(&base).await;
    assert_eq!(list.json["count"], 2);
    assert_eq!(list.json["total_amount"], 26);
    assert_eq!(list.json["billable_amount"], 21);

    for bad in [
        json!({"name": "Bad", "unit_price": -1}),
        json!({"name": "Bad", "unit_price": 1, "quantity": 0}),
        json!({"name": "Bad", "unit_price": 1, "category": "food"}),
        json!({"name": "", "unit_price": 1}),
    ] {
        assert_eq!(admin.post(&base, bad).await.status, 400);
    }

    let edited = admin
        .put(
            &format!("{base}/{good_id}"),
            json!({"name": "Cable 2", "quantity": 3, "unit_price": 10}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["good"]["total_amount"], 30);

    let denied = other.delete(&format!("{base}/{good_id}")).await;
    assert_eq!(denied.status, 403);

    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-G', 'Harbour', ?1, '2026-03-01', '2026-03-31', 'draft', 1, ?2, ?2)",
            params![client_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE extra_goods SET invoice_id = ?1 WHERE id = ?2",
            params![invoice_id, good_id],
        )?;
        Ok(())
    })
    .await;
    let refused = admin.delete(&format!("{base}/{good_id}")).await;
    assert_eq!(refused.status, 400);
    let free_id = free.json["good"]["id"].as_i64().unwrap();
    assert_eq!(admin.delete(&format!("{base}/{free_id}")).await.status, 200);
}

type Part<'a> = (
    &'a str,
    Option<(&'a str, &'a str, &'a [u8])>,
    Option<&'a str>,
);

fn multipart(parts: &[Part<'_>]) -> (String, Vec<u8>) {
    let boundary = "----twbtestboundary";
    let mut body = Vec::new();
    for (name, file, value) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        if let Some((filename, mime, bytes)) = file {
            body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        } else if let Some(value) = value {
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                    .as_bytes(),
            );
        }
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn attachments_are_uploaded_downloaded_and_deleted() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let stranger = app.member().await;
    let other = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Files", "client_id": client_id})).await;
    let pdf: &[u8] = b"%PDF-1.4 spec";

    let (content_type, body) = multipart(&[
        ("description", None, Some("Contract")),
        ("file", Some(("spec.pdf", "application/pdf", pdf)), None),
    ]);
    let upload = admin
        .send(
            Method::POST,
            &format!("/api/v1/projects/{id}/attachments"),
            &content_type,
            body,
        )
        .await;
    assert_eq!(upload.status, 201, "{}", upload.json);
    let attachment = &upload.json["attachment"];
    assert_eq!(attachment["original_filename"], "spec.pdf");
    assert_eq!(attachment["file_size"], pdf.len() as i64);
    assert_eq!(attachment["is_pdf"], true);
    assert_eq!(attachment["file_extension"], ".pdf");
    let attachment_id = attachment["id"].as_i64().unwrap();

    let list = admin
        .get(&format!("/api/v1/projects/{id}/attachments"))
        .await;
    assert_eq!(list.json["attachments"].as_array().unwrap().len(), 1);

    let download = admin
        .get(&format!(
            "/api/v1/projects/attachments/{attachment_id}/download"
        ))
        .await;
    assert_eq!(download.status, 200);
    assert_eq!(download.body, pdf);

    assert_eq!(
        stranger
            .get(&format!(
                "/api/v1/projects/attachments/{attachment_id}/download"
            ))
            .await
            .status,
        404
    );
    assert_eq!(
        other
            .delete(&format!("/api/v1/projects/attachments/{attachment_id}"))
            .await
            .status,
        403
    );

    let (content_type, body) = multipart(&[(
        "file",
        Some(("evil.exe", "application/octet-stream", b"MZ")),
        None,
    )]);
    let refused = admin
        .send(
            Method::POST,
            &format!("/api/v1/projects/{id}/attachments"),
            &content_type,
            body,
        )
        .await;
    assert_eq!(refused.status, 400);
    let (content_type, body) = multipart(&[("description", None, Some("x"))]);
    let none = admin
        .send(
            Method::POST,
            &format!("/api/v1/projects/{id}/attachments"),
            &content_type,
            body,
        )
        .await;
    assert_eq!(none.status, 400);

    let removed = admin
        .delete(&format!("/api/v1/projects/attachments/{attachment_id}"))
        .await;
    assert_eq!(removed.status, 200);
    assert_eq!(
        admin
            .get(&format!(
                "/api/v1/projects/attachments/{attachment_id}/download"
            ))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn a_project_page_gathers_entries_tasks_comments_and_totals() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(&admin, json!({"name": "Page", "client_id": client_id})).await;
    add_task(&app, id, admin.user_id, "Review", None).await;
    add_entry(&app, id, ann.user_id, 7200, Some("50"), true).await;
    add_entry(&app, id, admin.user_id, 1800, Some("50"), true).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO comments (content, project_id, user_id, created_at, updated_at) VALUES ('Looks good', ?1, ?2, ?3, ?3)",
            params![id, ann.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO milestones (project_id, name, due_date, status, created_by, created_at, updated_at)
             VALUES (?1, 'Stage 1', '2026-03-10', 'upcoming', ?2, ?3, ?3)",
            params![id, admin.user_id, now],
        )?;
        Ok(())
    })
    .await;

    let reply = admin.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let d = &reply.json;
    assert_eq!(d["entries"].as_array().unwrap().len(), 2);
    assert_eq!(d["time_entries_pagination"]["total"], 2);
    assert_eq!(d["tasks"][0]["name"], "Review");
    assert_eq!(d["comments"][0]["content"], "Looks good");
    assert_eq!(d["milestones"][0]["name"], "Stage 1");
    assert_eq!(d["user_totals"].as_array().unwrap().len(), 2);
    assert_eq!(d["project"]["total_hours"], 2.5);
    assert_eq!(d["project"]["estimated_cost"], 125);

    let milestones = admin
        .get(&format!("/api/v1/projects/{id}/milestones"))
        .await;
    assert_eq!(milestones.json["milestones"].as_array().unwrap().len(), 1);
    let made = admin
        .post(
            &format!("/api/v1/projects/{id}/milestones"),
            json!({"name": "Stage 2", "due_date": "2026-02-01"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["milestone"]["is_overdue"], true);
    let bad = admin
        .post(
            &format!("/api/v1/projects/{id}/milestones"),
            json!({"name": ""}),
        )
        .await;
    assert_eq!(bad.status, 400);

    let overview = admin
        .get(&format!("/api/v1/projects/{id}/time-entries-overview"))
        .await;
    assert_eq!(overview.status, 200);
    assert_eq!(overview.json["total_entries"], 2);
    assert_eq!(overview.json["total_hours"], 2.5);
    assert_eq!(overview.json["groups"].as_array().unwrap().len(), 1);

    let denied = ann.get(&format!("/api/v1/projects/{id}")).await;
    assert_eq!(denied.status, 404);
    let member_own = ann.get("/api/v1/projects").await;
    assert_eq!(member_own.json["total"], 0);
}

#[tokio::test]
async fn the_health_and_burndown_count_hours_and_money() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &admin,
        json!({"name": "Health", "client_id": client_id, "budget_amount": 1000, "estimated_hours": 10}),
    )
    .await;
    add_entry(&app, id, admin.user_id, 36000, Some("100"), true).await; // 10 h * 100 = 1000
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, due_date, created_by, created_at, updated_at)
             VALUES (?1, 'Overdue', 'todo', '2026-01-01', ?2, ?3, ?3)",
            params![id, admin.user_id, now],
        )?;
        tx.execute(
            "INSERT INTO expenses (user_id, project_id, title, category, amount, tax_amount, expense_date, created_at, updated_at)
             VALUES (?1, ?2, 'Travel', 'travel', 500000, 50000, '2026-03-01', ?3, ?3)",
            params![admin.user_id, id, now],
        )?;
        Ok(())
    })
    .await;

    let health = admin.get(&format!("/api/v1/projects/{id}/health")).await;
    assert_eq!(health.status, 200, "{}", health.json);
    let h = &health.json["health"];
    assert_eq!(h["status"], "red");
    assert_eq!(h["budget"]["amount"], 1000);
    assert_eq!(h["budget"]["consumed"], 1055);
    assert_eq!(h["budget"]["burn_percent"], 105.5);
    assert_eq!(h["tasks"]["total"], 1);
    assert_eq!(h["tasks"]["overdue"], 1);
    assert_eq!(h["hours"]["tracked"], 10);
    assert_eq!(h["hours"]["remaining"], 0);
    assert_eq!(h["contributors"][0]["hours"], 10);
    assert_eq!(h["overdue_tasks"][0]["name"], "Overdue");

    let burndown = admin.get(&format!("/api/v1/projects/{id}/burndown")).await;
    assert_eq!(burndown.status, 200, "{}", burndown.json);
    assert_eq!(burndown.json["labels"].as_array().unwrap().len(), 30);
    assert_eq!(burndown.json["estimated_hours"], 10);
    assert_eq!(
        burndown.json["actual_cumulative"].as_array().unwrap()[29],
        10
    );

    let dash = admin
        .get(&format!("/api/v1/projects/{id}/dashboard?period=month"))
        .await;
    assert_eq!(dash.status, 200, "{}", dash.json);
    assert_eq!(dash.json["budget_data"]["budget_amount"], 1000);
    assert_eq!(dash.json["task_stats"]["total"], 1);
    assert_eq!(dash.json["team_contributions"][0]["total_hours"], 10);
    assert_eq!(dash.json["cost_data"]["total_costs"], 0);
    assert!(
        !dash.json["recent_activities"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn reprice_unbilled_changes_only_unbilled_entries() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let member = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &admin,
        json!({"name": "Reprice", "client_id": client_id, "hourly_rate": 100}),
    )
    .await;

    let first = add_entry(&app, id, admin.user_id, 3600, Some("50"), true).await;
    let second = add_entry(&app, id, admin.user_id, 7200, Some("50"), true).await;
    let non_billable = add_entry(&app, id, admin.user_id, 3600, Some("50"), false).await;
    let paid = add_entry(&app, id, admin.user_id, 3600, Some("50"), true).await;
    let on_draft = add_entry(&app, id, admin.user_id, 3600, Some("50"), true).await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute("UPDATE time_entries SET paid = 1 WHERE id = ?1", [paid])?;
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('DRAFT-1', 'Harbour', ?1, '2026-03-01', '2026-03-31', 'draft', 1, ?2, ?2)",
            params![client_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at)
             VALUES (?1, ?2, 10000, ?3)",
            params![on_draft, invoice_id, now],
        )?;
        Ok(())
    })
    .await;

    let denied = member
        .get(&format!("/api/v1/projects/{id}/reprice-unbilled"))
        .await;
    assert_eq!(denied.status, 403);
    let denied_post = member
        .post(
            &format!("/api/v1/projects/{id}/reprice-unbilled"),
            json!({}),
        )
        .await;
    assert_eq!(denied_post.status, 403);

    let preview = admin
        .get(&format!("/api/v1/projects/{id}/reprice-unbilled"))
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["changed"], 3);
    assert_eq!(preview.json["skipped_billed"], 2);
    assert_eq!(preview.json["old_amount"], 150); // 1+2 h at 50; non-billable hours count zero
    assert_eq!(preview.json["new_amount"], 300);
    let unchanged: Option<Dec4> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT billable_rate FROM time_entries WHERE id = ?1",
                [first],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(unchanged, Some(Dec4::parse("50").unwrap()));

    let applied = admin
        .post(
            &format!("/api/v1/projects/{id}/reprice-unbilled"),
            json!({}),
        )
        .await;
    assert_eq!(applied.status, 200, "{}", applied.json);
    assert_eq!(applied.json["changed"], 3);
    let rate_of = |id: i64| {
        let app = &app;
        async move {
            app.read(move |r| {
                Ok(r.query_row(
                    "SELECT billable_rate FROM time_entries WHERE id = ?1",
                    [id],
                    |x| x.get::<_, Option<Dec4>>(0),
                )?)
            })
            .await
        }
    };
    assert_eq!(rate_of(first).await, Some(Dec4::parse("100").unwrap()));
    assert_eq!(rate_of(second).await, Some(Dec4::parse("100").unwrap()));
    assert_eq!(
        rate_of(non_billable).await,
        Some(Dec4::parse("100").unwrap())
    );
    assert_eq!(rate_of(paid).await, Some(Dec4::parse("50").unwrap()));
    assert_eq!(rate_of(on_draft).await, Some(Dec4::parse("50").unwrap()));

    // A second run changes nothing.
    let again = admin
        .post(
            &format!("/api/v1/projects/{id}/reprice-unbilled"),
            json!({}),
        )
        .await;
    assert_eq!(again.json["changed"], 0);
}

#[tokio::test]
async fn a_tasks_rate_is_used_when_no_override_applies() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &admin,
        json!({"name": "Task rate", "client_id": client_id, "hourly_rate": 60}),
    )
    .await;
    let task_id = add_task(&app, id, admin.user_id, "Special", Some("120")).await;
    let entry = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time, duration_seconds,
                     billable, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-03-04', ?4, ?4, 3600, 1, ?4, ?4)",
                params![admin.user_id, id, task_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let preview = admin
        .get(&format!("/api/v1/projects/{id}/reprice-unbilled"))
        .await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["new_amount"], 120);
    let _ = entry;

    // An override for the person wins over the task's rate.
    let ann = app.member().await;
    let own_entry = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time, duration_seconds,
                     billable, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-03-04', ?4, ?4, 3600, 1, ?4, ?4)",
                params![ann.user_id, id, task_id, now],
            )?;
            tx.execute(
                "INSERT INTO rate_overrides (project_id, user_id, hourly_rate, effective_from, created_at, updated_at)
                 VALUES (?1, ?2, 1500000, '2026-01-01', ?3, ?3)",
                params![id, ann.user_id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let _ = own_entry;
    let preview = admin
        .get(&format!("/api/v1/projects/{id}/reprice-unbilled"))
        .await;
    assert_eq!(preview.json["new_amount"], 270); // 120 + 150
}

#[tokio::test]
async fn bulk_wrong_input_and_other_people() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let viewer = app.role("viewer").await;
    let client_id = add_client(&app, "Harbour", true).await;
    let a = new_project(&admin, json!({"name": "A", "client_id": client_id})).await;
    let b = new_project(&admin, json!({"name": "B", "client_id": client_id})).await;

    let denied = viewer
        .post("/api/v1/projects/bulk-delete", json!({"project_ids": [a]}))
        .await;
    assert_eq!(denied.status, 403);
    let denied = viewer
        .post(
            "/api/v1/projects/bulk-status-change",
            json!({"project_ids": [a], "new_status": "archived"}),
        )
        .await;
    assert_eq!(denied.status, 403);
    let empty = admin
        .post("/api/v1/projects/bulk-delete", json!({"project_ids": []}))
        .await;
    assert_eq!(empty.status, 400);
    let ok = admin
        .get("/api/v1/projects?per_page=1&page=2&sort=-name")
        .await;
    assert_eq!(ok.json["projects"].as_array().unwrap().len(), 1);
    assert_eq!(ok.json["projects"][0]["id"], a);
    assert_eq!(ok.json["pagination"]["has_prev"], true);
    let _ = b;
}

#[tokio::test]
async fn export_has_the_old_columns_in_order() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    new_project(
        &admin,
        json!({"name": "Export Me", "client_id": client_id, "code": "EX", "hourly_rate": 80, "billing_ref": "PO-1"}),
    )
    .await;
    let reply = admin.get("/api/v1/projects/export").await;
    assert_eq!(reply.status, 200);
    let text = reply.text();
    let header = text.lines().next().unwrap_or("");
    assert!(header.starts_with('\u{feff}'));
    assert!(header.contains("ID,Name,Code,Client,Description,Status,Billable,Hourly Rate,Budget Amount,Budget Threshold %,Estimated Hours,Billing Reference,Created At,Updated At"));
    assert!(text.contains("Export Me"));
    assert!(text.contains("PO-1"));
}

#[tokio::test]
async fn project_events_go_only_to_people_who_may_see_the_project() {
    let app = TestApp::new(vec![twb_projects::area()]).await;
    let admin = app.admin().await;
    let client_id = add_client(&app, "Harbour", true).await;
    let id = new_project(
        &admin,
        json!({"name": "Scoped", "client_id": client_id}),
    )
    .await;
    let text: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT audience FROM core_events WHERE name = 'project.created' AND json_extract(payload, '$.project_id') = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    let audience: Value = serde_json::from_str(&text).expect("an audience");
    assert_eq!(audience["project_id"], json!(id), "{audience}");
}
