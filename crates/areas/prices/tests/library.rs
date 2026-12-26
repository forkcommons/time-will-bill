//! What other areas call: fees, goods, costs on bills.

mod common;

use std::collections::BTreeMap;

use common::*;
use twb_core::{Dec4, Result, Tx};
use twb_prices::costlines::{self, Layout, LineState};
use twb_prices::fees::{self, FeeInput};
use twb_prices::goods::{self, GoodInput, Place};
use twb_prices::lines::{self, LineInput, List};
use twb_prices::projectcosts::{self, CostInput};
use twb_prices::{fx, money};

async fn run<T: Send + 'static>(
    app: &twb_core::testing::TestApp,
    f: impl FnOnce(&Tx) -> Result<T> + Send + 'static,
) -> T {
    app.write(f).await
}

fn fee(amount: &str, day: &str) -> FeeInput {
    FeeInput {
        name: " Retainer ".into(),
        fee_date: day.into(),
        amount: amount.into(),
    }
}

fn cost_of(description: &str, day: &str, amount: &str) -> CostInput {
    CostInput {
        description: Some(description.into()),
        category: Some("travel".into()),
        amount: Some(serde_json::json!(amount)),
        cost_date: Some(day.into()),
        ..CostInput::default()
    }
}

async fn draft(app: &twb_core::testing::TestApp, user: i64) {
    hour(app, 99, user, "2026-03-02", 3600).await;
    bill(app, user, 99).await;
    sql(
        app,
        format!(
            "INSERT INTO invoice_items (id, invoice_id, description, quantity, unit_price, total_amount, position, created_at)
             VALUES (7, 1, 'a', 10000, 0, 0, 0, '{NOW}'), (8, 1, 'b', 10000, 0, 0, 1, '{NOW}')"
        ),
    )
    .await;
}

#[tokio::test]
async fn monthly_fees_keep_the_day_and_take_the_last_day_of_a_short_month() {
    let (app, ann) = world().await;
    let made = run(&app, move |tx| {
        fees::create_monthly(tx, 1, &fee("100.005", "2026-01-31"), 3, Some(ann))
    })
    .await;
    let days: Vec<String> = made.iter().map(|f| f.fee_date.to_string()).collect();
    assert_eq!(days, ["2026-01-31", "2026-02-28", "2026-03-31"]);
    assert_eq!(
        (made[0].name.as_str(), made[0].amount),
        ("Retainer", m("100.01"))
    );
    for months in [0, 61] {
        let got = app
            .db_write_err(move |tx| {
                fees::create_monthly(tx, 1, &fee("1", "2026-01-01"), months, None)
            })
            .await;
        assert_eq!(got, "invalid_months");
    }
}

trait Refused {
    async fn db_write_err<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Tx) -> Result<T> + Send + 'static,
    ) -> &'static str;
}

impl Refused for twb_core::testing::TestApp {
    /// The code of the refusal.
    async fn db_write_err<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Tx) -> Result<T> + Send + 'static,
    ) -> &'static str {
        self.write(move |tx| Ok(f(tx).err().map_or("", |e| e.code)))
            .await
    }
}

#[tokio::test]
async fn a_billed_fee_cannot_change_and_keeps_its_project_fixed() {
    let (app, ann) = world().await;
    draft(&app, ann).await;
    sql(&app, "UPDATE projects SET is_fixed_fee = 1".into()).await;
    let id = run(&app, |tx| {
        fees::create(tx, 1, &fee("500", "2026-03-01"), None)
    })
    .await
    .id;
    let free = run(&app, |tx| {
        fees::create(tx, 1, &fee("0", "2026-04-01"), None)
    })
    .await
    .id;
    let changed = run(&app, move |tx| {
        fees::update(tx, free, &fee("20", "2026-04-02"))
    })
    .await;
    assert_eq!(changed.amount, m("20"));
    assert_eq!(
        app.db_write_err(|tx| fees::create(tx, 1, &fee("-1", "2026-03-01"), None))
            .await,
        "invalid_amount"
    );

    let offered = run(&app, move |tx| fees::check_for_bill(tx, 1, &[id])).await;
    assert_eq!(offered[0].1, "Site: Retainer");
    run(&app, move |tx| fees::bill(tx, id, 1, 7)).await;
    assert_eq!(
        app.db_write_err(move |tx| fees::bill(tx, id, 1, 8)).await,
        "fee_billed"
    );
    assert_eq!(
        app.db_write_err(move |tx| fees::delete(tx, id)).await,
        "fee_billed"
    );
    assert_eq!(
        app.db_write_err(move |tx| fees::update(tx, id, &fee("1", "2026-03-01")))
            .await,
        "fee_billed"
    );
    assert_eq!(
        app.db_write_err(|tx| fees::check_fixed_fee_change(tx, 1, false))
            .await,
        "has_billed_fees"
    );
    assert!(app.read(|r| fees::has_billed(r, 1)).await);
    assert_eq!(app.read(|r| fees::unbilled(r, &[1], None)).await.len(), 1);
    assert_eq!(
        app.read(|r| fees::unbilled(r, &[1], Some(1))).await.len(),
        2
    );
    let sums = app
        .read(|r| fees::totals_by_project(r, d("2026-03-01"), d("2026-04-30")))
        .await;
    assert_eq!(sums[&1], m("520"));

    assert_eq!(
        run(&app, |tx| fees::move_to(tx, 1, &BTreeMap::from([(7, 8)]))).await,
        1
    );
    assert_eq!(run(&app, |tx| fees::release_lines(tx, &[8])).await, 1);
    run(&app, move |tx| fees::bill(tx, id, 1, 7)).await;
    assert_eq!(run(&app, |tx| fees::release_invoice(tx, 1)).await, 1);
    run(&app, move |tx| fees::delete(tx, id)).await;
    assert_eq!(app.read(|r| fees::of_project(r, 1)).await.len(), 1);
}

