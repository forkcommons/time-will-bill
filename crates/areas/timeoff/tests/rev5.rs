//! Rules from review rev5: carry-over cap, a request across New Year, personal event audience.

use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Date, Dec4};
use twb_timeoff::rules::{self, Entitlement};

const BASE: &str = "/api/v1/time-off";

async fn fresh() -> TestApp {
    TestApp::new(vec![twb_timeoff::area(), twb_workday::area()]).await
}

async fn leave_type(admin: &Client, body: Value) -> i64 {
    let reply = admin.post(&format!("{BASE}/leave-types"), body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["leave_type"]["id"].as_i64().unwrap()
}

async fn request(who: &Client, body: Value) -> i64 {
    let reply = who.post(&format!("{BASE}/requests"), body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["time_off_request"]["id"].as_i64().unwrap()
}

async fn make_approver(app: &TestApp, person: &Client) {
    let id = person.user_id.to_string();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO timesheet_policies (approver_user_ids, created_at, updated_at) VALUES (?1, ?2, ?2)",
            params![id, tx.now()],
        )?;
        Ok(())
    })
    .await;
}

/// Carry-over must not exceed what the previous year actually earned (annual allowance caps
/// the monthly accrual).
#[tokio::test]
async fn rev5_carryover_ignores_the_accrual_cap() {
    let ent = Entitlement {
        annual_allowance_hours: Some(Dec4::parse("20").unwrap()),
        accrual_hours_per_month: Some(Dec4::parse("1").unwrap()),
        carryover_max_hours: Some(Dec4::parse("20").unwrap()),
        carryover_expiry: None,
    };
    let b = rules::balance(&ent, &[], Date::parse("2026-01-15").unwrap()).unwrap();
    assert_eq!(
        b.carried_over_hours,
        Dec4::parse("12").unwrap(),
        "2025 earned min(20, 12*1)=12, not the full annual 20; remaining was {:?}",
        b.remaining_hours
    );
}

/// Leave across New Year must charge the days of each year to that year.
#[tokio::test]
async fn rev5_request_across_new_year_is_charged_to_the_wrong_year() {
    let app = fresh().await;
    let admin = app.admin().await;
    let annual = leave_type(
        &admin,
        json!({"name": "Annual", "code": "annual", "annual_allowance_hours": "20"}),
    )
    .await;
    let id = request(
        &admin,
        json!({"leave_type_id": annual, "start_date": "2025-12-29", "end_date": "2026-01-02"}),
    )
    .await;
    let approved = admin
        .post(&format!("{BASE}/requests/{id}/approve"), json!({}))
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);

    let reply = admin
        .get(&format!("{BASE}/balances?as_of=2026-01-15"))
        .await;
    let b = reply.json["balances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["leave_type_code"] == "annual")
        .unwrap();
    assert_eq!(
        b["used_hours"], 16,
        "the two January days (16 h) should be used in 2026: {b}"
    );
    assert_eq!(b["remaining_hours"], 4, "remaining for 2026: {b}");
}

/// A time-off request belongs to one person; its event must not be broadcast to all.
#[tokio::test]
async fn rev5_time_off_request_event_is_broadcast() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    let _ = request(
        &ann,
        json!({"leave_type_id": vacation, "start_date": "2026-03-16", "end_date": "2026-03-17"}),
    )
    .await;
    let (payload, audience): (String, Option<String>) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT payload, audience FROM core_events WHERE name = 'time_off.request.created' ORDER BY id DESC LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert!(
        audience.is_some(),
        "personal request event has no audience (payload {payload})"
    );
}

/// Decision 16: as in the old program, a person who may approve also approves own leave.
#[tokio::test]
async fn rev5_approver_approves_own_request_as_in_the_old_program() {
    let app = fresh().await;
    let admin = app.admin().await;
    let mgr = app.manager().await;
    let vacation = leave_type(&admin, json!({"name": "Vacation", "code": "vacation"})).await;
    make_approver(&app, &mgr).await;
    let id = request(
        &mgr,
        json!({"leave_type_id": vacation, "start_date": "2026-03-16", "end_date": "2026-03-17"}),
    )
    .await;
    let reply = mgr
        .post(&format!("{BASE}/requests/{id}/approve"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["time_off_request"]["status"], "approved");
}

/// An admin looking at another person's balances without `as_of` uses that person's today.
#[tokio::test]
async fn rev5_balances_default_date_is_the_persons_today() {
    let app = fresh().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET timezone = 'Pacific/Kiritimati' WHERE id = ?1",
            [ann_id],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .get(&format!("{BASE}/balances?user_id={ann_id}"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    // 2026-03-04T10:00Z is already 2026-03-05 in Kiritimati (+14).
    assert_eq!(reply.json["as_of"], "2026-03-05", "{}", reply.json);
}
