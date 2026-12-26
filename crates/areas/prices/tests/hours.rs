//! The price and cost saved on hours, money totals and prepaid hours.

mod common;

use common::*;
use twb_core::{Dec4, Result};
use twb_prices::snapshot::{self, Reach};
use twb_prices::{costs, money, prepaid};

async fn rate(app: &twb_core::testing::TestApp, id: i64) -> Option<Dec4> {
    value(
        app,
        format!("SELECT billable_rate FROM time_entries WHERE id = {id}"),
    )
    .await
}

async fn cost(app: &twb_core::testing::TestApp, id: i64) -> Option<Dec4> {
    value(
        app,
        format!("SELECT cost_rate FROM time_entries WHERE id = {id}"),
    )
    .await
}

async fn run<T: Send + 'static>(
    app: &twb_core::testing::TestApp,
    f: impl FnOnce(&twb_core::Tx) -> Result<T> + Send + 'static,
) -> T {
    app.write(f).await
}

#[tokio::test]
async fn a_saved_price_stays_when_the_settings_change_and_is_saved_again_when_the_hour_moves() {
    let (app, ann) = world().await;
    hour(&app, 1, ann, "2026-03-02", 3600).await;
    run(&app, |tx| snapshot::pin_new(tx, 1)).await;
    assert_eq!(rate(&app, 1).await, Some(m("50")));
    sql(
        &app,
        "UPDATE clients SET default_hourly_rate = 700000".into(),
    )
    .await;
    assert_eq!(rate(&app, 1).await, Some(m("50")));
    let old = app.read(|r| snapshot::entry_key(r, 1)).await;
    sql(
        &app,
        "UPDATE tasks SET hourly_rate = 900000; UPDATE time_entries SET task_id = 1".into(),
    )
    .await;
    run(&app, move |tx| snapshot::pin_changed(tx, 1, &old)).await;
    assert_eq!(rate(&app, 1).await, Some(m("90")));
}

#[tokio::test]
async fn leaving_a_task_or_a_priced_place_drops_its_price_and_a_billed_hour_keeps_it() {
    let (app, ann) = world().await;
    sql(
        &app,
        "UPDATE clients SET default_hourly_rate = NULL; UPDATE tasks SET hourly_rate = 900000"
            .into(),
    )
    .await;
    hour(&app, 1, ann, "2026-03-02", 3600).await;
    hour(&app, 2, ann, "2026-03-02", 3600).await;
    sql(&app, "UPDATE time_entries SET task_id = 1".into()).await;
    for id in [1, 2] {
        run(&app, move |tx| snapshot::pin_new(tx, id)).await;
    }
    bill(&app, ann, 2).await;
    let old = app.read(|r| snapshot::entry_key(r, 1)).await;
    sql(&app, "UPDATE time_entries SET task_id = NULL".into()).await;
    for id in [1, 2] {
        run(&app, move |tx| snapshot::pin_changed(tx, id, &old)).await;
    }
    assert_eq!(rate(&app, 1).await, None);
    assert_eq!(rate(&app, 2).await, Some(m("90")));
}

#[tokio::test]
async fn a_new_price_from_a_day_reaches_only_unbilled_hours_from_that_day() {
    let (app, ann) = world().await;
    for (id, day) in [
        (1, "2026-03-01"),
        (2, "2026-03-02"),
        (3, "2026-03-03"),
        (4, "2026-03-03"),
    ] {
        hour(&app, id, ann, day, 5400).await;
        run(&app, move |tx| snapshot::pin_new(tx, id)).await;
    }
    bill(&app, ann, 3).await;
    sql(
        &app,
        "UPDATE time_entries SET paid = 1 WHERE id = 4; UPDATE projects SET hourly_rate = 800000"
            .into(),
    )
    .await;
    let reach = Reach {
        project_id: Some(1),
        from: Some(d("2026-03-02")),
        ..Reach::default()
    };
    let plan = run(&app, move |tx| snapshot::reprice_unbilled(tx, &reach, true)).await;
    assert_eq!((plan.checked, plan.changed, plan.skipped_billed), (3, 1, 2));
    assert_eq!((plan.old_amount, plan.new_amount), (m("75"), m("120")));
    assert_eq!(
        rate(&app, 2).await,
        Some(m("50")),
        "a practice run changes nothing"
    );
    run(&app, move |tx| {
        snapshot::reprice_unbilled(tx, &reach, false)
    })
    .await;
    let now = [
        rate(&app, 1).await,
        rate(&app, 2).await,
        rate(&app, 3).await,
        rate(&app, 4).await,
    ];
    assert_eq!(
        now,
        [Some(m("50")), Some(m("80")), Some(m("50")), Some(m("50"))]
    );
}