fn good(name: &str, quantity: &str, price: &str) -> GoodInput {
    GoodInput {
        name: Some(name.into()),
        quantity: Some(m(quantity)),
        unit_price: Some(m(price)),
        ..GoodInput::default()
    }
}

#[tokio::test]
async fn goods_move_on_and_off_a_draft_and_a_cancelled_bill_hands_them_back() {
    let (app, ann) = world().await;
    draft(&app, ann).await;
    let place = |project_id, invoice_id, currency: &str| Place {
        project_id,
        invoice_id,
        currency_code: currency.into(),
        created_by: ann,
        stock_item_id: None,
    };
    let (mine, other, own) = (
        place(Some(1), None, "EUR"),
        place(Some(1), None, "USD"),
        place(None, Some(1), "USD"),
    );
    let a = run(&app, move |tx| {
        goods::create(tx, &good("Key", "3", "2.335"), &mine)
    })
    .await;
    assert_eq!(
        (a.unit_price, a.total_amount, a.category.as_str()),
        (m("2.34"), m("7.02"), "product")
    );
    let b = run(&app, move |tx| {
        goods::create(tx, &good("Box", "1", "5"), &other)
    })
    .await
    .id;
    let c = run(&app, move |tx| {
        goods::create(tx, &good("Own", "1", "1"), &own)
    })
    .await
    .id;
    let changed = run(&app, move |tx| {
        goods::update(
            tx,
            a.id,
            &GoodInput {
                quantity: Some(m("2")),
                category: Some("license".into()),
                ..GoodInput::default()
            },
        )
    })
    .await;
    assert_eq!(changed.total_amount, m("4.68"));
    assert_eq!(
        app.db_write_err(|tx| goods::create(tx, &good("x", "-1", "1"), &Place::default()))
            .await,
        "validation_error"
    );

    assert_eq!(
        run(&app, move |tx| goods::add_to_bill(
            tx,
            1,
            &[1],
            &[a.id, b, a.id]
        ))
        .await,
        (1, 1)
    );
    assert_eq!(run(&app, |tx| goods::sync_currency(tx, 1)).await, 1);
    let on_bill = app.read(|r| goods::list(r, None, Some(1), false)).await;
    assert_eq!(goods::total(&on_bill).unwrap(), m("5.68"));
    assert_eq!(goods::by_category(&on_bill).unwrap().len(), 2);
    assert!(run(&app, move |tx| goods::remove_from_bill(tx, a.id)).await);
    assert!(!run(&app, move |tx| goods::remove_from_bill(tx, c)).await);

    run(&app, move |tx| goods::add_to_bill(tx, 1, &[1], &[a.id])).await;
    assert_eq!(run(&app, |tx| goods::hand_back(tx, 1, None)).await, 1);
    let kept = app.read(move |r| goods::get(r, a.id)).await;
    assert_eq!((kept.project_id, kept.invoice_id), (None, Some(1)));
    let free = app.read(|r| goods::list(r, Some(1), None, true)).await;
    assert!(
        free.iter()
            .any(|g| g.name == "Key" && g.invoice_id.is_none())
    );
}

