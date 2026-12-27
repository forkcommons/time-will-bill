//! fix20: project health weekly spend follows the one rate rule and the currency's decimals.

use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

#[tokio::test]
async fn weekly_spend_and_budget_consumed_follow_the_same_rate_rule() {
    let app = TestApp::new(vec![twb_projects::area(), twb_prices::area()]).await;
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
                "INSERT INTO projects (name, client_id, status, billable, hourly_rate, budget_amount, created_at, updated_at)
                 VALUES ('Web', ?1, 'active', 1, 333350, 1000000, ?2, ?2)",
                params![cid, now],
            )?;
            let pid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                   duration_seconds, billable, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, '2026-02-10', '2026-02-10T08:00:00Z', '2026-02-10T10:00:00Z',
                   7200, 1, 'work', ?4, ?4)",
                params![uid, pid, cid, now],
            )?;
            Ok(pid)
        })
        .await;
    let health = admin.get(&format!("/api/v1/projects/{pid}/health")).await;
    assert_eq!(health.status, 200, "{}", health.json);
    let h = &health.json["health"];
    assert_eq!(h["budget"]["consumed"].as_f64(), Some(66.67), "{}", h);
    assert_eq!(
        h["weekly_spend"][0]["amount"].as_f64(),
        Some(66.67),
        "{}",
        h["weekly_spend"]
    );
}
