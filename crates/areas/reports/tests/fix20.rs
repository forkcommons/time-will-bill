//! fix20: the uninvoiced report rounds a project line once, as the old program does, and uses the
//! currency's decimals.

use twb_core::rusqlite::params;
use twb_core::testing::TestApp;

async fn app_with(rate: &str) -> (TestApp, i64) {
    let app = TestApp::new(vec![twb_reports::area()]).await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let rate = twb_core::Dec4::parse(rate).unwrap();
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
async fn the_uninvoiced_report_rounds_once_per_project_line_like_the_old_program() {
    let (app, _) = app_with("33.335").await;
    let admin = app.admin().await;
    let report = admin
        .get("/api/v1/reports/uninvoiced?start_date=2026-02-01&end_date=2026-02-28")
        .await;
    assert_eq!(report.status, 200, "{}", report.json);
    assert_eq!(
        report.json["total_amount"].as_f64(),
        Some(66.67),
        "{}",
        report.json
    );
    assert_eq!(
        report.json["projects"][0]["amount"].as_f64(),
        Some(66.67),
        "{}",
        report.json
    );
    assert_eq!(
        report.json["projects"][0]["hourly_rate"].as_f64(),
        Some(33.335),
        "{}",
        report.json
    );
}