#[tokio::test]
async fn costs_become_bill_lines_by_cost_category_or_in_one_and_come_off_again() {
    let (app, ann) = world().await;
    draft(&app, ann).await;
    for (text, category, amount, day) in [
        ("Taxi", "travel", "10", "2026-03-02"),
        ("Ink", "office", "5", "2026-03-01"),
        ("Bus", "Travel", "2.5", "2026-03-03"),
    ] {
        let input = CostInput {
            description: Some(text.into()),
            category: Some(category.into()),
            amount: Some(amount.into()),
            cost_date: Some(day.into()),
            ..CostInput::default()
        };
        run(&app, move |tx| projectcosts::create(tx, 1, ann, &input)).await;
    }
    let all = app.read(|r| projectcosts::unbilled(r, 1)).await;
    let texts = |layout| -> Vec<(String, Dec4)> {
        costlines::plan_lines(&all, layout)
            .unwrap()
            .into_iter()
            .map(|l| (l.description, l.unit_price))
            .collect()
    };
    let own: Vec<String> = texts(Layout::ByCost).into_iter().map(|l| l.0).collect();
    assert_eq!(own, ["Ink (office)", "Taxi (travel)", "Bus (Travel)"]);
    assert_eq!(texts(Layout::ByCategory).len(), 2);
    assert_eq!(texts(Layout::ByCategory)[1].1, m("12.5"));
    assert_eq!(
        texts(Layout::OneLine),
        [("Project costs".to_string(), m("17.5"))]
    );
    assert_eq!(Layout::parse(" By_Category "), Some(Layout::ByCategory));

    let ids: Vec<i64> = all.iter().map(|c| c.id).collect();
    let billed = ids.clone();
    run(&app, move |tx| costlines::bill(tx, 1, 7, &billed)).await;
    assert!(app.read(|r| projectcosts::unbilled(r, 1)).await.is_empty());
    let one = ids[0];
    let off = run(&app, move |tx| costlines::release(tx, 1, &[one])).await;
    assert_eq!(off.len(), 1);
    assert_eq!(
        app.db_write_err(move |tx| costlines::release(tx, 1, &[one]))
            .await,
        "cost_not_on_invoice"
    );

    let before = app.read(|r| costlines::snapshot(r, 1)).await;
    assert_eq!(
        run(&app, move |tx| costlines::carry(
            tx,
            &before,
            &BTreeMap::from([(7, 8)])
        ))
        .await,
        0
    );
    assert_eq!(app.read(|r| costlines::by_line(r, 1)).await[&8].len(), 2);
    assert_eq!(run(&app, |tx| costlines::release_line(tx, 8)).await, 2);
    let link = ids[1];
    sql(
        &app,
        format!("UPDATE project_costs SET invoiced = 1, invoice_id = 1 WHERE id = {link}"),
    )
    .await;
    assert_eq!(app.read(|r| costlines::without_line(r, 1)).await.len(), 1);
    assert_eq!(
        run(&app, move |tx| costlines::link(tx, 1, &[(link, 7)])).await,
        1
    );
    assert_eq!(
        run(&app, |tx| costlines::move_to(
            tx,
            1,
            1,
            &BTreeMap::from([(7, 8)])
        ))
        .await,
        1
    );
    assert_eq!(run(&app, |tx| costlines::release_invoice(tx, 1)).await, 1);
    let empty = app.read(|r| costlines::snapshot(r, 1)).await;
    assert!(empty.is_empty());
}

fn state(quantity: &str, price: &str, price_edited: bool) -> LineState {
    LineState {
        description: "kept".into(),
        quantity: m(quantity),
        unit_price: m(price),
        description_edited: true,
        quantity_edited: false,
        price_edited,
    }
}

#[tokio::test]
async fn a_hand_made_cost_line_goes_down_by_what_came_off() {
    let (app, ann) = world().await;
    let input = CostInput {
        description: Some("x".into()),
        category: Some("t".into()),
        amount: Some("7".into()),
        cost_date: Some("2026-03-01".into()),
        ..CostInput::default()
    };
    let left = [run(&app, move |tx| projectcosts::create(tx, 1, ann, &input)).await];
    let after = |line: LineState, removed: &str| {
        costlines::refresh_line(&line, &left, m(removed), Layout::ByCost)
            .unwrap()
            .unwrap()
    };
    // 3 x 50 less 50 is not a whole cent per piece: two pieces of 50.
    let two = after(state("3", "50", true), "50");
    assert_eq!((two.quantity, two.unit_price), (m("2"), m("50")));
    let cheaper = after(state("2", "50", true), "50");
    assert_eq!((cheaper.quantity, cheaper.unit_price), (m("2"), m("25")));
    assert_eq!(after(state("1", "5", true), "50").unit_price, Dec4::ZERO);
    let by_machine = after(
        LineState {
            price_edited: false,
            description_edited: false,
            ..state("4", "1", false)
        },
        "1",
    );
    assert_eq!(
        (
            by_machine.quantity,
            by_machine.unit_price,
            by_machine.description.as_str()
        ),
        (m("1"), m("7"), "x (t)")
    );
    assert!(
        costlines::refresh_line(&state("1", "1", false), &[], m("1"), Layout::ByCost)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        costlines::to_regroup(
            &[(1, state("1", "1", false)), (2, state("1", "1", true))],
            true
        )
        .len(),
        0
    );
}

