//! fix23: the portal money key must not hide another area's yes/no field called `paid`.
//! Old test from review 13: `the_portals_paid_price_key_hides_the_boolean_paid_flag_of_project_entries`.

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_bills::area(),
        twb_stock::area(),
        twb_payments::area(),
        twb_projects::area(),
        twb_budgets::area(),
        twb_issues::area(),
        twb_quotes::area(),
        twb_onlinepay::area(),
        twb_portal::area(),
    ])
    .await
}

#[tokio::test]
async fn another_areas_yes_no_field_called_paid_stays_a_boolean_for_a_person_without_see_prices() {
    let app = app().await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let pid = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO clients (name, status, created_at, updated_at)
                 VALUES ('Acme', 'active', ?1, ?1)",
                params![now],
            )?;
            let cid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, status, billable, created_at, updated_at)
                 VALUES ('Web', ?1, 'active', 1, ?2, ?2)",
                params![cid, now],
            )?;
            let pid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                   duration_seconds, billable, paid, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-02-10', '2026-02-10T08:00:00Z', '2026-02-10T10:00:00Z',
                   7200, 1, 1, 'work', ?4, ?4)",
                params![uid, pid, cid, now],
            )?;
            Ok(pid)
        })
        .await;
    let with_prices = admin.get(&format!("/api/v1/projects/{pid}")).await;
    assert_eq!(with_prices.status, 200, "{}", with_prices.json);
    let entry = &with_prices.json["entries"][0];
    assert_eq!(entry["paid"], json!(true), "{}", with_prices.json);
    assert_eq!(entry["billable"], json!(true), "{}", with_prices.json);

    app.write(|tx| {
        tx.execute(
            "DELETE FROM role_permissions
             WHERE role_id = (SELECT id FROM roles WHERE name = 'admin')
               AND permission_id = (SELECT id FROM permissions WHERE name = 'see_prices')",
            [],
        )?;
        Ok(())
    })
    .await;
    let without_prices = admin.get(&format!("/api/v1/projects/{pid}")).await;
    assert_eq!(without_prices.status, 200, "{}", without_prices.json);
    let entry = &without_prices.json["entries"][0];
    assert_eq!(
        entry["paid"],
        json!(true),
        "an unrelated yes/no field called paid must stay true: {}",
        without_prices.json
    );
    assert_eq!(entry["billable"], json!(true), "{}", without_prices.json);
}
