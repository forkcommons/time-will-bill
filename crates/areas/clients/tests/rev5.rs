//! Rules from review rev5: bulk scope, export search, unbilled preview, portal case, currency.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const CLIENTS: &str = "/api/v1/clients";

async fn app() -> TestApp {
    TestApp::new(vec![twb_clients::area()]).await
}

async fn make_id(who: &Client, name: &str) -> i64 {
    let reply = who
        .post(
            CLIENTS,
            json!({"name": name, "email": "client@example.test"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["client"]["id"].as_i64().unwrap()
}

async fn grant_subcontractor(app: &TestApp, permissions: &[&'static str]) {
    let permissions: Vec<&'static str> = permissions.to_vec();
    app.write(move |tx| {
        let now = tx.now();
        for p in permissions {
            tx.execute(
                "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at)
                 SELECT r.id, p.id, ?2 FROM roles r, permissions p WHERE r.name = 'subcontractor' AND p.name = ?1",
                params![p, now],
            )?;
        }
        Ok(())
    })
    .await;
}

async fn assign(app: &TestApp, user_id: i64, client_id: i64) {
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT OR IGNORE INTO user_clients (user_id, client_id, created_at) VALUES (?1, ?2, ?3)",
            params![user_id, client_id, now],
        )?;
        Ok(())
    })
    .await;
}

/// A bulk status change must not touch a client the person may not see.
#[tokio::test]
async fn rev5_bulk_status_changes_a_client_outside_scope() {
    let app = app().await;
    let admin = app.admin().await;
    let hidden = make_id(&admin, "Hidden client").await;
    grant_subcontractor(&app, &["edit_clients"]).await;
    let sub = app.role("subcontractor").await;

    assert_eq!(sub.get(&format!("{CLIENTS}/{hidden}")).await.status, 404);
    let reply = sub
        .post(
            "/api/v1/clients/bulk-status-change",
            json!({"client_ids": [hidden], "new_status": "inactive"}),
        )
        .await;
    let after = admin.get(&format!("{CLIENTS}/{hidden}")).await;
    assert_eq!(
        after.json["client"]["status"], "active",
        "out-of-scope client was changed; bulk reply was {}",
        reply.json
    );
}

/// Bulk delete must not reveal the name of an out-of-scope client, and one out-of-scope
/// id must not roll back the delete of an in-scope client.
#[tokio::test]
async fn rev5_bulk_delete_leaks_and_aborts_on_out_of_scope_clients() {
    let app = app().await;
    let admin = app.admin().await;
    let in_scope = make_id(&admin, "Assigned").await;
    let out_project = make_id(&admin, "Secret with project").await;
    let in_scope2 = make_id(&admin, "Assigned two").await;
    let _out_empty = make_id(&admin, "Secret empty").await;
    let out_project_id = out_project;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, created_at, updated_at) VALUES ('P', ?1, 'active', ?2, ?2)",
            params![out_project_id, now],
        )?;
        Ok(())
    })
    .await;
    grant_subcontractor(&app, &["delete_clients"]).await;
    let sub = app.role("subcontractor").await;
    assign(&app, sub.user_id, in_scope).await;
    assign(&app, sub.user_id, in_scope2).await;
    assert_eq!(
        sub.get(&format!("{CLIENTS}/{out_project}")).await.status,
        404
    );

    // (a) The reply names a client he cannot see.
    let reply = sub
        .post(
            "/api/v1/clients/bulk-delete",
            json!({"client_ids": [in_scope, out_project]}),
        )
        .await;
    let errors = reply.json["errors"].to_string();
    assert!(
        !errors.contains("Secret with project"),
        "bulk delete leaked an out-of-scope client name: {}",
        reply.json
    );
}

/// One out-of-scope id must not roll back the delete of an in-scope client.
#[tokio::test]
async fn rev5_bulk_delete_aborts_batch_on_out_of_scope_id() {
    let app = app().await;
    let admin = app.admin().await;
    let in_scope = make_id(&admin, "Assigned two").await;
    let out_empty = make_id(&admin, "Secret empty").await;
    grant_subcontractor(&app, &["delete_clients"]).await;
    let sub = app.role("subcontractor").await;
    assign(&app, sub.user_id, in_scope).await;

    let reply = sub
        .post(
            "/api/v1/clients/bulk-delete",
            json!({"client_ids": [in_scope, out_empty]}),
        )
        .await;
    let still = admin.get(&format!("{CLIENTS}/{in_scope}")).await.status;
    assert_eq!(
        still, 404,
        "in-scope client was not deleted because another id was out of scope; reply {}",
        reply.json
    );
}