#[tokio::test]
async fn a_recurring_cost_and_a_received_order_each_log_once() {
    let (app, ann) = world().await;
    let id = run(&app, move |tx| {
        tx.execute(
            "INSERT INTO recurring_project_costs (id, project_id, user_id, description, category, amount, currency_code, billable,
                frequency, interval, next_run_date, is_active, ask_amount, created_at, updated_at)
             VALUES (1, 1, ?1, 'Hosting', 'services', 90000, 'EUR', 1, 'monthly', 1, '2026-03-01', 1, 0, ?2, ?2)",
            twb_core::rusqlite::params![ann, NOW],
        )?;
        Ok(1)
    })
    .await;
    let cost = run(&app, move |tx| projectcosts::create_from_recurring(tx, id)).await;
    assert_eq!(
        (cost.amount, cost.recurring_cost_id, cost.cost_date),
        (m("9"), Some(1), d("2026-03-04"))
    );
    assert_eq!(costlines::statuses(&cost), ["recurring"]);
    let post = move |tx: &Tx| {
        projectcosts::post_purchase_order_cost(tx, 1, "PO-1", d("2026-03-02"), m("40"), ann)
    };
    assert!(run(&app, post).await.is_some());
    assert!(run(&app, post).await.is_none());
    assert!(
        run(&app, move |tx| projectcosts::post_purchase_order_cost(
            tx,
            1,
            "PO-2",
            d("2026-03-02"),
            Dec4::ZERO,
            ann
        ))
        .await
        .is_none()
    );
}

#[tokio::test]
async fn copying_a_project_copies_its_prices() {
    let (app, ann) = world().await;
    sql(
        &app,
        format!(
            "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, budget_threshold_percent, created_at, updated_at)
               VALUES (2, 'Copy', 1, 1, 0, 'active', 80, '{NOW}', '{NOW}');
             INSERT INTO price_currencies (project_id, currency_code) VALUES (1, 'USD');"
        ),
    )
    .await;
    let line = LineInput {
        user_id: Some(Some(ann)),
        hourly_rate: Some("120".into()),
        ..LineInput::default()
    };
    run(&app, move |tx| {
        lines::add(tx, List::Project, Some(1), &line)
    })
    .await;
    run(&app, |tx| lines::copy_project_prices(tx, 1, 2)).await;
    assert_eq!(
        app.read(|r| lines::lines(r, List::Project, Some(2)))
            .await
            .len(),
        1
    );
    assert_eq!(
        app.read(|r| twb_prices::currency_for(r, Some(2), None))
            .await,
        "USD"
    );
    let again = LineInput {
        user_id: Some(Some(ann)),
        hourly_rate: Some("1".into()),
        effective_from: Some("2026-01-01".into()),
        ..LineInput::default()
    };
    // Overlapping price lines on a project are taken; the one that starts latest wins on a day.
    let added = run(&app, move |tx| {
        lines::add(tx, List::Project, Some(2), &again)
    })
    .await;
    assert_eq!(added.hourly_rate, Dec4::parse("1").unwrap());
    assert_eq!(
        app.read(|r| lines::lines(r, List::Project, Some(2)))
            .await
            .len(),
        2
    );
}

