use twb_core::testing::TestApp;
use twb_core::{Date, Dec4};
use twb_prices::{Price, PriceQuery, cost_for, default_currency_for_client, entry_rate, price_for};

const NOW: &str = "2026-03-04T10:00:00Z";

fn d(text: &str) -> Date {
    text.parse().unwrap()
}

fn m(text: &str) -> Dec4 {
    Dec4::parse(text).unwrap()
}

async fn sql(app: &TestApp, statement: String) {
    app.write(move |tx| {
        tx.execute_batch(&statement)?;
        Ok(())
    })
    .await;
}

/// A person, a client at 50, its project 1 without a price, and task 1 of that project.
async fn world() -> (TestApp, i64) {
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

fn query(user_id: i64, day: &str) -> PriceQuery {
    PriceQuery {
        user_id,
        project_id: Some(1),
        client_id: None,
        task_id: Some(1),
        work_date: d(day),
    }
}

async fn price(app: &TestApp, q: PriceQuery) -> Price {
    app.read(move |r| price_for(r, &q)).await
}

async fn is(app: &TestApp, user: i64, day: &str, rate: &str, source: &str) {
    let p = price(app, query(user, day)).await;
    assert_eq!((p.rate, p.source), (Some(m(rate)), source), "{day}");
}

fn dated(table: &str, keys: &str, values: String, rate: i64, from: &str, to: &str) -> String {
    format!(
        "INSERT INTO {table} ({keys}, hourly_rate, effective_from, effective_to, created_at, updated_at)
         VALUES ({values}, {rate}, {from}, {to}, '{NOW}', '{NOW}');"
    )
}

#[tokio::test]
async fn each_rule_wins_over_the_ones_below_it() {
    let (app, ann) = world().await;
    let q = query(ann, "2026-03-04");
    // The old chain: client, then project, project line, task, person line.
    is(&app, ann, "2026-03-04", "50", "client").await;
    sql(
        &app,
        dated(
            "person_rates",
            "user_id",
            ann.to_string(),
            990000,
            "NULL",
            "NULL",
        ),
    )
    .await;
    is(&app, ann, "2026-03-04", "50", "client").await;
    sql(
        &app,
        dated(
            "client_rates",
            "client_id, user_id",
            "1, NULL".into(),
            550000,
            "NULL",
            "NULL",
        ),
    )
    .await;
    is(&app, ann, "2026-03-04", "55", "client_list").await;
    sql(
        &app,
        dated(
            "client_rates",
            "client_id, user_id",
            format!("1, {ann}"),
            560000,
            "NULL",
            "NULL",
        ),
    )
    .await;
    is(&app, ann, "2026-03-04", "56", "client_list").await;
    sql(&app, "UPDATE projects SET hourly_rate = 600000".into()).await;
    is(&app, ann, "2026-03-04", "60", "project").await;
    sql(
        &app,
        dated(
            "rate_overrides",
            "project_id, user_id",
            "1, NULL".into(),
            700000,
            "NULL",
            "NULL",
        ),
    )
    .await;
    is(&app, ann, "2026-03-04", "70", "project_override").await;
    sql(&app, "UPDATE tasks SET hourly_rate = 800000".into()).await;
    is(&app, ann, "2026-03-04", "80", "task").await;
    sql(
        &app,
        dated(
            "rate_overrides",
            "project_id, user_id",
            format!("1, {ann}"),
            900000,
            "NULL",
            "NULL",
        ),
    )
    .await;
    is(&app, ann, "2026-03-04", "90", "user_override").await;
    assert_eq!(price(&app, q).await.currency, "EUR");
}

#[tokio::test]
async fn a_person_price_for_all_projects_is_the_last_answer_and_none_is_not_zero() {
    let (app, ann) = world().await;
    sql(&app, "UPDATE clients SET default_hourly_rate = 0".into()).await;
    let p = price(&app, query(ann, "2026-03-04")).await;
    assert_eq!((p.rate, p.source), (None, "none"));
    sql(
        &app,
        dated(
            "person_rates",
            "user_id",
            ann.to_string(),
            990000,
            "'2026-03-01'",
            "NULL",
        ),
    )
    .await;
    is(&app, ann, "2026-03-04", "99", "person").await;
    assert_eq!(price(&app, query(ann, "2026-02-28")).await.rate, None);
}

#[tokio::test]
async fn a_dated_line_holds_from_its_first_to_its_last_day_and_the_latest_start_wins() {
    let (app, ann) = world().await;
    let line = |rate, from, to| {
        dated(
            "rate_overrides",
            "project_id, user_id",
            "1, NULL".into(),
            rate,
            from,
            to,
        )
    };
    sql(&app, line(700000, "NULL", "NULL")).await;
    sql(&app, line(710000, "'2026-03-01'", "'2026-03-31'")).await;
    is(&app, ann, "2026-02-28", "70", "project_override").await;
    is(&app, ann, "2026-03-01", "71", "project_override").await;
    is(&app, ann, "2026-03-31", "71", "project_override").await;
    is(&app, ann, "2026-04-01", "70", "project_override").await;
}

#[tokio::test]
async fn zero_is_a_price_on_a_line_and_a_task_but_not_on_a_project() {
    let (app, ann) = world().await;
    sql(&app, "UPDATE projects SET hourly_rate = 0".into()).await;
    is(&app, ann, "2026-03-04", "50", "client").await;
    sql(&app, "UPDATE tasks SET hourly_rate = 0".into()).await;
    is(&app, ann, "2026-03-04", "0", "task").await;
    sql(
        &app,
        dated(
            "rate_overrides",
            "project_id, user_id",
            format!("1, {ann}"),
            0,
            "NULL",
            "NULL",
        ),
    )
    .await;
    is(&app, ann, "2026-03-04", "0", "user_override").await;
}

#[tokio::test]
async fn a_task_of_another_project_has_no_say_and_an_hour_without_a_project_takes_the_client() {
    let (app, ann) = world().await;
    sql(
        &app,
        format!(
            "UPDATE tasks SET hourly_rate = 800000;
             INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, hourly_rate, budget_threshold_percent, created_at, updated_at)
               VALUES (2, 'Other', 1, 1, 0, 'active', 610000, 80, '{NOW}', '{NOW}');"
        ),
    )
    .await;
    let mut q = query(ann, "2026-03-04");
    q.project_id = Some(2);
    assert_eq!(price(&app, q).await.source, "project");
    q.project_id = None;
    q.client_id = Some(1);
    let p = price(&app, q).await;
    assert_eq!((p.rate, p.source), (Some(m("50")), "client"));
}

