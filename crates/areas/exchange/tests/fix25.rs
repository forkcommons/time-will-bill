//! fix25: payroll rounds once to the currency's decimals (MONEY.md rule 2, review rev15 #8).

mod common;

use common::*;

#[tokio::test]
async fn payroll_amount_rounds_once_after_quantity_times_price() {
    let app = app().await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let (_cid, pid) = seed_client_project(&app, uid, "Acme", "Web", None).await;
    // 5 seconds at 96.415 EUR/h: 0.0014 h * 96.415 = 0.134981, rounded once to 0.13.
    seed_entry(
        &app,
        uid,
        pid,
        None,
        None,
        "2026-02-10",
        "2026-02-10T08:00:00Z",
        "2026-02-10T08:00:05Z",
        5,
        true,
        Some(d("96.415")),
        None,
        None,
        "work",
        false,
    )
    .await;
    let csv = admin
        .get("/api/v1/exports/payroll?start_date=2026-02-10&end_date=2026-02-10&format=csv")
        .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    let text = csv.text();
    assert!(
        text.contains(",Web,0,0,0,96.415,0.13,REG,"),
        "the payroll amount rounded twice (to four decimal then to two): {text}"
    );
}
