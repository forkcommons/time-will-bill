use twb_core::Dec4;
use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const CLIENTS: &str = "/api/v1/clients";

async fn app() -> TestApp {
    TestApp::new(vec![twb_clients::area(), twb_projects::area()]).await
}

async fn make_client(who: &Client, name: &str) -> Value {
    let reply = who
        .post(
            CLIENTS,
            json!({"name": name, "email": "client@example.test"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["client"].clone()
}

async fn make_id(who: &Client, name: &str) -> i64 {
    make_client(who, name).await["id"].as_i64().unwrap()
}

/// A client made by the program itself, for scope tests (a member may not create clients).
async fn insert_client(
    app: &TestApp,
    name: &str,
    created_by: i64,
    billable: bool,
    fields: Option<&str>,
) -> i64 {
    let name = name.to_owned();
    let fields = fields.map(str::to_owned);
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, billable, status, created_by, created_at, updated_at, prepaid_reset_day,
                 portal_enabled, portal_issues_enabled, custom_fields)
             VALUES (?1, ?2, 'active', ?3, ?4, ?4, 1, 0, 1, ?5)",
            params![name, billable, created_by, now, fields],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn insert_project(
    app: &TestApp,
    client_id: i64,
    name: &str,
    billable: bool,
    status: &str,
) -> i64 {
    let (name, status) = (name.to_owned(), status.to_owned());
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO projects (name, client_id, billable, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![name, client_id, billable, status, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn insert_entry(
    app: &TestApp,
    user_id: i64,
    client_id: i64,
    project_id: Option<i64>,
    work_date: &str,
    seconds: i64,
    billable: bool,
    rate: Option<i64>,
    invoiced: Option<&str>,
) -> i64 {
    let (work_date, invoiced) = (work_date.to_owned(), invoiced.map(str::to_owned));
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                 duration_seconds, billable, billable_rate, invoice_number, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4 || 'T08:00:00Z', ?4 || 'T09:00:00Z', ?5, ?6, ?7, ?8, 'work', ?9, ?9)",
            params![user_id, project_id, client_id, work_date, seconds, billable, rate, invoiced, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn insert_invoice(
    app: &TestApp,
    number: &str,
    client_id: i64,
    client_name: &str,
    issued: &str,
    due: &str,
    terms: Option<&str>,
    status: &str,
    created_by: i64,
    entity: Option<(i64, i64)>,
) -> i64 {
    let (number, client_name, issued, due) = (
        number.to_owned(),
        client_name.to_owned(),
        issued.to_owned(),
        due.to_owned(),
    );
    let (terms, status) = (terms.map(str::to_owned), status.to_owned());
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, terms, status,
                 created_by, created_at, updated_at, billing_entity_id, client_entity_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10, ?11)",
            params![
                number,
                client_name,
                client_id,
                issued,
                due,
                terms,
                status,
                created_by,
                now,
                entity.map(|e| e.0),
                entity.map(|e| e.1)
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

// ==================== Clients ====================

/// A reset day over 28 is taken and limited to 28 (compare item 5).
#[tokio::test]
async fn a_prepaid_reset_day_over_28_is_taken_and_limited_to_28() {
    let app = app().await;
    let boss = app.manager().await;
    let reply = boss
        .post(
            CLIENTS,
            json!({"name": "Thirty One", "prepaid_reset_day": 31}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["client"]["prepaid_reset_day"], 28);
    let id = reply.json["client"]["id"].as_i64().unwrap();
    let changed = boss
        .put(&format!("{CLIENTS}/{id}"), json!({"prepaid_reset_day": 29}))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["client"]["prepaid_reset_day"], 28);
    let zero = boss
        .put(&format!("{CLIENTS}/{id}"), json!({"prepaid_reset_day": 0}))
        .await;
    assert_eq!(zero.status, 200, "{}", zero.json);
    assert_eq!(zero.json["client"]["prepaid_reset_day"], 1);
}

/// A 0 rate is "not set": the reply is null, as the old client showed it (compare item 11).
#[tokio::test]
async fn a_zero_default_rate_is_shown_as_not_set() {
    let app = app().await;
    let boss = app.manager().await;
    let reply = boss
        .post(CLIENTS, json!({"name": "Free", "default_hourly_rate": 0}))
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["client"]["default_hourly_rate"], Value::Null);
    let id = reply.json["client"]["id"].as_i64().unwrap();
    assert_eq!(
        boss.get(&format!("{CLIENTS}/{id}")).await.json["client"]["default_hourly_rate"],
        Value::Null
    );
    // The dropdown list of clients says the same.
    let listed = boss.get("/api/v1/clients?per_page=100").await;
    assert_eq!(listed.json["items"][0]["default_hourly_rate"], Value::Null);
}

/// The estimated total cost leaves out fixed-fee hours until they are on a bill that is not
/// cancelled, and rounds each entry's hours to two decimals first (compare item 9).
#[tokio::test]
async fn the_estimated_total_cost_follows_old_billable_money() {
    let app = app().await;
    let boss = app.manager().await;
    let user = boss.user_id;
    let client = make_id(&boss, "Acme").await;
    let hourly = insert_project(&app, client, "Hourly", true, "active").await;
    let fixed = insert_project(&app, client, "Fixed", true, "active").await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE projects SET is_fixed_fee = 1, hourly_rate = 1000000 WHERE id = ?1",
            [fixed],
        )?;
        Ok(())
    })
    .await;
    // 18 s is 0.005 h: each entry rounds to 0.01 h (0.02 h together), at 100 an hour = 2.00.
    insert_entry(
        &app,
        user,
        client,
        Some(hourly),
        "2026-02-10",
        18,
        true,
        Some(1_000_000),
        None,
    )
    .await;
    insert_entry(
        &app,
        user,
        client,
        Some(hourly),
        "2026-02-11",
        18,
        true,
        Some(1_000_000),
        None,
    )
    .await;
    // 3 h on the fixed-fee project: no money until they are on a bill that is not cancelled.
    let fixed_entry = insert_entry(
        &app,
        user,
        client,
        Some(fixed),
        "2026-02-10",
        10800,
        true,
        Some(1_000_000),
        None,
    )
    .await;
    let invoice = insert_invoice(
        &app,
        "INV-1",
        client,
        "Acme",
        "2026-02-28",
        "2026-03-30",
        None,
        "draft",
        user,
        None,
    )
    .await;
    let cost = |stage: &'static str| {
        let boss = boss.clone();
        async move {
            let got = boss.get(&format!("{CLIENTS}/{client}")).await;
            assert_eq!(got.status, 200, "{stage}: {}", got.json);
            got.json["client"]["estimated_total_cost"].clone()
        }
    };
    assert_eq!(cost("fixed fee off a bill").await, json!(2));
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at)
             VALUES (?1, ?2, 3000000, '2026-02-28T00:00:00Z')",
            params![fixed_entry, invoice],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(cost("fixed fee on a bill").await, json!(302));
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET status = 'cancelled' WHERE id = ?1",
            [invoice],
        )?;
        Ok(())
    })
    .await;
    assert_eq!(cost("fixed fee on a cancelled bill").await, json!(2));
}