/// The unbilled preview on a client must not count an entry marked paid ("billed outside").
#[tokio::test]
async fn rev5_unbilled_prev5_counts_a_paid_entry() {
    let app = app().await;
    let admin = app.admin().await;
    let id = make_id(&admin, "Pay client").await;
    let user_id = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time, duration_seconds, billable, paid, created_at, updated_at)
             VALUES (?1, NULL, ?2, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, 1, 1, ?3, ?3)",
            params![user_id, id, now],
        )?;
        Ok(())
    })
    .await;
    let detail = admin.get(&format!("{CLIENTS}/{id}")).await;
    let preview = &detail.json["unbilled_preview"];
    assert_eq!(
        preview["entry_count"], 0,
        "a paid (billed outside) entry is counted as unbilled: {preview}"
    );
    assert_eq!(
        preview["blocked_no_project"], false,
        "a paid direct entry blocks the invoice button: {preview}"
    );
}

/// The CSV export must honour the search typed in the list (the list sends `q`).
#[tokio::test]
async fn rev5_csv_export_ignores_search_q() {
    let app = app().await;
    let admin = app.admin().await;
    let _acme = make_id(&admin, "Acme").await;
    let _zeta = make_id(&admin, "Zeta").await;
    let reply = admin.get("/api/v1/clients/export.csv?q=Acme").await;
    assert_eq!(reply.status, 200);
    let text = reply.text();
    assert!(
        text.contains("Acme") && !text.contains("Zeta"),
        "export.csv?q=Acme ignored the search and dumped: {text}"
    );
}

/// The portal user lookup must find a name with a non-ASCII letter in any case.
#[tokio::test]
async fn rev5_portal_username_finds_non_ascii_case() {
    let app = app().await;
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, portal_enabled, portal_username, created_at, updated_at)
             VALUES ('Cafe', 'active', 1, 'MÜLLER', ?1, ?1)",
            [now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await;
    let found = app
        .read(|r| twb_clients::helpers::find_portal_by_username(r, "müller"))
        .await;
    let found: Option<i64> = found;
    assert!(
        found.is_some(),
        "portal username MÜLLER was not found by müller (SQLite lower() knows only a to z)"
    );
}

/// The client's estimated total cost must be rounded to the decimals of the office currency.
#[tokio::test]
async fn rev5_estimated_total_cost_ignores_currency_decimals() {
    let app = app().await;
    let admin = app.admin().await;
    let id = make_id(&admin, "Yen client").await;
    let user_id = admin.user_id;
    app.write(move |tx| {
        tx.set_setting("currency", "JPY")?;
        let now = tx.now();
        tx.execute(
            "INSERT INTO projects (id, name, client_id, billable, status, created_at, updated_at)
             VALUES (10, 'P', ?1, 1, 'active', ?2, ?2)",
            params![id, now],
        )?;
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds, billable, billable_rate, created_at, updated_at)
             VALUES (?1, 10, '2026-03-02', '2026-03-02T08:00:00Z', '2026-03-02T09:00:00Z', 3600, 1, 10005500, ?2, ?2)",
            params![user_id, now],
        )?;
        Ok(())
    })
    .await;
    let detail = admin.get(&format!("{CLIENTS}/{id}")).await;
    assert_eq!(
        detail.json["client"]["estimated_total_cost"], 1001,
        "JPY has no decimals; got {}",
        detail.json["client"]["estimated_total_cost"]
    );
}

#[allow(dead_code)]
fn _unused(_v: Value) {}

/// #35: a mandatory client custom field is enforced on create and update, and long texts are cut.
#[tokio::test]
async fn rev5_mandatory_fields_and_lengths_are_enforced() {
    let app = app().await;
    let admin = app.admin().await;
    app.write(|tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO custom_field_definitions (field_key, entity_type, label, description, is_mandatory,
                 is_active, \"order\", created_by, created_at, updated_at)
             VALUES ('erp', 'client', 'ERP number', '', 1, 1, 1, 1, ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    let refused = admin.post(CLIENTS, json!({"name": "No fields"})).await;
    assert_eq!(refused.status, 400, "{}", refused.json);
    assert!(
        refused.json["fields"]["custom_fields"]
            .as_str()
            .unwrap()
            .contains("ERP number"),
        "{}",
        refused.json
    );
    let long = "x".repeat(2100);
    let made = admin
        .post(
            CLIENTS,
            json!({"name": "With fields", "description": long, "custom_fields": {"erp": " 42 "}}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["client"]["id"].as_i64().unwrap();
    assert_eq!(
        made.json["client"]["description"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        2000
    );
    let cleared = admin
        .patch(&format!("{CLIENTS}/{id}"), json!({"custom_fields": {}}))
        .await;
    assert_eq!(cleared.status, 400, "{}", cleared.json);
}
