//! Rules from review rev5: bulk scope and metadata, owner status, GPS expense once, meal counts.

use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const MILEAGE: &str = "/api/v1/mileage";
const PER_DIEM: &str = "/api/v1/per-diems";
const RATES: &str = "/api/v1/per-diem-rates";

async fn app() -> TestApp {
    TestApp::new(vec![twb_mileage::area(), twb_expenses::area()]).await
}

fn mileage_body() -> Value {
    json!({
        "trip_date": "2026-03-02",
        "purpose": "Site visit",
        "start_location": "Office",
        "end_location": "Site",
        "distance_km": "10.5",
        "rate_per_km": "0.30"
    })
}

async fn create_mileage(who: &Client, body: Value) -> i64 {
    let reply = who.post(MILEAGE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["mileage"]["id"].as_i64().unwrap()
}

async fn limited_admin(app: &TestApp) -> Client {
    let (id, token) = app
        .write(|tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO users (username, email, role, created_at)
                 VALUES ('editedadmin', 'edited@example.test', 'admin', ?1)",
                [now],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT OR IGNORE INTO roles (name, created_at, updated_at) VALUES ('limitedadmin', ?1, ?1)",
                [now],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO role_permissions (role_id, permission_id, created_at)
                 SELECT r.id, p.id, ?1 FROM roles r, permissions p
                 WHERE r.name = 'limitedadmin' AND p.name = 'view_own_projects'",
                [now],
            )?;
            tx.execute(
                "INSERT INTO user_roles (user_id, role_id, assigned_at)
                 SELECT ?1, id, ?2 FROM roles WHERE name = 'limitedadmin'",
                (id, now),
            )?;
            let token = twb_core::auth::create_session(tx, id, true)?;
            Ok((id, token))
        })
        .await;
    let mut client = app
        .anonymous()
        .with_header(
            "cookie",
            format!("{}={token}", twb_core::auth::SESSION_COOKIE),
        )
        .with_header("x-twb", "1");
    client.user_id = id;
    client
}

/// An admin without `see_prices` cannot open another person's mileage; bulk delete must not remove it.
#[tokio::test]
async fn rev5_limited_admin_bulk_deletes_hidden_mileage() {
    let app = app().await;
    let ann = app.member().await;
    let boss = app.admin().await;
    let admin = limited_admin(&app).await;
    let id = create_mileage(&ann, mileage_body()).await;
    let approved = boss
        .post(&format!("{MILEAGE}/{id}/approve"), json!({}))
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    assert_eq!(admin.get(&format!("{MILEAGE}/{id}")).await.status, 404);
    let reply = admin
        .post(
            &format!("{MILEAGE}/bulk-delete"),
            json!({"mileage_ids": [id]}),
        )
        .await;
    assert_eq!(
        ann.get(&format!("{MILEAGE}/{id}")).await.status,
        200,
        "hidden mileage was deleted (bulk reply {})",
        reply.json
    );
}

/// The owner must not set the approval/reimbursement status through PUT.
#[tokio::test]
async fn rev5_owner_sets_own_mileage_status_by_put() {
    let app = app().await;
    let ann = app.member().await;
    let id = create_mileage(&ann, mileage_body()).await;
    let reply = ann
        .put(&format!("{MILEAGE}/{id}"), json!({"status": "reimbursed"}))
        .await;
    let got = ann.get(&format!("{MILEAGE}/{id}")).await;
    assert_eq!(
        got.json["mileage"]["status"], "pending",
        "member set own status via PUT (reply {}): {}",
        reply.status, got.json["mileage"]["status"]
    );
}

