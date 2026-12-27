//! fix25: no price key hides another area's yes/no `paid` field, with every area loaded
//! (review rev15 finding 6).

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

#[tokio::test]
async fn the_harvest_paid_price_key_no_longer_hides_the_paid_flag_of_project_entries() {
    let app = TestApp::new(twb_server::areas()).await;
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
    let keys: Vec<&'static str> = app.app.registry().price_keys();
    assert!(
        keys.contains(&"harvest_paid"),
        "the harvest money key is {keys:?}"
    );
    assert!(
        !keys.contains(&"paid"),
        "`paid` is still a price key: {keys:?}"
    );

    let with_prices = admin.get(&format!("/api/v1/projects/{pid}")).await;
    assert_eq!(with_prices.status, 200, "{}", with_prices.json);
    assert_eq!(
        with_prices.json["entries"][0]["paid"],
        json!(true),
        "{}",
        with_prices.json
    );

    // A person without see_prices still sees the yes/no paid field of time entries.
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
    let entry: &Value = &without_prices.json["entries"][0];
    assert_eq!(
        entry["paid"],
        json!(true),
        "another area's yes/no paid field was hidden: {}",
        without_prices.json
    );
    assert_eq!(entry["billable"], json!(true), "{}", without_prices.json);
}
