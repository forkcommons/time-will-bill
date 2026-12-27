//! Rules from review rev5: hidden rows on delete and bulk doors, bulk status metadata and events.

use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/expenses";

async fn app() -> TestApp {
    TestApp::new(vec![twb_expenses::area()]).await
}

async fn new_expense(who: &Client, title: &str) -> i64 {
    let reply = who
        .post(
            BASE,
            json!({"title": title, "category": "travel", "amount": "42.50", "expense_date": "2026-03-02"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["expense"]["id"].as_i64().unwrap()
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

/// An admin without `see_prices` cannot open another person's expense; deleting it must not work either.
#[tokio::test]
async fn rev5_limited_admin_soft_deletes_hidden_expense() {
    let app = app().await;
    let ann = app.member().await;
    let admin = limited_admin(&app).await;
    let id = new_expense(&ann, "Hotel").await;
    let path = format!("{BASE}/{id}");
    assert_eq!(admin.get(&path).await.status, 404);
    let deleted = admin.delete(&path).await;
    let after = app
        .read(move |r| twb_expenses::store::get(r, id))
        .await;
    assert_eq!(
        deleted.status, 404,
        "hidden expense was changed by delete (status {}, now {:?})",
        deleted.status, after.status
    );
}

/// The same for bulk-status on another person's hidden expense.
#[tokio::test]
async fn rev5_limited_admin_bulk_status_hidden_expense() {
    let app = app().await;
    let ann = app.member().await;
    let admin = limited_admin(&app).await;
    let id = new_expense(&ann, "Taxi").await;
    let reply = admin
        .post(
            &format!("{BASE}/bulk-status"),
            json!({"expense_ids": [id], "status": "reimbursed"}),
        )
        .await;
    let after = app
        .read(move |r| twb_expenses::store::get(r, id))
        .await;
    assert_ne!(
        after.status,
        twb_expenses::rules::Status::Reimbursed,
        "hidden expense was set to {:?} (reply {})",
        after.status,
        reply.json
    );
}

/// Bulk-status to reimbursed follows the single reimburse door: approved rows only, with the
/// reimbursed flag and day set and the declared event. A member cannot reimburse.
#[tokio::test]
async fn rev5_bulk_status_reimbursed_skips_metadata_and_event() {
    let app = app().await;
    let ann = app.member().await;
    let admin = app.admin().await;
    let id = new_expense(&ann, "Taxi").await;
    // A pending expense cannot be reimbursed through bulk-status either.
    let refused = ann
        .post(
            &format!("{BASE}/bulk-status"),
            json!({"expense_ids": [id], "status": "reimbursed"}),
        )
        .await;
    assert_eq!(refused.status, 200, "{}", refused.json);
    assert_eq!(refused.json["updated_count"], 0, "{}", refused.json);
    let approved = admin
        .post(&format!("{BASE}/{id}/approve"), json!({}))
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    let reply = admin
        .post(
            &format!("{BASE}/bulk-status"),
            json!({"expense_ids": [id], "status": "reimbursed"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated_count"], 1, "{}", reply.json);
    let after = app
        .read(move |r| twb_expenses::store::get(r, id))
        .await;
    let events: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    let announced = events.iter().any(|n| n == "expense.reimbursed");
    assert!(
        after.reimbursed && after.reimbursed_at.is_some() && after.approved_by.is_some(),
        "reimbursed=true:{}, reimbursed_at:{:?}, approved_by:{:?} for status {:?} (bulk reply {}; events {:?})",
        after.reimbursed,
        after.reimbursed_at,
        after.approved_by,
        after.status,
        reply.json,
        events
    );
    assert!(announced, "no expense.reimbursed event; events: {events:?}");
}

/// Bulk delete must not name another person's expense title.
#[tokio::test]
async fn rev5_bulk_delete_leaks_other_users_title() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let id = new_expense(&ann, "Taxi to secret client").await;
    let reply = bob
        .post(&format!("{BASE}/bulk-delete"), json!({"expense_ids": [id]}))
        .await;
    let text = reply.json.to_string();
    assert!(
        !text.contains("Taxi to secret client"),
        "bulk delete reply leaked another person's expense title: {text}"
    );
}

#[allow(dead_code)]
fn _unused(_v: Value) {}

/// Search and totals must ignore case in every language, the same as the list.
#[tokio::test]
async fn rev5_search_ignores_non_ascii_case_in_total() {
    let app = app().await;
    let ann = app.member().await;
    let admin = app.admin().await;
    let made = ann
        .post(
            BASE,
            json!({"title": "Café", "category": "travel", "amount": "42.50", "expense_date": "2026-03-02"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let listed = ann.get(&format!("{BASE}?q=CAFÉ")).await;
    assert_eq!(listed.status, 200, "{}", listed.json);
    assert_eq!(listed.json["items"].as_array().unwrap().len(), 1, "{}", listed.json);
    assert_eq!(listed.json["total_amount"], json!(42.5), "{}", listed.json);

    let cat = admin
        .post("/api/v1/expense-categories", json!({"name": "Büro"}))
        .await;
    assert_eq!(cat.status, 201, "{}", cat.json);
    let found = app
        .read(|r| twb_expenses::categories::find_by_key(r, "BÜRO"))
        .await;
    assert!(found.is_some(), "category key lookup ignored a non-ASCII letter in another case");
}