/// The old `CurrencyService.auto_convert_invoice`: the total in every other active currency at
/// today's rate; a currency with no rate keeps the total (F06572).
#[tokio::test]
async fn the_invoice_total_is_converted_into_every_active_currency() {
    let (app, _) = world().await;
    sql(
        &app,
        format!(
            "INSERT INTO currencies (code, name, decimal_places, is_active, created_at, updated_at) VALUES
               ('EUR', 'Euro', 2, 1, '{NOW}', '{NOW}'), ('USD', 'Dollar', 2, 1, '{NOW}', '{NOW}'),
               ('JPY', 'Yen', 0, 1, '{NOW}', '{NOW}'), ('CHF', 'Franc', 2, 1, '{NOW}', '{NOW}'),
               ('GBP', 'Pound', 2, 0, '{NOW}', '{NOW}');
             INSERT INTO exchange_rates (base_code, quote_code, rate, date, source, created_at, updated_at) VALUES
               ('EUR', 'USD', 110000000, '2026-03-04', 'test', '{NOW}', '{NOW}'),
               ('EUR', 'JPY', 16000000000, '2026-03-04', 'test', '{NOW}', '{NOW}');"
        ),
    )
    .await;
    let total = Dec4::parse("100").unwrap();
    let out = app
        .read(move |r| fx::auto_convert_invoice(r, "EUR", total))
        .await;
    assert_eq!(
        out,
        vec![
            ("CHF".to_owned(), Dec4::parse("100").unwrap()),
            ("JPY".to_owned(), Dec4::parse("16000").unwrap()),
            ("USD".to_owned(), Dec4::parse("110").unwrap()),
        ]
    );
}

#[tokio::test]
async fn the_currency_lists_of_the_old_program_and_their_decimals() {
    let (app, _) = world().await;
    let offered = app.read(|r| fx::choices(r, &["SEK"])).await;
    assert!(offered.contains(&"EUR".into()) && offered.contains(&"SEK".into()));
    assert_eq!((fx::SUPPORTED.len(), fx::COMMON.len()), (16, 6));
    for code in "BIF CLP DJF GNF JPY KMF KRW PYG RWF VND VUV XAF XOF XPF".split(' ') {
        assert_eq!(twb_core::currency_decimals(code), 0, "{code}");
    }
    for code in "BHD JOD KWD OMR TND".split(' ') {
        assert_eq!(twb_core::currency_decimals(code), 3, "{code}");
    }
    let none = app
        .read(|r| money::billable_money(r, "t.id = ?1", &[1.into()], false))
        .await;
    assert!(none.is_empty());
}

#[tokio::test]
async fn a_cost_logged_on_a_draft_takes_its_money_and_stays_inside_its_period() {
    let (app, ann) = world().await;
    draft(&app, ann).await;
    sql(&app, "UPDATE invoices SET currency_code = 'CHF', period_start = '2026-03-01', period_end = '2026-03-31'".into()).await;
    let input = |day: &str| CostInput {
        description: Some("Taxi".into()),
        category: Some("travel".into()),
        amount: Some("12".into()),
        cost_date: Some(day.into()),
        ..CostInput::default()
    };
    let (late, good) = (input("2026-04-01"), input("2026-03-05"));
    let other = good.clone();
    assert_eq!(
        app.db_write_err(move |tx| costlines::log_cost(tx, 1, &[2], 1, ann, &other, None))
            .await,
        "project_not_on_invoice"
    );
    assert_eq!(
        app.db_write_err(move |tx| costlines::log_cost(tx, 1, &[1], 1, ann, &late, None))
            .await,
        "date_outside_period"
    );
    let cost = run(&app, move |tx| {
        costlines::log_cost(tx, 1, &[1], 1, ann, &good, None)
    })
    .await;
    assert_eq!(
        (cost.currency_code.as_str(), cost.billable, cost.amount),
        ("CHF", true, m("12"))
    );
    assert_eq!(
        app.read(move |r| projectcosts::of_user(r, ann)).await.len(),
        1
    );
}

#[tokio::test]
async fn a_persons_project_costs_are_exported_newest_first() {
    let (app, ann) = world().await;
    let other = app.member().await.user_id;
    let old = run(&app, move |tx| {
        projectcosts::create(tx, 1, ann, &cost_of("Old", "2026-03-01", "10"))
    })
    .await;
    let new = run(&app, move |tx| {
        projectcosts::create(tx, 1, ann, &cost_of("New", "2026-03-05", "20"))
    })
    .await;
    let _ = run(&app, move |tx| {
        projectcosts::create(tx, 1, other, &cost_of("Not mine", "2026-03-06", "30"))
    })
    .await;
    let rows = app.read(move |r| projectcosts::of_user(r, ann)).await;
    let seen: Vec<_> = rows
        .iter()
        .map(|c| (c.id, c.description.as_str(), c.amount, c.user_id))
        .collect();
    assert_eq!(
        seen,
        vec![(new.id, "New", m("20"), ann), (old.id, "Old", m("10"), ann)]
    );
    // The export gets the whole row of the cost of that person.
    assert_eq!(
        (
            rows[0].project_id,
            rows[0].currency_code.as_str(),
            rows[0].cost_date
        ),
        (1, "EUR", d("2026-03-05"))
    );
    assert!(rows[0].project.is_some());
}