#[tokio::test]
async fn filling_in_missing_prices_leaves_saved_and_billed_hours_alone() {
    let (app, ann) = world().await;
    for id in 1..=3 {
        hour(&app, id, ann, "2026-03-02", 3600).await;
    }
    sql(
        &app,
        "UPDATE time_entries SET billable_rate = 10000 WHERE id = 1".into(),
    )
    .await;
    bill(&app, ann, 2).await;
    let got = run(&app, |tx| snapshot::fill_missing(tx, None, false)).await;
    assert_eq!((got.checked, got.changed, got.skipped_billed), (2, 1, 1));
    assert_eq!(rate(&app, 1).await, Some(m("1")));
    assert_eq!(rate(&app, 2).await, None);
    assert_eq!(rate(&app, 3).await, Some(m("50")));
    sql(&app, "UPDATE clients SET default_hourly_rate = NULL; UPDATE time_entries SET billable_rate = NULL".into()).await;
    let none = run(&app, |tx| snapshot::fill_missing(tx, Some(1), false)).await;
    assert_eq!((none.no_rate, none.changed), (2, 0));
}

#[tokio::test]
async fn a_cost_row_saves_its_cost_on_the_hours_of_its_days_also_billed_ones_and_deleting_it_goes_back()
 {
    let (app, ann) = world().await;
    for (id, day) in [(1, "2026-01-10"), (2, "2026-02-10"), (3, "2026-03-02")] {
        hour(&app, id, ann, day, 3600).await;
    }
    bill(&app, ann, 3).await;
    run(&app, move |tx| {
        costs::set_cost_rate(tx, ann, m("20"), None, false)
    })
    .await;
    let count = run(&app, move |tx| {
        costs::set_cost_rate(tx, ann, m("30"), Some(d("2026-02-01")), true)
    })
    .await;
    assert_eq!((count.changed_entries, count.changed_hours), (2, m("2")));
    assert_eq!(cost(&app, 2).await, Some(m("20")));
    run(&app, move |tx| {
        costs::set_cost_rate(tx, ann, m("30"), Some(d("2026-02-01")), false)
    })
    .await;
    run(&app, move |tx| {
        costs::set_cost_rate(tx, ann, m("40"), Some(d("2026-03-01")), false)
    })
    .await;
    let all = [
        cost(&app, 1).await,
        cost(&app, 2).await,
        cost(&app, 3).await,
    ];
    assert_eq!(all, [Some(m("20")), Some(m("30")), Some(m("40"))]);
    let rows = app.read(move |r| costs::rows(r, ann)).await;
    let (first, middle) = (rows[0].id, rows[1].id);
    run(&app, move |tx| {
        costs::delete_cost_rate(tx, ann, middle, false)
    })
    .await;
    assert_eq!(cost(&app, 2).await, Some(m("20")));
    assert_eq!(cost(&app, 3).await, Some(m("40")));
    run(&app, move |tx| {
        costs::delete_cost_rate(tx, ann, first, false)
    })
    .await;
    assert_eq!(cost(&app, 1).await, None);
    assert!(costs::parse_cost("-1").is_err());
    assert!(costs::parse_cost("100000000").is_err());
    assert_eq!(
        costs::parse_cost("99999999.9999").unwrap(),
        m("99999999.9999")
    );
}

#[tokio::test]
async fn money_counts_billed_hours_rounded_per_hour_and_not_the_prepaid_part() {
    let (app, ann) = world().await;
    sql(
        &app,
        "UPDATE clients SET prepaid_hours_monthly = 10000".into(),
    )
    .await;
    hour(&app, 1, ann, "2026-03-02", 5418).await; // 1.505 h -> 1.51
    hour(&app, 2, ann, "2026-03-03", 3600).await;
    run(&app, |tx| prepaid::process(tx, 1, &[1, 2], None, &[])).await;
    let rows = app
        .read(|r| money::billable_money(r, "1", &[], false))
        .await;
    let total = money::totals(&rows, |e| e.project_id).unwrap()[&Some(1)];
    assert_eq!((total.hours, total.amount), (m("1.51"), m("75.5")));
    let worked = app.read(|r| money::labor_cost(r, "1", &[])).await;
    let cost = money::totals(&worked, |e| e.user_id).unwrap()[&ann];
    assert_eq!(
        (cost.hours, cost.unknown_hours, cost.amount),
        (m("2.51"), m("2.51"), Dec4::ZERO)
    );
}

