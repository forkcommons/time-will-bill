//! fix20: the reprice preview rounds each hour's amount to the currency, like billable_money.

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn world(rate: &str, currency: Option<&str>) -> (TestApp, i64) {
    let app = TestApp::new(vec![twb_prices::area()]).await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let rate = twb_core::Dec4::parse(rate).unwrap();
    let currency = currency.map(str::to_owned);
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
                "INSERT INTO projects (name, client_id, status, billable, hourly_rate, created_at, updated_at)
                 VALUES ('Web', ?1, 'active', 1, ?2, ?3, ?3)",
                params![cid, rate, now],
            )?;
            let pid = tx.last_insert_rowid();
            if let Some(code) = currency {
                tx.execute(
                    "INSERT INTO price_currencies (project_id, currency_code) VALUES (?1, ?2)",
                    params![pid, code],
                )?;
            }
            for start in ["08", "09"] {
                let day = "2026-02-10";
                tx.execute(
                    "INSERT INTO time_entries (user_id, project_id, client_id, work_date, start_time, end_time,
                       duration_seconds, billable, notes, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 3600, 1, 'work', ?7, ?7)",
                    params![
                        uid,
                        pid,
                        cid,
                        day,
                        format!("{day}T{start}:00:00Z"),
                        format!("{day}T{start}:59:00Z"),
                        now
                    ],
                )?;
            }
            Ok(pid)
        })
        .await;
    (app, pid)
}

#[tokio::test]
async fn the_reprice_preview_rounds_each_hour_to_the_currency() {
    let (app, pid) = world("33.335", None).await;
    let admin = app.admin().await;
    let reply = admin
        .post(
            "/api/v1/prices/reprice",
            json!({"project_id": pid, "only_missing": true, "dry_run": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json["new_amount"].as_f64(),
        Some(66.68),
        "{}",
        reply.json
    );
    let billable = app
        .read(move |r| twb_prices::money::project_billable_money(r, pid, false))
        .await;
    assert_eq!(billable, twb_core::Dec4::parse("66.68").unwrap());
}

#[tokio::test]
async fn the_reprice_preview_uses_the_currency_decimals() {
    let (app, pid) = world("10.5555", Some("BHD")).await;
    let admin = app.admin().await;
    let reply = admin
        .post(
            "/api/v1/prices/reprice",
            json!({"project_id": pid, "only_missing": true, "dry_run": true}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    // 1 h x 10.5555 = 10.556 each, to the three decimals of BHD.
    assert_eq!(
        reply.json["new_amount"].as_f64(),
        Some(21.112),
        "{}",
        reply.json
    );
}
