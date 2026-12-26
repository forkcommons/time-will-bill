#![allow(dead_code)]
use twb_core::testing::TestApp;
use twb_core::{Date, Dec4};

pub const NOW: &str = "2026-03-04T10:00:00Z";

pub fn d(text: &str) -> Date {
    text.parse().unwrap()
}

pub fn m(text: &str) -> Dec4 {
    Dec4::parse(text).unwrap()
}

pub async fn sql(app: &TestApp, statement: String) {
    app.write(move |tx| {
        tx.execute_batch(&statement)?;
        Ok(())
    })
    .await;
}

pub async fn value<T>(app: &TestApp, query: String) -> T
where
    T: twb_core::rusqlite::types::FromSql + Send + 'static,
{
    app.read(move |r| Ok(r.query_row(&query, [], |x| x.get(0))?))
        .await
}

/// A person, client 1 at 50 and its project 1 without a price.
pub async fn world() -> (TestApp, i64) {
    let app = TestApp::new(vec![twb_prices::area()]).await;
    let ann = app.member().await.user_id;
    sql(
        &app,
        format!(
            "INSERT INTO clients (id, name, default_hourly_rate, status, billable, portal_enabled, portal_issues_enabled, prepaid_reset_day, created_at, updated_at)
               VALUES (1, 'Acme', 500000, 'active', 1, 0, 0, 1, '{NOW}', '{NOW}');
             INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, budget_threshold_percent, created_at, updated_at)
               VALUES (1, 'Site', 1, 1, 0, 'active', 80, '{NOW}', '{NOW}');
             INSERT INTO tasks (id, project_id, name, status, priority, created_by, created_at, updated_at)
               VALUES (1, 1, 'Draw', 'todo', 'medium', {ann}, '{NOW}', '{NOW}');"
        ),
    )
    .await;
    (app, ann)
}

/// A finished hour entry on project 1, as the time area will store it.
pub async fn hour(app: &TestApp, id: i64, user: i64, date: &str, seconds: i64) {
    sql(
        app,
        format!(
            "INSERT INTO time_entries (id, user_id, project_id, work_date, start_time, end_time, duration_seconds, billable, created_at, updated_at)
             VALUES ({id}, {user}, 1, '{date}', '{date}T08:00:00Z', '{date}T09:00:00Z', {seconds}, 1, '{NOW}', '{NOW}')"
        ),
    )
    .await;
}

/// A draft bill 1 with the given hour on a line.
pub async fn bill(app: &TestApp, user: i64, entry: i64) {
    sql(
        app,
        format!(
            "INSERT OR IGNORE INTO invoices (id, invoice_number, client_name, client_id, issue_date, due_date, status, subtotal, tax_amount, total_amount, currency_code, amount_paid, created_by, created_at, updated_at)
               VALUES (1, 'INV-1', 'Acme', 1, '2026-03-01', '2026-03-31', 'draft', 0, 0, 0, 'EUR', 0, {user}, '{NOW}', '{NOW}');
             INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at) VALUES ({entry}, 1, 10000, '{NOW}');"
        ),
    )
    .await;
}