#[tokio::test]
async fn a_client_is_made_read_changed_and_deleted() {
    let app = app().await;
    let boss = app.manager().await;
    let reply = boss
        .post(
            CLIENTS,
            json!({
                "name": "  Acme  ",
                "email": "hello@acme.test",
                "phone": " 555 ",
                "country": "at",
                "provincia": "mi",
                "default_hourly_rate": "75.50",
                "billable": true,
                "prepaid_hours_monthly": 10,
                "prepaid_reset_day": 5,
                "custom_fields": {"erp": "42"}
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let client = &reply.json["client"];
    assert_eq!(client["name"], "Acme");
    assert_eq!(client["phone"], "555");
    assert_eq!(client["country"], "AT");
    assert_eq!(client["provincia"], "MI");
    assert_eq!(client["default_hourly_rate"], json!(75.5));
    assert_eq!(client["prepaid_hours_monthly"], json!(10));
    assert_eq!(client["prepaid_reset_day"], 5);
    assert_eq!(client["status"], "active");
    assert_eq!(client["is_active"], true);
    assert_eq!(client["custom_fields"], json!({"erp": "42"}));
    assert_eq!(client["can_edit"], true);
    let id = client["id"].as_i64().unwrap();

    let read = boss.get(&format!("{CLIENTS}/{id}")).await;
    assert_eq!(read.status, 200, "{}", read.json);
    assert_eq!(read.json["client"]["name"], "Acme");
    assert_eq!(read.json["contacts"].as_array().unwrap().len(), 0);

    let list = boss
        .get(&format!("{CLIENTS}?sort=name&status=active&q=acme"))
        .await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["clients"], list.json["items"]);
    assert_eq!(list.json["pagination"]["page"], 1);

    let changed = boss
        .put(
            &format!("{CLIENTS}/{id}"),
            json!({"name": "Acme AG", "description": null, "email": "new@acme.test",
                   "custom_fields": {"erp": "43"}, "billable": true}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["client"]["name"], "Acme AG");
    assert_eq!(changed.json["client"]["email"], "new@acme.test");
    assert_eq!(
        changed.json["client"]["custom_fields"],
        json!({"erp": "43"})
    );
    assert_eq!(changed.json["cascaded_projects"], 0);

    // A field left out stays; null clears.
    let patched = boss
        .patch(&format!("{CLIENTS}/{id}"), json!({"phone": "999"}))
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    assert_eq!(patched.json["client"]["phone"], "999");
    assert_eq!(patched.json["client"]["email"], "new@acme.test");
    let cleared = boss
        .patch(&format!("{CLIENTS}/{id}"), json!({"phone": null}))
        .await;
    assert_eq!(cleared.json["client"]["phone"], Value::Null);

    let deleted = boss.delete(&format!("{CLIENTS}/{id}")).await;
    assert_eq!(deleted.status, 204);
    assert_eq!(boss.get(&format!("{CLIENTS}/{id}")).await.status, 404);
    let events = app.events().await;
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"client.created"));
    assert!(names.contains(&"client.updated"));
    assert!(names.contains(&"client.deleted"));
}

#[tokio::test]
async fn a_bad_client_input_is_refused() {
    let app = app().await;
    let boss = app.manager().await;
    for body in [
        json!({}),
        json!({"name": "   "}),
        json!({"name": "A", "email": "not-an-email"}),
        json!({"name": "A", "prepaid_hours_monthly": -1}),
    ] {
        let reply = boss.post(CLIENTS, body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.json);
        assert_eq!(reply.json["code"], "validation_error");
    }
    let id = make_id(&boss, "Acme").await;
    assert_eq!(
        boss.post(CLIENTS, json!({"name": "Acme"})).await.status,
        400
    );
    assert_eq!(
        boss.put(&format!("{CLIENTS}/{id}"), json!({"name": "Acme"}))
            .await
            .status,
        200
    );
    assert_eq!(
        boss.put(&format!("{CLIENTS}/{id}"), json!({"email": "bad"}))
            .await
            .status,
        400
    );
    assert_eq!(boss.get(&format!("{CLIENTS}/nope")).await.status, 404);
    assert_eq!(boss.get(&format!("{CLIENTS}/999999")).await.status, 404);
}

#[tokio::test]
async fn a_person_without_permission_cannot_change_clients() {
    let app = app().await;
    let boss = app.manager().await;
    let member = app.member().await;
    let id = make_id(&boss, "Acme").await;
    let viewer = app.with_permissions(&["view_all_clients"]).await;

    assert_eq!(member.post(CLIENTS, json!({"name": "X"})).await.status, 403);
    assert_eq!(boss.post(CLIENTS, json!({"name": "X"})).await.status, 201);
    // Can see, may not change.
    assert_eq!(viewer.get(&format!("{CLIENTS}/{id}")).await.status, 200);
    assert_eq!(
        viewer
            .put(&format!("{CLIENTS}/{id}"), json!({"name": "Changed"}))
            .await
            .status,
        403
    );
    assert_eq!(
        viewer
            .post(&format!("{CLIENTS}/{id}/archive"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(viewer.delete(&format!("{CLIENTS}/{id}")).await.status, 403);
    assert_eq!(
        viewer
            .post(&format!("{CLIENTS}/{id}/attachments"), json!({}))
            .await
            .status,
        400 // not a form; the permission check runs after the form is read
    );
    assert_eq!(
        viewer.get(&format!("{CLIENTS}/{id}/notes")).await.status,
        200
    );
    assert_eq!(
        viewer
            .post(&format!("{CLIENTS}/{id}/notes"), json!({"content": "x"}))
            .await
            .status,
        403
    );
    assert_eq!(
        viewer
            .post("/api/v1/clients/bulk-delete", json!({"client_ids": [id]}))
            .await
            .status,
        403
    );
    assert_eq!(
        viewer
            .post(
                "/api/v1/clients/bulk-status-change",
                json!({"client_ids": [id], "new_status": "inactive"})
            )
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn a_client_of_another_person_is_not_found() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let id = insert_client(&app, "Ann's", ann.user_id, true, None).await;
    assert_eq!(ann.get(&format!("{CLIENTS}/{id}")).await.status, 200);
    assert_eq!(bob.get(&format!("{CLIENTS}/{id}")).await.status, 404);
    assert_eq!(bob.get(&format!("{CLIENTS}/{id}/notes")).await.status, 404);
    assert_eq!(
        bob.put(&format!("{CLIENTS}/{id}"), json!({"name": "Stolen"}))
            .await
            .status,
        404
    );
    assert_eq!(bob.delete(&format!("{CLIENTS}/{id}")).await.status, 404);
    assert_eq!(
        bob.get(&format!("/api/v1/clients/{id}/contacts"))
            .await
            .status,
        404
    );
    // The list only has the own client.
    let list = ann.get(CLIENTS).await;
    assert_eq!(list.json["total"], 1);
    let other = bob.get(CLIENTS).await;
    assert_eq!(other.json["total"], 0);
    // The own client, but no edit permission for the "user" role.
    assert_eq!(
        ann.put(&format!("{CLIENTS}/{id}"), json!({"name": "Mine"}))
            .await
            .status,
        403
    );
    let (ann_id, bob_id) = (ann.user_id, bob.user_id);
    let scope = app
        .read(move |r| {
            let ann = twb_core::User::load(r, ann_id)?.expect("ann");
            let bob = twb_core::User::load(r, bob_id)?.expect("bob");
            Ok((
                twb_clients::helpers::get_allowed_client_ids(r, &ann)?,
                twb_clients::helpers::get_allowed_client_ids(r, &bob)?,
                twb_clients::helpers::user_can_access_client(r, &ann, id)?,
                twb_clients::helpers::user_can_access_client(r, &bob, id)?,
            ))
        })
        .await;
    assert_eq!(scope.0, Some(vec![id]));
    assert_eq!(scope.1, Some(vec![]));
    assert!(scope.2);
    assert!(!scope.3);
}

#[tokio::test]
async fn prices_are_hidden_without_see_prices() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    boss.put(
        &format!("{CLIENTS}/{id}"),
        json!({"default_hourly_rate": "75"}),
    )
    .await;
    let no_price = app.with_permissions(&["view_all_clients"]).await;

    let seen = no_price.get(&format!("{CLIENTS}/{id}")).await;
    assert_eq!(seen.status, 200, "{}", seen.json);
    assert_eq!(seen.json["client"]["default_hourly_rate"], Value::Null);
    assert_eq!(seen.json["client"]["estimated_total_cost"], Value::Null);
    assert_eq!(
        no_price
            .get(&format!("{CLIENTS}?sort=-default_hourly_rate"))
            .await
            .status,
        400
    );
    let options = no_price.get("/api/v1/clients/options").await;
    assert_eq!(options.json["clients"][0]["default_rate"], Value::Null);

    let boss_seen = boss.get(&format!("{CLIENTS}/{id}")).await;
    assert_eq!(boss_seen.json["client"]["default_hourly_rate"], json!(75));
    let boss_options = boss.get("/api/v1/clients/options").await;
    assert_eq!(boss_options.json["clients"][0]["default_rate"], json!(75));
}

#[tokio::test]
async fn an_api_key_needs_its_scope() {
    let app = app().await;
    let admin = app.admin().await;
    let id = make_id(&admin, "Acme").await;
    let reader = app.api_key(&admin, &["read:clients"]).await;
    let writer = app.api_key(&admin, &["write:clients"]).await;

    assert_eq!(reader.get(CLIENTS).await.status, 200);
    assert_eq!(reader.get(&format!("{CLIENTS}/{id}")).await.status, 200);
    assert_eq!(
        reader.post(CLIENTS, json!({"name": "No"})).await.status,
        403
    );
    assert_eq!(
        writer.post(CLIENTS, json!({"name": "Yes"})).await.status,
        201
    );
    assert_eq!(writer.get(CLIENTS).await.status, 403);
    // A key cannot use a door without a token scope.
    assert_eq!(
        reader
            .post(&format!("{CLIENTS}/{id}/archive"), json!({}))
            .await
            .status,
        403
    );
    assert_eq!(app.anonymous().get(CLIENTS).await.status, 401);
}

#[tokio::test]
async fn a_non_billable_client_cascades_to_projects() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    let project = insert_project(&app, id, "Site", true, "active").await;
    let reply = boss
        .put(&format!("{CLIENTS}/{id}"), json!({"billable": false}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["client"]["billable"], false);
    assert_eq!(reply.json["cascaded_projects"], 1);
    let billable: bool = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT billable FROM projects WHERE id = ?1",
                [project],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(!billable);
}

#[tokio::test]
async fn archive_and_activate_and_bulk_changes() {
    let app = app().await;
    let boss = app.manager().await;
    let (a, b) = (make_id(&boss, "A").await, make_id(&boss, "B").await);
    let archived = boss
        .post(&format!("{CLIENTS}/{a}/archive"), json!({}))
        .await;
    assert_eq!(archived.status, 200, "{}", archived.json);
    assert_eq!(archived.json["client"]["status"], "inactive");
    let active = boss
        .post(&format!("{CLIENTS}/{a}/activate"), json!({}))
        .await;
    assert_eq!(active.json["client"]["status"], "active");

    let changed = boss
        .post(
            "/api/v1/clients/bulk-status-change",
            json!({"client_ids": [a, b], "new_status": "inactive"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["updated"], 2);
    assert_eq!(
        boss.get(&format!("{CLIENTS}?status=inactive")).await.json["total"],
        2
    );
    assert_eq!(
        boss.get(&format!("{CLIENTS}?status=active")).await.json["total"],
        0
    );
    assert_eq!(
        boss.post(
            "/api/v1/clients/bulk-status-change",
            json!({"client_ids": [a], "new_status": "nope"})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        boss.post(
            "/api/v1/clients/bulk-status-change",
            json!({"client_ids": []})
        )
        .await
        .status,
        400
    );

    insert_project(&app, b, "Site", true, "active").await;
    let deleted = boss
        .post("/api/v1/clients/bulk-delete", json!({"client_ids": [b, a]}))
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["deleted"], 1);
    assert_eq!(deleted.json["skipped"], 1);
    assert!(
        deleted.json["errors"][0]
            .as_str()
            .unwrap()
            .contains("Has projects")
    );
    assert_eq!(boss.get(&format!("{CLIENTS}/{a}")).await.status, 404);
    assert_eq!(boss.get(&format!("{CLIENTS}/{b}")).await.status, 200);
}

#[tokio::test]
async fn a_client_with_projects_or_invoices_cannot_be_deleted() {
    let app = app().await;
    let boss = app.manager().await;
    let with_project = make_id(&boss, "Proj").await;
    insert_project(&app, with_project, "Site", true, "active").await;
    let reply = boss.delete(&format!("{CLIENTS}/{with_project}")).await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert!(reply.json["error"].as_str().unwrap().contains("projects"));

    let with_invoice = make_id(&boss, "Inv").await;
    insert_invoice(
        &app,
        "INV-1",
        with_invoice,
        "Inv",
        "2026-03-01",
        "2026-03-31",
        None,
        "draft",
        boss.user_id,
        None,
    )
    .await;
    let reply = boss.delete(&format!("{CLIENTS}/{with_invoice}")).await;
    assert_eq!(reply.status, 409, "{}", reply.json);
    assert!(reply.json["error"].as_str().unwrap().contains("invoices"));

    let with_things = make_id(&boss, "Things").await;
    let contact = boss
        .post(
            &format!("{CLIENTS}/{with_things}/contacts"),
            json!({"first_name": "Ada", "last_name": "Lovelace"}),
        )
        .await;
    assert_eq!(contact.status, 201, "{}", contact.json);
    assert_eq!(
        boss.delete(&format!("{CLIENTS}/{with_things}"))
            .await
            .status,
        204
    );
    let left: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM contacts WHERE client_id = ?1",
                [with_things],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(left, 0);
}

#[tokio::test]
async fn each_person_sets_the_own_contacts_menu_entry() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.manager().await);
    let page = "/api/v1/settings/contacts";
    assert_eq!(ann.get(page).await.json, json!({"ui_show_contacts": true}));
    assert_eq!(
        ann.put(page, json!({"ui_show_contacts": false})).await.json,
        json!({"ui_show_contacts": false})
    );
    assert_eq!(bob.get(page).await.json, json!({"ui_show_contacts": true}));
}

// ==================== Notes ====================

#[tokio::test]
async fn notes_follow_the_author_and_the_client() {
    let app = app().await;
    let (boss, admin) = (app.manager().await, app.admin().await);
    let member = app.member().await;
    let client_id = make_id(&boss, "Acme").await;

    let first = boss
        .post(
            &format!("{CLIENTS}/{client_id}/notes"),
            json!({"content": "  First note  ", "is_important": false}),
        )
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    assert_eq!(first.json["note"]["content"], "First note");
    let note_id = first.json["note"]["id"].as_i64().unwrap();
    let second = admin
        .post(
            &format!("{CLIENTS}/{client_id}/notes"),
            json!({"content": "Important one", "is_important": true}),
        )
        .await;
    assert_eq!(second.status, 201, "{}", second.json);
    let important_id = second.json["note"]["id"].as_i64().unwrap();

    let list = boss.get(&format!("{CLIENTS}/{client_id}/notes")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 2);
    assert_eq!(list.json["notes"][0]["id"], important_id);
    assert_eq!(list.json["notes"][0]["is_important"], true);
    assert_eq!(list.json["notes"][0]["author_name"], admin.username);
    assert_eq!(list.json["notes"][0]["client_name"], "Acme");
    assert_eq!(list.json["notes"][0]["can_edit"], false);

    // The author may edit, another manager may not, an admin may.
    assert_eq!(
        boss.put(
            &format!("/api/v1/client-notes/{note_id}"),
            json!({"content": "Mine"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        admin
            .put(
                &format!("/api/v1/client-notes/{note_id}"),
                json!({"content": "Admin edit"})
            )
            .await
            .status,
        200
    );
    assert_eq!(
        boss.put(
            &format!("/api/v1/client-notes/{important_id}"),
            json!({"content": "No"})
        )
        .await
        .status,
        403
    );
    assert_eq!(
        boss.post(
            &format!("{CLIENTS}/{client_id}/notes/{note_id}/toggle-important"),
            json!({})
        )
        .await
        .json["is_important"],
        true
    );
    assert_eq!(
        boss.post(
            &format!("{CLIENTS}/{client_id}/notes/{note_id}/toggle-important"),
            json!({})
        )
        .await
        .json["is_important"],
        false
    );
    assert_eq!(
        boss.post(
            &format!("{CLIENTS}/{client_id}/notes/{important_id}/toggle-important"),
            json!({})
        )
        .await
        .status,
        403
    );
    assert_eq!(
        boss.post(
            &format!("{CLIENTS}/{client_id}/notes"),
            json!({"content": "   "})
        )
        .await
        .status,
        400
    );

    let single = boss.get(&format!("/api/v1/client-notes/{note_id}")).await;
    assert_eq!(single.json["note"]["content"], "Admin edit");
    assert_eq!(
        member
            .get(&format!("/api/v1/client-notes/{note_id}"))
            .await
            .status,
        404
    );
    assert_eq!(
        member
            .post(
                &format!("{CLIENTS}/{client_id}/notes"),
                json!({"content": "No access"})
            )
            .await
            .status,
        404
    );

    let important = boss
        .get(&format!(
            "/api/v1/client-notes/important?client_id={client_id}"
        ))
        .await;
    assert_eq!(important.json["notes"].as_array().unwrap().len(), 1);
    let recent = boss.get("/api/v1/client-notes/recent?limit=5").await;
    assert_eq!(recent.json["notes"].as_array().unwrap().len(), 2);
    let mine = boss
        .get(&format!(
            "/api/v1/client-notes/user/{}?limit=5",
            boss.user_id
        ))
        .await;
    assert_eq!(mine.json["notes"].as_array().unwrap().len(), 1);
    assert_eq!(
        boss.get(&format!("/api/v1/client-notes/user/{}", admin.user_id))
            .await
            .status,
        403
    );

    let deleted = boss
        .delete(&format!("/api/v1/client-notes/{note_id}"))
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(
        boss.delete(&format!("/api/v1/client-notes/{important_id}"))
            .await
            .status,
        403
    );
    assert_eq!(
        admin
            .delete(&format!("/api/v1/client-notes/{important_id}"))
            .await
            .status,
        200
    );
    assert_eq!(
        boss.get(&format!("{CLIENTS}/{client_id}/notes")).await.json["total"],
        0
    );
}

// ==================== Contacts ====================

#[tokio::test]
async fn contacts_live_under_their_client() {
    let app = app().await;
    let boss = app.manager().await;
    let client_id = make_id(&boss, "Acme").await;
    let base = format!("{CLIENTS}/{client_id}/contacts");

    let missing = boss.post(&base, json!({"first_name": "Ada"})).await;
    assert_eq!(missing.status, 400, "{}", missing.json);
    let first = boss
        .post(
            &base,
            json!({"first_name": "  Ada ", "last_name": "Lovelace", "email": "ada@acme.test",
                   "role": "billing", "is_primary": true, "tags": "vip, old"}),
        )
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    let first_id = first.json["contact"]["id"].as_i64().unwrap();
    assert_eq!(first.json["contact"]["full_name"], "Ada Lovelace");
    assert_eq!(first.json["contact"]["tags"], json!(["vip", "old"]));

    let second = boss
        .post(
            &base,
            json!({"first_name": "Grace", "last_name": "Hopper", "title": "Admiral", "is_primary": true}),
        )
        .await;
    assert_eq!(second.status, 201, "{}", second.json);
    let second_id = second.json["contact"]["id"].as_i64().unwrap();
    assert_eq!(
        second.json["contact"]["display_name"],
        "Grace Hopper - Admiral"
    );

    let list = boss.get(&base).await;
    assert_eq!(list.json["contacts"].as_array().unwrap().len(), 2);
    let ada = list.json["contacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == first_id)
        .unwrap();
    assert_eq!(ada["is_primary"], false);

    let toggled = boss
        .post(
            &format!("/api/v1/contacts/{first_id}/set-primary"),
            json!({}),
        )
        .await;
    assert_eq!(toggled.status, 200, "{}", toggled.json);
    let primary: Option<i64> = app
        .read(move |r| Ok(twb_clients::store::primary_contact(r, client_id)?.map(|c| c.id)))
        .await;
    assert_eq!(primary, Some(first_id));
    let list = boss.get(&base).await;
    let grace = list.json["contacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == second_id)
        .unwrap();
    assert_eq!(grace["is_primary"], false);

    let changed = boss
        .put(
            &format!("/api/v1/contacts/{second_id}"),
            json!({"phone": "123", "tags": "navy, pioneer"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["contact"]["phone"], "123");
    assert_eq!(changed.json["contact"]["tags"], json!(["navy", "pioneer"]));

    let comm = boss
        .post(
            &format!("/api/v1/contacts/{second_id}/communications"),
            json!({"type": "email", "direction": "inbound", "subject": "Hello", "content": "Body",
                   "communication_date": "2026-03-04T09:30:00Z", "follow_up_date": "2026-03-10"}),
        )
        .await;
    assert_eq!(comm.status, 201, "{}", comm.json);
    assert_eq!(comm.json["communication"]["type"], "email");
    assert_eq!(
        comm.json["communication"]["communication_date"],
        "2026-03-04T09:30:00Z"
    );
    assert_eq!(
        comm.json["communication"]["follow_up_date"],
        "2026-03-10T00:00:00Z"
    );
    let bad = boss
        .post(
            &format!("/api/v1/contacts/{second_id}/communications"),
            json!({"type": "email", "communication_date": "soon"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    let comms = boss
        .get(&format!("/api/v1/contacts/{second_id}/communications"))
        .await;
    assert_eq!(comms.json["communications"].as_array().unwrap().len(), 1);

    let deleted = boss.delete(&format!("/api/v1/contacts/{second_id}")).await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    let list = boss.get(&base).await;
    assert_eq!(list.json["contacts"].as_array().unwrap().len(), 1);
    let still = boss.get(&format!("/api/v1/contacts/{second_id}")).await;
    assert_eq!(still.status, 200);
    assert_eq!(still.json["contact"]["is_active"], false);

    // A viewer of the client sees the contact but may not change it.
    let viewer = app.with_permissions(&["view_all_clients"]).await;
    assert_eq!(
        viewer
            .get(&format!("/api/v1/contacts/{first_id}"))
            .await
            .status,
        200
    );
    assert_eq!(
        viewer
            .put(
                &format!("/api/v1/contacts/{first_id}"),
                json!({"phone": "x"})
            )
            .await
            .status,
        403
    );
    let member = app.member().await;
    assert_eq!(
        member
            .get(&format!("/api/v1/contacts/{first_id}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn the_contacts_module_can_be_switched_off() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    assert_eq!(
        boss.get(&format!("{CLIENTS}/{id}/contacts")).await.status,
        200
    );
    app.write(|tx| tx.set_setting("disabled_module_ids", r#"["contacts"]"#))
        .await;
    let reply = boss.get(&format!("{CLIENTS}/{id}/contacts")).await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json["code"], "module_disabled");
    app.write(|tx| tx.set_setting("disabled_module_ids", "[]"))
        .await;
    assert_eq!(
        boss.get(&format!("{CLIENTS}/{id}/contacts")).await.status,
        200
    );
}

#[tokio::test]
async fn communication_templates_are_made_and_changed() {
    let app = app().await;
    let boss = app.manager().await;
    assert_eq!(
        boss.post("/api/v1/communication-templates", json!({}))
            .await
            .status,
        400
    );
    let made = boss
        .post(
            "/api/v1/communication-templates",
            json!({"name": "Follow up", "type": "email", "direction": "outbound",
                   "subject": "Checking in", "content": "Hello"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["template"]["id"].as_i64().unwrap();
    let list = boss.get("/api/v1/communication-templates").await;
    assert_eq!(list.json["templates"].as_array().unwrap().len(), 1);
    let one = boss
        .get(&format!("/api/v1/communication-templates/{id}"))
        .await;
    assert_eq!(one.json["template"]["name"], "Follow up");
    let changed = boss
        .put(
            &format!("/api/v1/communication-templates/{id}"),
            json!({"name": "Follow up 2", "type": "call", "subject": null, "content": "Bye"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["template"]["name"], "Follow up 2");
    assert_eq!(changed.json["template"]["subject"], Value::Null);
    assert_eq!(changed.json["template"]["content"], "Bye");
}

// ==================== Attachments ====================

fn multipart(boundary: &str, filename: &str, bytes: &[u8], data: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend(bytes);
    body.extend(
        format!(
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"data\"\r\n\r\n{data}\r\n--{boundary}--\r\n"
        )
        .as_bytes(),
    );
    body
}

#[tokio::test]
async fn a_file_is_uploaded_downloaded_and_deleted() {
    let app = app().await;
    let boss = app.manager().await;
    let client_id = make_id(&boss, "Acme").await;
    let boundary = "----twbclients";
    let png = b"\x89PNG\r\n\x1a\nrest";
    let body = multipart(
        boundary,
        "Scan.PNG",
        png,
        r#"{"description":"Contract","is_visible_to_client":true}"#,
    );
    let reply = boss
        .send(
            Method::POST,
            &format!("{CLIENTS}/{client_id}/attachments"),
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let attachment = &reply.json["attachment"];
    let attachment_id = attachment["id"].as_i64().unwrap();
    assert_eq!(attachment["original_filename"], "Scan.PNG");
    assert_eq!(attachment["description"], "Contract");
    assert_eq!(attachment["is_visible_to_client"], true);
    assert_eq!(attachment["is_image"], true);
    assert_eq!(attachment["file_size"], png.len());
    assert_eq!(
        attachment["download_url"],
        format!("/api/v1/clients/attachments/{attachment_id}/download")
    );

    let detail = boss.get(&format!("{CLIENTS}/{client_id}")).await;
    assert_eq!(detail.json["attachments"].as_array().unwrap().len(), 1);

    let download = boss
        .get(&format!(
            "/api/v1/clients/attachments/{attachment_id}/download"
        ))
        .await;
    assert_eq!(download.status, 200);
    assert_eq!(&download.body[..8], &png[..8]);
    let member = app.member().await;
    assert_eq!(
        member
            .get(&format!(
                "/api/v1/clients/attachments/{attachment_id}/download"
            ))
            .await
            .status,
        404
    );

    let bad_body = multipart(boundary, "virus.exe", b"MZ", "{}");
    let bad = boss
        .send(
            Method::POST,
            &format!("{CLIENTS}/{client_id}/attachments"),
            &format!("multipart/form-data; boundary={boundary}"),
            bad_body,
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);

    let viewer = app.with_permissions(&["view_all_clients"]).await;
    assert_eq!(
        viewer
            .delete(&format!("/api/v1/clients/attachments/{attachment_id}"))
            .await
            .status,
        403
    );
    assert_eq!(
        boss.delete(&format!("/api/v1/clients/attachments/{attachment_id}"))
            .await
            .status,
        204
    );
    assert_eq!(
        boss.get(&format!(
            "/api/v1/clients/attachments/{attachment_id}/download"
        ))
        .await
        .status,
        404
    );
}

// ==================== Messages ====================

#[tokio::test]
async fn messages_reach_the_client_hub() {
    let app = app().await;
    let boss = app.manager().await;
    let member = app.member().await;
    let client_id = make_id(&boss, "Acme").await;
    let base = format!("{CLIENTS}/{client_id}/messages");

    assert_eq!(boss.post(&base, json!({"body": "  "})).await.status, 400);
    let sent = boss.post(&base, json!({"body": " Hello there "})).await;
    assert_eq!(sent.status, 201, "{}", sent.json);
    assert_eq!(sent.json["message"]["body"], "Hello there");
    assert_eq!(sent.json["message"]["sender_type"], "team");
    let first_id = sent.json["message"]["id"].as_i64().unwrap();

    // A message from the client side, as the portal will write it.
    let cid = client_id;
    let client_message = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO client_messages (client_id, sender_type, sender_name, body, attachments, created_at, updated_at)
                 VALUES (?1, 'client', 'Ada', 'Thanks', '[]', ?2, ?2)",
                params![cid, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;

    let poll = boss.get(&format!("{base}/poll?after_id={first_id}")).await;
    assert_eq!(poll.status, 200, "{}", poll.json);
    assert_eq!(poll.json["messages"].as_array().unwrap().len(), 1);
    assert_eq!(poll.json["messages"][0]["body"], "Thanks");

    let listed = boss.get(&base).await;
    assert_eq!(listed.json["messages"].as_array().unwrap().len(), 2);
    let read_at: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT read_at FROM client_messages WHERE id = ?1",
                [client_message],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(read_at.is_some());

    assert_eq!(member.get(&base).await.status, 404);
    assert_eq!(member.post(&base, json!({"body": "No"})).await.status, 404);
}

// ==================== Portal email ====================

#[tokio::test]
async fn the_portal_password_email_sets_a_token_and_queues_mail() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    let no_email = boss
        .put(&format!("{CLIENTS}/{id}"), json!({"email": null}))
        .await;
    assert_eq!(no_email.status, 200, "{}", no_email.json);
    assert_eq!(
        boss.post(
            &format!("{CLIENTS}/{id}/send-portal-password-email"),
            json!({})
        )
        .await
        .status,
        400
    );

    let missing_username = boss
        .put(&format!("{CLIENTS}/{id}"), json!({"portal_enabled": true}))
        .await;
    assert_eq!(missing_username.status, 400, "{}", missing_username.json);
    assert!(
        missing_username.json["fields"]["portal_username"]
            .as_str()
            .is_some()
    );

    let enabled = boss
        .put(
            &format!("{CLIENTS}/{id}"),
            json!({"email": "client@example.test", "portal_enabled": true,
                   "portal_username": "acme-portal", "portal_password": "secretpass123",
                   "portal_issues_enabled": true, "custom_domain": "https://Portal.Acme.test/x"}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);
    assert_eq!(enabled.json["client"]["portal_enabled"], true);
    assert_eq!(enabled.json["client"]["portal_username"], "acme-portal");
    assert_eq!(enabled.json["client"]["custom_domain"], "portal.acme.test");
    let hash: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT portal_password_hash FROM clients WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    let hash = hash.unwrap();
    assert_ne!(hash, "secretpass123");

    // A second client may not take the same portal username or domain.
    let other = make_id(&boss, "Other").await;
    let dup = boss
        .put(
            &format!("{CLIENTS}/{other}"),
            json!({"portal_enabled": true, "portal_username": "acme-portal"}),
        )
        .await;
    assert_eq!(dup.status, 400, "{}", dup.json);
    let dup_domain = boss
        .put(
            &format!("{CLIENTS}/{other}"),
            json!({"portal_enabled": true, "portal_username": "other", "custom_domain": "portal.acme.test"}),
        )
        .await;
    assert_eq!(dup_domain.status, 400, "{}", dup_domain.json);

    let sent = boss
        .post(
            &format!("{CLIENTS}/{id}/send-portal-password-email"),
            json!({}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    let (token, expires): (Option<String>, Option<String>) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT password_setup_token, password_setup_token_expires FROM clients WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    let token = token.unwrap();
    assert!(expires.is_some());
    let mails = app.mails().await;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, vec!["client@example.test".to_owned()]);
    assert!(mails[0].text.contains(&token));

    let disabled = boss
        .put(&format!("{CLIENTS}/{id}"), json!({"portal_enabled": false}))
        .await;
    assert_eq!(disabled.json["client"]["portal_enabled"], false);
    assert_eq!(disabled.json["client"]["portal_username"], Value::Null);
    let hash_after: Option<String> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT portal_password_hash FROM clients WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(hash_after, None);
}

// ==================== Export ====================

#[tokio::test]
async fn the_list_exports_as_csv() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    boss.put(
        &format!("{CLIENTS}/{id}"),
        json!({"default_hourly_rate": "75", "custom_fields": {"erp": "42"}}),
    )
    .await;
    let made = boss
        .post(
            &format!("{CLIENTS}/{id}/contacts"),
            json!({"first_name": "Ada", "last_name": "Lovelace", "is_primary": true}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);

    let reply = boss.get("/api/v1/clients/export.csv").await;
    assert_eq!(reply.status, 200);
    let text = reply.text();
    assert!(text.starts_with("name,description,contact_person,email,phone,address,default_hourly_rate,status,prepaid_hours_monthly,prepaid_reset_day,custom_field_erp,contact_1_first_name"));
    assert!(text.contains("Acme"));
    assert!(text.contains("75.00"));
    assert!(text.contains("Ada"));

    let no_price = app.with_permissions(&["view_all_clients"]).await;
    let reply = no_price.get("/api/v1/clients/export.csv").await;
    assert_eq!(reply.status, 200);
    let text = reply.text();
    assert!(text.contains("Acme"));
    assert!(!text.contains("75.00"));
}

// ==================== Helpers ====================

#[tokio::test]
async fn the_locked_client_and_billable_helpers_follow_the_old_rules() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    let project = insert_project(&app, id, "Site", true, "active").await;

    let lock: Option<i64> = app
        .write(move |tx| {
            tx.set_setting("locked_client_id", &id.to_string())?;
            twb_clients::helpers::locked_client_id(tx)
        })
        .await;
    assert_eq!(lock, Some(id));
    let locked = app
        .read(twb_clients::helpers::get_locked_client)
        .await
        .unwrap();
    assert_eq!(locked.name, "Acme");
    let enforced = app
        .read(move |r| twb_clients::helpers::enforce_locked_client_id(r, Some(999)))
        .await;
    assert_eq!(enforced, Some(id));

    let active = app.read(twb_clients::store::get_active_clients).await;
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, id);
    let boss_id = boss.user_id;
    let active_for = app
        .read(move |r| {
            let user = twb_core::User::load(r, boss_id)?.expect("manager");
            twb_clients::store::get_active_clients_for_user(r, &user)
        })
        .await;
    assert_eq!(active_for.len(), 1);

    // An archived client is not the locked client.
    boss.post(&format!("{CLIENTS}/{id}/archive"), json!({}))
        .await;
    assert!(
        app.read(twb_clients::helpers::get_locked_client)
            .await
            .is_none()
    );
    assert!(
        app.read(twb_clients::store::get_active_clients)
            .await
            .is_empty()
    );
    let none: Option<i64> = app
        .write(|tx| {
            tx.set_setting("locked_client_id", "0")?;
            twb_clients::helpers::enforce_locked_client_id(tx, Some(999))
        })
        .await;
    assert_eq!(none, Some(999));

    let resolved = app
        .read(move |r| {
            twb_clients::helpers::resolve_billable_for_ids(r, Some(project), Some(id), Some(true))
        })
        .await;
    assert!(resolved.billable);

    boss.put(&format!("{CLIENTS}/{id}"), json!({"billable": false}))
        .await;
    let resolved = app
        .read(move |r| {
            twb_clients::helpers::resolve_billable_for_ids(r, Some(project), None, Some(true))
        })
        .await;
    assert!(!resolved.billable);
    assert_eq!(resolved.client_id, Some(id));
}

#[tokio::test]
async fn invoice_defaults_come_from_the_newest_invoice() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    let empty = make_id(&boss, "Empty").await;
    insert_invoice(
        &app,
        "OLD",
        id,
        "Acme",
        "2023-12-01",
        "2023-12-16",
        Some("Net 15"),
        "sent",
        boss.user_id,
        None,
    )
    .await;
    insert_invoice(
        &app,
        "NEW",
        id,
        "Acme",
        "2026-01-01",
        "2026-02-15",
        Some("Net 45"),
        "sent",
        boss.user_id,
        None,
    )
    .await;
    insert_invoice(
        &app,
        "CANCEL",
        id,
        "Acme",
        "2026-02-01",
        "2026-02-06",
        Some("Cancelled terms"),
        "cancelled",
        boss.user_id,
        None,
    )
    .await;
    let defaults = app
        .read(move |r| twb_clients::helpers::client_defaults(r, &[id, empty]))
        .await;
    let acme = defaults.get(&id).unwrap();
    assert_eq!(acme.terms, "Net 45");
    assert_eq!(acme.days, Some(45));
    assert_eq!(acme.client, "Acme");
    assert!(!defaults.contains_key(&empty));
    assert_eq!(
        app.read(move |r| twb_clients::helpers::due_days_for(r, id))
            .await,
        45
    );
    assert_eq!(
        app.read(move |r| twb_clients::helpers::due_days_for(r, empty))
            .await,
        30
    );
}

#[tokio::test]
async fn entities_and_approvals_and_notifications_helpers() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    let project = insert_project(&app, id, "Site", true, "active").await;
    let entry = insert_entry(
        &app,
        boss.user_id,
        id,
        Some(project),
        "2026-03-02",
        3600,
        true,
        None,
        None,
    )
    .await;

    // Approvals.
    let approval = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO client_time_approvals (time_entry_id, project_id, client_id, status, requested_by,
                     requested_at, created_at, updated_at) VALUES (?1, ?2, ?3, 'pending', ?4, ?5, ?5, ?5)",
                params![entry, project, id, 1, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let pending = app
        .read(move |r| twb_clients::helpers::pending_approvals_for_client(r, id))
        .await;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].status, "pending");
    let approved = app
        .write(move |tx| twb_clients::helpers::approve_approval(tx, approval, 7, Some("ok")))
        .await;
    assert_eq!(approved.status, "approved");
    assert_eq!(approved.approved_by, Some(7));
    let pending = app
        .read(move |r| twb_clients::helpers::pending_approvals_for_client(r, id))
        .await;
    assert!(pending.is_empty());
    let rejected = app
        .write(move |tx| twb_clients::helpers::reject_approval(tx, approval, 8, "no"))
        .await;
    assert_eq!(rejected.status, "rejected");
    assert_eq!(rejected.rejection_reason.as_deref(), Some("no"));
    let cancelled = app
        .write(move |tx| twb_clients::helpers::cancel_approval(tx, approval))
        .await;
    assert_eq!(cancelled.status, "cancelled");

    // Entities.
    let (entity, client_entity) = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO billing_entities (short_name, legal_name, status, created_at, updated_at)
                 VALUES ('AC', 'Acme Holding', 'active', ?1, ?1)",
                [now],
            )?;
            let entity = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO client_entities (client_id, legal_name, registration_number, country, status,
                     created_at, updated_at) VALUES (?1, 'Acme GmbH', 'REG1', 'AT', 'active', ?2, ?2)",
                params![id, now],
            )?;
            let client_entity = tx.last_insert_rowid();
            Ok((entity, client_entity))
        })
        .await;
    insert_invoice(
        &app,
        "ENT-1",
        id,
        "Acme",
        "2026-01-01",
        "2026-01-31",
        None,
        "sent",
        boss.user_id,
        Some((entity, client_entity)),
    )
    .await;
    let entity_id = app
        .read(move |r| {
            Ok(twb_clients::helpers::default_entity_ids_by_client(r)?
                .get(&id)
                .copied())
        })
        .await;
    assert_eq!(entity_id, Some(entity));
    let found = app
        .read(move |r| twb_clients::helpers::default_entity_for_client(r, id))
        .await
        .unwrap();
    assert_eq!(found.short_name, "AC");
    let snapshot = app
        .read(move |r| twb_clients::helpers::client_entity_buyer_snapshot(r, client_entity))
        .await
        .unwrap();
    assert_eq!(snapshot["legal_name"], "Acme GmbH");
    assert_eq!(snapshot["registration_number"], "REG1");
    assert!(
        app.read(move |r| twb_clients::helpers::client_entity_is_used(r, client_entity))
            .await
    );

    // Notifications.
    let notification = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO client_notifications (client_id, type, title, message, extra_data, created_at)
                 VALUES (?1, 'invoice_created', 'New invoice', 'See it', '{\"invoice_id\": 5}', ?2)",
                params![id, now],
            )?;
            tx.execute(
                "INSERT INTO client_notification_preferences (client_id, created_at, updated_at) VALUES (?1, ?2, ?2)",
                params![id, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let unread = app
        .read(move |r| twb_clients::helpers::unread_notifications(r, id))
        .await;
    assert_eq!(unread, 1);
    let recent = app
        .read(move |r| twb_clients::helpers::recent_notifications(r, id, 10))
        .await;
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].metadata["invoice_id"], 5);
    app.write(move |tx| twb_clients::helpers::mark_notification_read(tx, notification))
        .await;
    let unread = app
        .read(move |r| twb_clients::helpers::unread_notifications(r, id))
        .await;
    assert_eq!(unread, 0);
    let prefs = app
        .read(move |r| twb_clients::helpers::notification_prefs(r, id))
        .await
        .unwrap();
    assert!(twb_clients::helpers::prefs_send_email(
        &prefs,
        "invoice_created"
    ));
    assert!(!twb_clients::helpers::prefs_send_email(
        &prefs,
        "project_status_change"
    ));
}

#[tokio::test]
async fn custom_fields_and_links_and_search_helpers() {
    let app = app().await;
    let boss = app.manager().await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO custom_field_definitions (field_key, entity_type, label, description, is_mandatory,
                 is_active, \"order\", created_by, created_at, updated_at)
             VALUES ('erp', 'client', 'ERP number', 'The number in the ERP', 1, 1, 1, ?1, ?2, ?2)",
            params![1, now],
        )?;
        tx.execute(
            "INSERT INTO link_templates (name, url_template, icon, field_key, is_active, \"order\",
                 created_by, created_at, updated_at)
             VALUES ('Open in ERP', 'https://erp.test/{value}', 'link', 'erp', 1, 1, ?1, ?2, ?2)",
            params![1, now],
        )?;
        Ok(())
    })
    .await;
    let made = boss
        .post(
            CLIENTS,
            json!({"name": "Acme", "custom_fields": {"erp": "42"}, "email": "mail@acme.test"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let client_id = made.json["client"]["id"].as_i64().unwrap();

    let defs = boss.get("/api/v1/clients/custom-fields").await;
    assert_eq!(defs.status, 200, "{}", defs.json);
    assert_eq!(defs.json["custom_fields"][0]["field_key"], "erp");
    assert_eq!(defs.json["custom_fields"][0]["is_mandatory"], true);

    let detail = boss.get(&format!("{CLIENTS}/{client_id}")).await;
    assert_eq!(detail.json["links"][0]["url"], "https://erp.test/42");
    assert_eq!(detail.json["client"]["custom_fields"]["erp"], "42");

    let count = app
        .read(|r| twb_clients::store::count_clients_with_value(r, "erp"))
        .await;
    assert_eq!(count, 1);

    let boss_id = boss.user_id;
    let found = app
        .read(move |r| {
            let user = twb_core::User::load(r, boss_id)?.expect("manager");
            twb_clients::helpers::search_clients(r, &user, "42")
        })
        .await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Acme");
    let found = app
        .read(move |r| {
            let user = twb_core::User::load(r, boss_id)?.expect("manager");
            twb_clients::helpers::search_clients(r, &user, "acme")
        })
        .await;
    assert_eq!(found.len(), 1);

    // A mandatory custom field cannot be cleared.
    let refused = boss
        .patch(
            &format!("{CLIENTS}/{client_id}"),
            json!({"custom_fields": {}}),
        )
        .await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    assert!(
        refused.json["error"]
            .as_str()
            .unwrap()
            .contains("ERP number")
    );
    // A custom field that is not mandatory can be removed again by sending an empty map.
    app.write(|tx| {
        tx.execute(
            "UPDATE custom_field_definitions SET is_mandatory = 0 WHERE field_key = 'erp'",
            [],
        )?;
        Ok(())
    })
    .await;
    let cleared = boss
        .patch(
            &format!("{CLIENTS}/{client_id}"),
            json!({"custom_fields": {}}),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.json);
    assert_eq!(cleared.json["client"]["custom_fields"], json!({}));
    let count = app
        .read(|r| twb_clients::store::count_clients_with_value(r, "erp"))
        .await;
    assert_eq!(count, 0);
}

#[tokio::test]
async fn client_projects_and_unbilled_preview() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Acme").await;
    let active = insert_project(&app, id, "Active work", true, "active").await;
    let archived_billed = insert_project(&app, id, "Archived", true, "archived").await;
    let archived_money = insert_project(&app, id, "Archived with time", true, "archived").await;
    insert_entry(
        &app,
        boss.user_id,
        id,
        Some(archived_money),
        "2026-03-02",
        7200,
        true,
        Some(750_000),
        None,
    )
    .await;

    let projects = app
        .read(move |r| twb_clients::helpers::client_projects(r, id))
        .await;
    let ids: Vec<i64> = projects.iter().map(|p| p.id).collect();
    assert!(ids.contains(&active));
    assert!(ids.contains(&archived_money));
    assert!(!ids.contains(&archived_billed));

    let preview = app
        .read(move |r| twb_clients::store::unbilled_preview(r, id))
        .await;
    assert_eq!(preview.entry_count, 1);
    assert_eq!(preview.total_hours, Dec4::parse("2").unwrap());
    assert!(!preview.blocked_no_project);

    // A direct entry without a project blocks the invoice button.
    insert_entry(
        &app,
        boss.user_id,
        id,
        None,
        "2026-03-03",
        3600,
        true,
        None,
        None,
    )
    .await;
    let preview = app
        .read(move |r| twb_clients::store::unbilled_preview(r, id))
        .await;
    assert!(preview.blocked_no_project);

    let detail = boss.get(&format!("{CLIENTS}/{id}")).await;
    let detail_ids: Vec<i64> = detail.json["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    assert!(detail_ids.contains(&active));
    assert_eq!(detail.json["unbilled_preview"]["entry_count"], 2);
    assert_eq!(detail.json["can_invoice_unbilled_time"], true);
    assert_eq!(detail.json["client"]["total_projects"], 3);
    assert_eq!(detail.json["client"]["active_projects"], 1);
    assert_eq!(detail.json["client"]["total_hours"], json!(2));
    assert_eq!(detail.json["client"]["total_billable_hours"], json!(2));
    assert_eq!(detail.json["client"]["estimated_total_cost"], json!(150));
    assert_eq!(detail.json["client"]["is_active"], true);
}

#[tokio::test]
async fn portal_sign_in_helpers_follow_the_old_rules() {
    let app = app().await;
    let boss = app.manager().await;
    let id = make_id(&boss, "Portal Client").await;
    let enabled = boss
        .put(
            &format!("{CLIENTS}/{id}"),
            json!({"portal_enabled": true, "portal_username": "Portal-Name",
                   "portal_password": "secretpass123"}),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.json);

    let token: String = app
        .write(move |tx| twb_clients::helpers::generate_password_setup_token(tx, id))
        .await;
    assert!(
        app.read({
            let token = token.clone();
            move |r| twb_clients::helpers::verify_password_setup_token(r, id, &token)
        })
        .await
    );
    assert!(
        !app.read(move |r| twb_clients::helpers::verify_password_setup_token(r, id, "wrong"))
            .await
    );
    assert_eq!(
        app.read({
            let token = token.clone();
            move |r| twb_clients::helpers::find_by_password_token(r, &token)
        })
        .await,
        Some(id)
    );
    app.write(move |tx| twb_clients::helpers::clear_password_setup_token(tx, id))
        .await;
    assert!(
        !app.read({
            let token = token.clone();
            move |r| twb_clients::helpers::verify_password_setup_token(r, id, &token)
        })
        .await
    );
    assert_eq!(
        app.read(move |r| twb_clients::helpers::find_by_password_token(r, &token))
            .await,
        None
    );

    assert!(
        app.read(move |r| twb_clients::helpers::check_portal_password(r, id, "secretpass123"))
            .await
    );
    assert!(
        !app.read(move |r| twb_clients::helpers::check_portal_password(r, id, "wrong"))
            .await
    );
    assert_eq!(
        app.read(|r| twb_clients::helpers::find_portal_by_username(r, "portal-name"))
            .await,
        Some(id)
    );
    assert_eq!(
        app.read(|r| twb_clients::helpers::authenticate_portal(r, "PORTAL-NAME", "secretpass123"))
            .await,
        Some(id)
    );
    assert_eq!(
        app.read(|r| twb_clients::helpers::authenticate_portal(r, "portal-name", "wrong"))
            .await,
        None
    );
    boss.post(&format!("{CLIENTS}/{id}/archive"), json!({}))
        .await;
    assert_eq!(
        app.read(|r| twb_clients::helpers::authenticate_portal(r, "portal-name", "secretpass123"))
            .await,
        None
    );
    app.write(move |tx| twb_clients::helpers::set_portal_password(tx, id, None))
        .await;
    assert!(
        !app.read(move |r| twb_clients::helpers::check_portal_password(r, id, "secretpass123"))
            .await
    );
}

#[tokio::test]
async fn client_events_go_only_to_people_who_may_see_that_client() {
    let app = app().await;
    let admin = app.admin().await;
    let client = make_client(&admin, "Harbour").await;
    let id = client["id"].as_i64().unwrap();
    let text: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT audience FROM core_events WHERE name = 'client.created' ORDER BY id DESC LIMIT 1",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    let audience: Value = serde_json::from_str(&text).expect("an audience");
    assert_eq!(audience["client_id"], json!(id), "{audience}");
}

#[tokio::test]
async fn an_archived_client_from_the_old_program_is_read_filtered_and_kept() {
    let app = app().await;
    let boss = app.manager().await;
    let name = "Old Archived";
    let id = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, billable, status, created_by, created_at, updated_at, prepaid_reset_day,
                     portal_enabled, portal_issues_enabled)
                 VALUES (?1, 1, 'archived', 1, ?2, ?2, 1, 0, 1)",
                params![name, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    let got = boss.get(&format!("{CLIENTS}/{id}")).await;
    assert_eq!(got.status, 200, "{}", got.json);
    assert_eq!(got.json["client"]["status"], "archived");
    assert_eq!(got.json["client"]["is_active"], false);
    let list = boss.get(&format!("{CLIENTS}?status=archived")).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    // The bulk-status door still takes only active and inactive, as the old screen did.
    let refused = boss
        .post(
            "/api/v1/clients/bulk-status-change",
            json!({"client_ids": [id], "new_status": "archived"}),
        )
        .await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    // Activating it works like any other client.
    let active = boss
        .post(&format!("{CLIENTS}/{id}/activate"), json!({}))
        .await;
    assert_eq!(active.status, 200, "{}", active.json);
    assert_eq!(active.json["client"]["status"], "active");
}

#[tokio::test]
async fn the_client_page_lists_its_synced_email_threads_for_people_who_see_the_client() {
    let app = app().await;
    let (ann, bob) = (app.member().await, app.member().await);
    let id = insert_client(&app, "Mail Client", ann.user_id, true, None).await;
    let other = insert_client(&app, "Other Client", ann.user_id, true, None).await;
    let now = "2026-03-01T09:00:00Z".to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants, client_id, last_message_at, created_at, updated_at)
             VALUES ('gmail', 't1', 'First', 'Hello there', '[\"a@example.test\",\"b@example.test\"]', ?1, '2026-03-02T09:00:00Z', ?2, ?2)",
            params![id, now],
        )?;
        let thread_one = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO email_messages (thread_id, external_message_id, from_address, subject, body_text, sent_at, created_at)
             VALUES (?1, 'm1', 'a@example.test', 'First', 'Hello', '2026-03-02T09:00:00Z', ?2)",
            params![thread_one, now],
        )?;
        tx.execute(
            "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants, client_id, last_message_at, created_at, updated_at)
             VALUES ('outlook', 't2', 'Second', 'Later', '[\"c@example.test\"]', ?1, '2026-03-03T09:00:00Z', ?2, ?2)",
            params![id, now],
        )?;
        tx.execute(
            "INSERT INTO email_threads (provider, external_thread_id, subject, snippet, participants, client_id, last_message_at, created_at, updated_at)
             VALUES ('gmail', 't3', 'Not this one', '', '[]', ?1, '2026-03-04T09:00:00Z', ?2, ?2)",
            params![other, now],
        )?;
        Ok(())
    })
    .await;
    let reply = ann.get(&format!("{CLIENTS}/{id}/email-threads")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let threads = reply.json["email_threads"].as_array().unwrap();
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0]["external_thread_id"], "t2");
    assert_eq!(threads[0]["provider"], "outlook");
    assert_eq!(threads[0]["participants"], json!(["c@example.test"]));
    assert_eq!(threads[0]["client_id"], id);
    assert_eq!(threads[1]["external_thread_id"], "t1");
    assert_eq!(threads[1]["message_count"], 1);
    assert_eq!(threads[1]["snippet"], "Hello there");
    // Another person who may not see this client gets "not found".
    assert_eq!(
        bob.get(&format!("{CLIENTS}/{id}/email-threads"))
            .await
            .status,
        404
    );
}