#[tokio::test]
async fn hours_on_a_fixed_fee_project_are_money_only_on_a_bill_or_for_a_budget() {
    let (app, ann) = world().await;
    hour(&app, 1, ann, "2026-03-02", 3600).await;
    sql(&app, "UPDATE projects SET is_fixed_fee = 1".into()).await;
    let count = async |budget| {
        app.read(move |r| money::billable_money(r, "1", &[], budget))
            .await
            .len()
    };
    assert_eq!((count(false).await, count(true).await), (0, 1));
    bill(&app, ann, 1).await;
    assert_eq!(count(false).await, 1);
}

#[tokio::test]
async fn prepaid_hours_draw_down_oldest_first_and_come_back_when_released() {
    let (app, ann) = world().await;
    sql(
        &app,
        "UPDATE clients SET prepaid_hours_monthly = 30000, prepaid_reset_day = 3".into(),
    )
    .await;
    hour(&app, 1, ann, "2026-03-02", 7200).await; // period of 3 February
    hour(&app, 2, ann, "2026-03-03", 7200).await;
    hour(&app, 3, ann, "2026-03-04", 7200).await;
    bill(&app, ann, 1).await;
    let preview = app.read(|r| prepaid::preview(r, 1, &[3, 2, 1], None)).await;
    let covered: Vec<_> = preview
        .iter()
        .map(|p| (p.entry_id, p.prepaid_hours))
        .collect();
    assert_eq!(covered, [(1, m("2")), (2, m("2")), (3, m("1"))]);
    assert_eq!(preview[0].allocation_month, d("2026-02-03"));

    let done = run(&app, |tx| prepaid::process(tx, 1, &[1, 2, 3], Some(1), &[])).await;
    assert_eq!(done[2].billable_hours, m("1"));
    let billable: i64 = value(&app, "SELECT sum(billable) FROM time_entries".into()).await;
    assert_eq!(billable, 1);
    assert_eq!(
        app.read(|r| prepaid::remaining_hours(r, 1, d("2026-03-03")))
            .await,
        Dec4::ZERO
    );
    // Making the draft again gives the same answer.
    let again = run(&app, |tx| prepaid::process(tx, 1, &[1, 2, 3], Some(1), &[])).await;
    assert_eq!(again, done);
    assert_eq!(
        app.read(|r| prepaid::used_elsewhere(r, 2, &[1, 2, 3]))
            .await,
        [1, 2, 3]
    );

    let summary = app
        .read(|r| prepaid::summary(r, 1, &[d("2026-03-04")]))
        .await;
    assert_eq!(
        (summary[0].consumed_hours, summary[0].remaining_hours),
        (m("3"), Dec4::ZERO)
    );
    assert_eq!(run(&app, |tx| prepaid::release(tx, 1, &[2])).await, m("2"));
    assert_eq!(
        app.read(|r| prepaid::consumed_hours(r, 1, d("2026-03-03")))
            .await,
        m("1")
    );
    assert_eq!(
        run(&app, |tx| prepaid::release_invoice(tx, 1)).await,
        m("3")
    );
    let billable: i64 = value(&app, "SELECT sum(billable) FROM time_entries".into()).await;
    assert_eq!(billable, 3);
}

#[tokio::test]
async fn without_a_plan_all_hours_are_billed_and_nothing_is_written() {
    let (app, ann) = world().await;
    hour(&app, 1, ann, "2026-03-02", 3600).await;
    let done = run(&app, |tx| prepaid::process(tx, 1, &[1], None, &[])).await;
    assert_eq!(
        (done[0].billable_hours, done[0].prepaid_hours),
        (m("1"), Dec4::ZERO)
    );
    let rows: i64 = value(
        &app,
        "SELECT count(*) FROM client_prepaid_consumptions".into(),
    )
    .await;
    assert_eq!(rows, 0);
}