/// Making an expense from a GPS track twice must not create two billable expenses.
#[tokio::test]
async fn rev5_gps_track_makes_two_expenses() {
    let app = app().await;
    let ann = app.manager().await;
    let start = ann
        .post(
            &format!("{MILEAGE}/gps/start"),
            json!({"latitude": 50.0, "longitude": 4.0, "location": "A"}),
        )
        .await;
    let track_id = start.json["track_id"].as_i64().unwrap();
    ann.post(
        &format!("{MILEAGE}/gps/{track_id}/point"),
        json!({"latitude": 50.01, "longitude": 4.0}),
    )
    .await;
    ann.post(
        &format!("{MILEAGE}/gps/{track_id}/stop"),
        json!({"latitude": 50.02, "longitude": 4.0, "location": "B"}),
    )
    .await;
    let first = ann
        .post(&format!("{MILEAGE}/gps/{track_id}/expense"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    let second = ann
        .post(&format!("{MILEAGE}/gps/{track_id}/expense"), json!({}))
        .await;
    let count: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM expenses WHERE title LIKE 'Mileage:%'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(
        count, 1,
        "two expenses were made from one track (second reply {} {})",
        second.status, second.json
    );
}

/// Negative meal counts must not add money to a per diem claim.
#[tokio::test]
async fn rev5_negative_meal_count_inflates_per_diem() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    let rate = admin
        .post(
            RATES,
            json!({
                "country": "BE", "city": "Brussels", "full_day_rate": "50", "half_day_rate": "25",
                "breakfast_rate": "5.5", "lunch_rate": "10", "dinner_rate": "30",
                "currency_code": "EUR", "effective_from": "2026-01-01"
            }),
        )
        .await;
    assert_eq!(rate.status, 201, "{}", rate.json);
    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Trip", "start_date": "2026-06-01", "end_date": "2026-06-01",
                "country": "BE", "city": "Brussels", "full_days": 1, "half_days": 0,
                "breakfast_provided": -2, "breakfast_deduction": "10",
                "full_day_rate": "50", "half_day_rate": "25"
            }),
        )
        .await;
    if reply.status == 201 {
        let amount = &reply.json["per_diem"]["calculated_amount"];
        assert!(
            amount.as_f64().unwrap_or(0.0) <= 50.0,
            "negative meal count added money: calculated_amount = {amount} (reply {})",
            reply.json["per_diem"]
        );
    } else {
        assert_eq!(
            reply.status, 400,
            "expected 400 or amount <= 50, got {}",
            reply.json
        );
        assert!(
            reply.json["fields"]["breakfast_provided"].is_string(),
            "{}",
            reply.json
        );
    }
}

/// Decision 39: changing or deleting a claim changes or deletes its linked expense while it is
/// not billed; when the expense is on a bill, the change is refused with a clear text.
#[tokio::test]
async fn rev5_claim_changes_keep_the_linked_expense_in_step() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    let made = ann
        .post(
            MILEAGE,
            json!({
                "trip_date": "2026-03-02", "purpose": "Site visit", "start_location": "Office",
                "end_location": "Site", "distance_km": "10", "rate_per_km": "0.30",
                "create_expense": true
            }),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["mileage"]["id"].as_i64().unwrap();
    let expense_id = made.json["mileage"]["expense_id"].as_i64().unwrap();
    let reply = ann
        .put(&format!("{MILEAGE}/{id}"), json!({"distance_km": "20"}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let amount: f64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT amount FROM expenses WHERE id = ?1",
                [expense_id],
                |x| x.get(0),
            )?)
        })
        .await;
    let amount = amount / 10_000.0;
    assert!(
        (amount - 6.0).abs() < 0.001,
        "linked expense amount was {amount}"
    );

    // Put the expense on a bill: changing or deleting the claim is refused with a clear text.
    let owner = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, created_at, updated_at) VALUES ('C', 'active', ?1, ?1)",
            [now],
        )?;
        let client = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-1', 'C', ?1, '2026-03-04', '2026-04-04', 'sent', ?2, ?3, ?3)",
            (client, owner, now),
        )?;
        let invoice = tx.last_insert_rowid();
        tx.execute(
            "UPDATE expenses SET invoice_id = ?1, invoiced = 1 WHERE id = ?2",
            (invoice, expense_id),
        )?;
        Ok(())
    })
    .await;
    let changed = ann
        .put(&format!("{MILEAGE}/{id}"), json!({"purpose": "Changed"}))
        .await;
    assert_eq!(changed.status, 409, "{}", changed.json);
    assert!(
        changed.json["error"].as_str().unwrap().contains("bill"),
        "{}",
        changed.json
    );
    let deleted = ann.post(&format!("{MILEAGE}/{id}/delete"), json!({})).await;
    assert_eq!(deleted.status, 409, "{}", deleted.json);
    assert_eq!(ann.get(&format!("{MILEAGE}/{id}")).await.status, 200);

    // Per diem: an edit updates the linked expense amount too.
    let _rate = admin
        .post(
            RATES,
            json!({
                "country": "BE", "city": "Brussels", "full_day_rate": "50", "half_day_rate": "25",
                "effective_from": "2026-01-01", "currency_code": "EUR"
            }),
        )
        .await;
    let claim = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Trip", "start_date": "2026-06-01", "end_date": "2026-06-01",
                "country": "BE", "city": "Brussels", "full_days": 1, "half_days": 0,
                "create_expense": true
            }),
        )
        .await;
    assert_eq!(claim.status, 201, "{}", claim.json);
    let claim_id = claim.json["per_diem"]["id"].as_i64().unwrap();
    let claim_expense = claim.json["per_diem"]["expense_id"].as_i64().unwrap();
    let reply = ann
        .put(&format!("{PER_DIEM}/{claim_id}"), json!({"full_days": 2}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let amount: f64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT amount FROM expenses WHERE id = ?1",
                [claim_expense],
                |x| x.get(0),
            )?)
        })
        .await;
    let amount = amount / 10_000.0;
    assert!(
        (amount - 100.0).abs() < 0.001,
        "linked per diem expense amount was {amount}"
    );
}