#[tokio::test]
async fn the_currency_is_the_projects_then_the_clients_then_the_offices() {
    let (app, ann) = world().await;
    let currency = async || price(&app, query(ann, "2026-03-04")).await.currency;
    assert_eq!(currency().await, "EUR");
    sql(
        &app,
        r#"UPDATE clients SET custom_fields = '{"currency":"chf"}'"#.into(),
    )
    .await;
    assert_eq!(currency().await, "CHF");
    sql(
        &app,
        "INSERT INTO price_currencies (client_id, currency_code) VALUES (1, 'GBP')".into(),
    )
    .await;
    assert_eq!(currency().await, "GBP");
    sql(
        &app,
        "INSERT INTO price_currencies (project_id, currency_code) VALUES (1, 'USD')".into(),
    )
    .await;
    assert_eq!(currency().await, "USD");
    let new_bill = app.read(|r| default_currency_for_client(r, Some(1))).await;
    assert_eq!(new_bill, "GBP");
}

#[tokio::test]
async fn a_saved_price_counts_and_keeps_its_decimals() {
    let (app, ann) = world().await;
    let q = query(ann, "2026-03-04");
    let got = app
        .read(move |r| entry_rate(r, Some(m("12.345")), &q))
        .await;
    assert_eq!(got, Some(m("12.345")));
    let live = app.read(move |r| entry_rate(r, None, &q)).await;
    assert_eq!(live, Some(m("50")));
}

#[tokio::test]
async fn a_cost_is_the_latest_row_that_began_else_the_undated_row_else_unknown() {
    let (app, ann) = world().await;
    let cost = async |day: &'static str| app.read(move |r| cost_for(r, ann, d(day))).await;
    assert_eq!(cost("2026-03-04").await, None);
    let row = |rate: i64, from: &str| {
        format!(
            "INSERT INTO user_cost_rates (user_id, cost_rate, start_date, created_at, updated_at)
             VALUES ({ann}, {rate}, {from}, '{NOW}', '{NOW}')"
        )
    };
    sql(&app, row(300000, "'2026-03-01'")).await;
    assert_eq!(cost("2026-02-28").await, None);
    sql(&app, row(200000, "NULL")).await;
    sql(&app, row(350000, "'2026-04-01'")).await;
    assert_eq!(cost("2026-02-28").await, Some(m("20")));
    assert_eq!(cost("2026-03-01").await, Some(m("30")));
    assert_eq!(cost("2026-04-02").await, Some(m("35")));
}

#[tokio::test]
async fn each_hour_is_rounded_once_after_hours_times_price() {
    let (app, ann) = world().await;
    for start in ["09", "10"] {
        sql(
            &app,
            format!(
                "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time,
                   duration_seconds, billable, billable_rate, created_at, updated_at)
                 VALUES ({ann}, 1, '2026-03-04', '2026-03-04T{start}:00:00Z',
                   '2026-03-04T{start}:59:00Z', 3600, 1, 333350, '{NOW}', '{NOW}')"
            ),
        )
        .await;
    }
    // 33.335 twice: each hour is 33.34, not 66.67 in one sum. A bill that groups hours by rate
    // follows the old program and rounds the grouped line once (bills::math::group_hours).
    let total = app
        .read(|r| twb_prices::money::project_billable_money(r, 1, false))
        .await;
    assert_eq!(total, m("66.68"));
}
