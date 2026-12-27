//! fix23: payroll amounts follow MONEY.md rule 2: the hours quantity keeps four decimals and the
//! amount is rounded once after quantity x price (review 13 finding 5).

mod common;

use common::*;

#[tokio::test]
async fn payroll_amount_does_not_round_hours_before_multiplying() {
    let app = app().await;
    let admin = app.admin().await;
    let uid = admin.user_id;
    let (_cid, pid) = seed_client_project(&app, uid, "Acme", "Web", Some(d("3600"))).await;
    // 18 seconds at 3600 EUR/h is exactly 18.00, not 0.01 h * 3600 = 36.
    seed_entry(
        &app,
        uid,
        pid,
        None,
        None,
        "2026-02-10",
        "2026-02-10T08:00:00Z",
        "2026-02-10T08:00:18Z",
        18,
        true,
        Some(d("3600")),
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
        text.contains(",0.01,0.01,0,3600,18,REG,"),
        "the payroll amount rounded the hours to two decimals first: {text}"
    );
}
