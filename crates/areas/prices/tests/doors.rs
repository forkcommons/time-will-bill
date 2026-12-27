//! Through the real doors.

mod common;

use common::*;
use twb_core::axum::Router;
use twb_core::axum::routing::get;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

const COSTS: &str = "/api/v1/projects/1/costs";

async fn category(app: &TestApp) {
    sql(
        app,
        format!(
            "INSERT OR REPLACE INTO expense_categories (id, name, code, is_active, requires_receipt, requires_approval, created_at, updated_at)
             VALUES (1, 'Travel costs', 'travel', 1, 0, 0, '{NOW}', '{NOW}'), (2, 'Old', 'old', 0, 0, 0, '{NOW}', '{NOW}')"
        ),
    )
    .await;
}

#[tokio::test]
async fn a_project_cost_is_logged_listed_changed_and_deleted() {
    let (app, _) = world().await;
    category(&app).await;
    let boss = app.admin().await;
    let made = boss
        .post(COSTS, json!({"description": " Train ", "category_id": 1, "amount": "12.345", "cost_date": "2026-03-02"}))
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let cost = &made.json["cost"];
    assert_eq!(
        (
            &cost["description"],
            &cost["category"],
            &cost["category_name"]
        ),
        (&json!("Train"), &json!("travel"), &json!("Travel costs"))
    );
    assert_eq!(
        (&cost["amount"], &cost["currency_code"], &cost["billable"]),
        (&json!(12.35), &json!("EUR"), &json!(true))
    );
    let id = cost["id"].as_i64().unwrap();
    boss.post(COSTS, json!({"description": "Paper", "category": "travel", "amount": 5, "cost_date": "2026-02-01", "billable": false}))
        .await;

    let list = boss
        .get(&format!("{COSTS}?start_date=2026-01-01&per_page=1"))
        .await
        .json;
    assert_eq!(
        (
            &list["total_costs"],
            &list["billable_costs"],
            &list["count"]
        ),
        (&json!(17.35), &json!(12.35), &json!(2))
    );
    assert_eq!(list["costs"].as_array().unwrap().len(), 1);
    assert_eq!(list["pagination"]["next_page"], 2);
    assert_eq!(list["category_breakdown"][0]["count"], 2);
    let only = boss
        .get(&format!("{COSTS}?billable_only=true&end_date=2026-03-31"))
        .await
        .json;
    assert_eq!(only["count"], 1);

    let changed = boss
        .put(
            &format!("/api/v1/project-costs/{id}"),
            json!({"amount": 20, "notes": "return"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(
        boss.get(&format!("/api/v1/project-costs/{id}")).await.json["cost"]["amount"],
        json!(20)
    );
    assert_eq!(
        boss.delete(&format!("/api/v1/project-costs/{id}"))
            .await
            .status,
        200
    );
    assert_eq!(
        boss.get(&format!("/api/v1/project-costs/{id}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn a_wrong_cost_is_refused_with_the_field() {
    let (app, _) = world().await;
    category(&app).await;
    let boss = app.admin().await;
    let none = boss.post(COSTS, json!({})).await;
    assert_eq!(none.status, 400);
    assert_eq!(
        none.json["error"],
        "Missing required fields: description, category, amount, cost_date"
    );
    let ok = json!({"description": "x", "category_id": 1, "amount": 1, "cost_date": "2026-03-02"});
    for (field, value) in [
        ("amount", json!(0)),
        ("amount", json!("abc")),
        ("cost_date", json!("2026-13-01")),
        ("category_id", json!(2)),
        ("currency_code", json!("euro")),
    ] {
        let mut body = ok.clone();
        body[field] = value;
        let reply = boss.post(COSTS, body).await;
        assert_eq!(reply.status, 400, "{field}: {}", reply.json);
    }
    assert_eq!(boss.post("/api/v1/projects/9/costs", ok).await.status, 404);
}

#[tokio::test]
async fn a_cost_on_an_issued_bill_keeps_its_money_and_cannot_be_deleted() {
    let (app, ann) = world().await;
    category(&app).await;
    let boss = app.admin().await;
    let id = boss
        .post(
            COSTS,
            json!({"description": "x", "category_id": 1, "amount": 10, "cost_date": "2026-03-02"}),
        )
        .await
        .json["cost"]["id"]
        .as_i64()
        .unwrap();
    hour(&app, 1, ann, "2026-03-02", 3600).await;
    bill(&app, ann, 1).await;
    sql(&app, format!("UPDATE invoices SET status = 'sent'; UPDATE project_costs SET invoiced = 1, invoice_id = 1 WHERE id = {id}")).await;
    let at = format!("/api/v1/project-costs/{id}");
    let refused = boss.put(&at, json!({"amount": 11})).await;
    assert_eq!(
        (refused.status, &refused.json["code"]),
        (409, &json!("cost_invoiced"))
    );
    assert_eq!(boss.delete(&at).await.status, 409);
    assert_eq!(
        boss.put(&at, json!({"amount": 10, "notes": "paid"}))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn members_see_the_money_of_their_own_project_costs_only() {
    let (app, _) = world().await;
    category(&app).await;
    let boss = app.admin().await;
    // A member who may edit their own project, and may not see prices.
    let ann = app
        .with_permissions(&["view_projects", "view_clients", "edit_own_projects"])
        .await;
    let bob = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    sql(
        &app,
        format!("UPDATE projects SET created_by = {}", ann.user_id),
    )
    .await;
    let body =
        json!({"description": "x", "category_id": 1, "amount": 10, "cost_date": "2026-03-02"});
    let theirs = boss.post(COSTS, body.clone()).await.json["cost"]["id"]
        .as_i64()
        .unwrap();
    let mine = ann.post(COSTS, body).await;
    assert_eq!(mine.status, 201, "{}", mine.json);
    // A person without see_prices sees the money they entered themselves.
    assert_eq!(mine.json["cost"]["amount"], json!(10));
    let own_id = mine.json["cost"]["id"].as_i64().unwrap();
    // The list gives only their own rows and the totals over those rows.
    let list = ann.get(COSTS).await.json;
    assert_eq!(list["count"], 1);
    assert_eq!(list["costs"].as_array().unwrap().len(), 1);
    assert_eq!(list["costs"][0]["id"], own_id);
    assert_eq!(list["costs"][0]["amount"], json!(10));
    assert_eq!(list["total_costs"], json!(10));
    assert_eq!(list["billable_costs"], json!(10));
    // Another person's cost is not open to them, and they cannot ask for another person's rows.
    assert_eq!(
        ann.get(&format!("/api/v1/project-costs/{theirs}"))
            .await
            .status,
        404
    );
    assert_eq!(
        ann.get(&format!("{COSTS}?user_id={}", boss.user_id))
            .await
            .status,
        403
    );
    // The admin sees both rows and the sums.
    let all = boss.get(COSTS).await.json;
    assert_eq!(all["count"], 2);
    assert_eq!(all["total_costs"], json!(20));
    // Changing another field of their own cost keeps its money.
    let own = format!("/api/v1/project-costs/{own_id}");
    let changed = ann.put(&own, json!({"notes": "receipt"})).await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(changed.json["cost"]["amount"], json!(10));
    assert_eq!(boss.get(&own).await.json["cost"]["amount"], json!(10));
    let other = format!("/api/v1/project-costs/{theirs}");
    assert_eq!(ann.put(&other, json!({"notes": "x"})).await.status, 403);
    assert_eq!(ann.delete(&other).await.status, 403);
    // Another member with no rows of their own sees no rows and no money.
    let bobs = bob.get(COSTS).await.json;
    assert_eq!(bobs["count"], 0);
    assert_eq!(bobs["total_costs"], json!(0));
    assert_eq!(app.anonymous().get(COSTS).await.status, 401);
}

#[tokio::test]
async fn prices_of_work_budgets_and_cost_rates_stay_hidden() {
    let (app, ann) = world().await;
    category(&app).await;
    let boss = app.admin().await;
    let member = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    sql(
        &app,
        format!(
            "INSERT INTO recurring_project_costs (id, project_id, user_id, description, category, amount, currency_code, frequency, interval, next_run_date, billable, is_active, ask_amount, created_at, updated_at)
             VALUES (1, 1, {ann}, 'Hosting', 'other', 120000, 'EUR', 'monthly', 1, '2026-04-01', 1, 1, 0, '{NOW}', '{NOW}');
             INSERT INTO extra_goods (id, project_id, name, category, quantity, unit_price, total_amount, currency_code, billable, created_by, created_at, updated_at)
             VALUES (1, 1, 'Paper', 'other', 20000, 50000, 100000, 'EUR', 1, {ann}, '{NOW}', '{NOW}');
             INSERT INTO rate_overrides (id, project_id, user_id, hourly_rate, created_at, updated_at)
             VALUES (1, 1, NULL, 900000, '{NOW}', '{NOW}');"
        ),
    )
    .await;
    boss.post(
        COSTS,
        json!({"description": "Taxi", "category": "travel", "amount": 10, "cost_date": "2026-03-02"}),
    )
    .await;
    // A member with see_prices off sees the price lists of work and goods hidden.
    let recurring = member.get("/api/v1/projects/1/recurring-costs").await;
    assert_eq!(recurring.status, 200, "{}", recurring.json);
    assert_eq!(recurring.json["recurring_costs"][0]["amount"], Value::Null);
    let goods = member.get("/api/v1/projects/1/goods").await;
    assert_eq!(goods.status, 200, "{}", goods.json);
    assert_eq!(goods.json["goods"][0]["unit_price"], Value::Null);
    assert_eq!(goods.json["goods"][0]["total_amount"], Value::Null);
    let overrides = member.get("/api/v1/projects/1/rate-overrides").await;
    assert_eq!(overrides.status, 200, "{}", overrides.json);
    assert_eq!(
        overrides.json["rate_overrides"][0]["hourly_rate"],
        Value::Null
    );
    // The member still sees their own cost row with its amount (they entered none here, so none).
    let costs = member.get(COSTS).await.json;
    assert_eq!(costs["count"], 0);
    // Cost rates and price lists of people stay for admins only.
    assert_eq!(
        member
            .get(&format!("/api/v1/users/{ann}/cost-rates"))
            .await
            .status,
        403
    );
    assert_eq!(member.get("/api/v1/price-lists/person").await.status, 403);
    // A person with see_prices sees all of it.
    let seer = app.admin().await;
    let goods = seer.get("/api/v1/projects/1/goods").await;
    assert_eq!(goods.json["goods"][0]["unit_price"], json!(5));
    assert_eq!(goods.json["goods"][0]["total_amount"], json!(10));
    let recurring = seer.get("/api/v1/projects/1/recurring-costs").await;
    assert_eq!(recurring.json["recurring_costs"][0]["amount"], json!(12));
    let overrides = seer.get("/api/v1/projects/1/rate-overrides").await;
    assert_eq!(
        overrides.json["rate_overrides"][0]["hourly_rate"],
        json!(90)
    );
    assert_eq!(
        seer.get(&format!("/api/v1/users/{ann}/cost-rates"))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn only_an_admin_sets_what_a_person_costs_after_seeing_how_many_hours_change() {
    let (app, ann) = world().await;
    hour(&app, 1, ann, "2026-03-02", 5400).await;
    let (boss, member) = (app.admin().await, app.member().await);
    let base = format!("/api/v1/users/{ann}/cost-rates");
    let body = json!({"cost_rate": "30", "start_date": "2026-01-01"});
    let preview = boss.post(&format!("{base}/preview"), body.clone()).await;
    assert_eq!(
        preview.json,
        json!({"changed_entries": 1, "changed_hours": 1.5}),
        "{}",
        preview.json
    );
    assert_eq!(boss.get(&base).await.json["cost_rates"], json!([]));
    assert_eq!(
        boss.post(&format!("{base}/apply"), body.clone())
            .await
            .status,
        200
    );
    let rows = boss.get(&base).await.json;
    assert_eq!(rows["cost_rates"][0]["cost_rate"], json!(30));
    let row = rows["cost_rates"][0]["id"].clone();
    assert_eq!(
        boss.post(&format!("{base}/apply"), json!({"cost_rate": -1}))
            .await
            .status,
        400
    );
    assert_eq!(
        boss.post(
            &format!("{base}/apply"),
            json!({"cost_rate": 1, "start_date": "x"})
        )
        .await
        .status,
        400
    );
    assert_eq!(member.get(&base).await.status, 403);
    assert_eq!(
        member.post(&format!("{base}/apply"), body).await.status,
        403
    );
    let gone = boss
        .post(
            &format!("{base}/apply"),
            json!({"action": "delete", "row_id": row}),
        )
        .await;
    assert_eq!(gone.json["changed_entries"], 1);
    assert_eq!(
        boss.post(
            &format!("{base}/apply"),
            json!({"action": "delete", "row_id": 99})
        )
        .await
        .status,
        404
    );
}

#[tokio::test]
async fn a_new_price_in_a_list_ends_the_old_one_and_reprices_only_when_asked_from_a_day() {
    let (app, ann) = world().await;
    let boss = app.admin().await;
    hour(&app, 1, ann, "2026-03-02", 3600).await;
    hour(&app, 2, ann, "2026-03-03", 3600).await;
    sql(
        &app,
        "UPDATE time_entries SET billable_rate = 500000".into(),
    )
    .await;
    let base = "/api/v1/price-lists/clients/1";
    let first = boss
        .post(
            base,
            json!({"hourly_rate": "60", "effective_from": "2026-01-01"}),
        )
        .await;
    assert_eq!(first.status, 201, "{}", first.json);
    assert_eq!(first.json["repriced"], Value::Null);
    let second = boss
        .post(
            base,
            json!({"hourly_rate": 70, "effective_from": "2026-03-03", "apply_from": "2026-03-03"}),
        )
        .await;
    assert_eq!(second.json["repriced"]["changed"], 1, "{}", second.json);
    let list = boss.get(base).await.json;
    assert_eq!(list["lines"][0]["effective_to"], "2026-03-02");
    assert_eq!(list["name"], "Acme");
    let prices: String = value(
        &app,
        "SELECT group_concat(billable_rate) FROM time_entries".into(),
    )
    .await;
    assert_eq!(prices, "500000,700000");

    assert_eq!(
        boss.post(base, json!({"hourly_rate": "x"})).await.status,
        400
    );
    let id = list["lines"][0]["id"].as_i64().unwrap();
    let line = format!("/api/v1/price-lists/client-lines/{id}");
    assert_eq!(
        boss.put(&line, json!({"effective_to": "2026-03-05"}))
            .await
            .status,
        400,
        "overlap"
    );
    assert_eq!(
        boss.put(&line, json!({"hourly_rate": 65})).await.json["line"]["hourly_rate"],
        json!(65)
    );
    assert_eq!(boss.delete(&line).await.status, 204);

    let member = app.member().await;
    assert!(matches!(member.get(base).await.status, 403 | 404));
    assert!(matches!(
        member.post(base, json!({"hourly_rate": 1})).await.status,
        403 | 404
    ));
    assert_eq!(member.get("/api/v1/price-lists/person").await.status, 403);
}

#[tokio::test]
async fn a_person_price_for_all_projects() {
    let (app, ann) = world().await;
    let boss = app.admin().await;
    sql(&app, "UPDATE clients SET default_hourly_rate = NULL".into()).await;
    assert_eq!(
        boss.post("/api/v1/price-lists/person", json!({"hourly_rate": 90}))
            .await
            .status,
        400
    );
    let made = boss
        .post(
            "/api/v1/price-lists/person",
            json!({"user_id": ann, "hourly_rate": 90}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["line"]["id"].as_i64().unwrap();
    assert_eq!(
        boss.put(
            &format!("/api/v1/price-lists/person/{id}"),
            json!({"hourly_rate": 95})
        )
        .await
        .status,
        200
    );
    let price = app
        .read(move |r| {
            twb_prices::price_for(
                r,
                &twb_prices::PriceQuery {
                    user_id: ann,
                    project_id: Some(1),
                    client_id: None,
                    task_id: None,
                    work_date: d("2026-03-02"),
                },
            )
        })
        .await;
    assert_eq!((price.rate, price.source), (Some(m("95")), "person"));
    assert_eq!(
        app.member()
            .await
            .get("/api/v1/price-lists/clients")
            .await
            .status,
        403
    );
    assert_eq!(
        boss.get("/api/v1/price-lists/clients").await.json["clients"][0]["name"],
        "Acme"
    );
    assert_eq!(
        boss.delete(&format!("/api/v1/price-lists/person/{id}"))
            .await
            .status,
        204
    );
    assert_eq!(
        boss.get("/api/v1/price-lists/person").await.json["lines"],
        json!([])
    );
    assert!(
        boss.get("/api/v1/price-lists/people").await.json["people"]
            .as_array()
            .unwrap()
            .len()
            >= 2
    );
}

#[tokio::test]
async fn the_office_asks_for_todays_prices_on_unbilled_hours() {
    let (app, ann) = world().await;
    let boss = app.admin().await;
    hour(&app, 1, ann, "2026-03-02", 3600).await;
    let dry = boss
        .post(
            "/api/v1/prices/reprice",
            json!({"only_missing": true, "dry_run": true}),
        )
        .await;
    assert_eq!(
        (dry.status, &dry.json["changed"]),
        (200, &json!(1)),
        "{}",
        dry.json
    );
    let done = boss
        .post("/api/v1/prices/reprice", json!({"project_id": 1}))
        .await
        .json;
    assert_eq!(
        (&done["changed"], &done["new_amount"]),
        (&json!(1), &json!(50))
    );
    assert_eq!(
        app.member()
            .await
            .post("/api/v1/prices/reprice", json!({}))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn currencies_of_clients_and_projects_and_the_prepaid_state() {
    let (app, _) = world().await;
    let boss = app.admin().await;
    let set = boss
        .put(
            "/api/v1/clients/1/price-currency",
            json!({"currency_code": "chf"}),
        )
        .await;
    assert_eq!(set.json["currency_code"], "CHF", "{}", set.json);
    assert_eq!(
        boss.put(
            "/api/v1/projects/1/price-currency",
            json!({"currency_code": "USD"})
        )
        .await
        .status,
        200
    );
    assert_eq!(boss.get(COSTS).await.json["currency_code"], "USD");
    assert_eq!(
        boss.put(
            "/api/v1/projects/1/price-currency",
            json!({"currency_code": null})
        )
        .await
        .status,
        200
    );
    assert_eq!(boss.get(COSTS).await.json["currency_code"], "CHF");
    assert_eq!(
        boss.put(
            "/api/v1/clients/1/price-currency",
            json!({"currency_code": "x"})
        )
        .await
        .status,
        400
    );

    sql(
        &app,
        "UPDATE clients SET prepaid_hours_monthly = 100000, prepaid_reset_day = 5".into(),
    )
    .await;
    let state = boss.get("/api/v1/clients/1/prepaid").await.json;
    assert_eq!(
        (&state["plan_hours"], &state["reset_day"]),
        (&json!(10), &json!(5))
    );
    let months: Vec<&Value> = state["periods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["month"])
        .collect();
    assert_eq!(
        months,
        [
            &json!("2026-02-05"),
            &json!("2026-01-05"),
            &json!("2025-12-05")
        ]
    );
}

#[tokio::test]
async fn currencies_and_exchange_rates_are_kept_by_the_office_only() {
    let (app, _) = world().await;
    let (boss, member) = (app.admin().await, app.member().await);
    for (code, name) in [("EUR", "Euro"), ("USD", "US dollar")] {
        let made = boss
            .post(
                "/api/v1/currencies",
                json!({"code": code.to_lowercase(), "name": name}),
            )
            .await;
        assert!(
            made.status == 201 || made.json["error"] == "Currency already exists",
            "{}",
            made.json
        );
    }
    assert_eq!(
        boss.post(
            "/api/v1/currencies",
            json!({"code": "EUR", "name": "again"})
        )
        .await
        .status,
        400
    );
    assert_eq!(
        boss.put(
            "/api/v1/currencies/usd",
            json!({"symbol": "$", "is_active": true})
        )
        .await
        .status,
        200
    );
    let list = member.get("/api/v1/currencies").await.json;
    let usd = list["currencies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "USD")
        .unwrap();
    assert_eq!(
        (&usd["symbol"], &usd["decimal_places"]),
        (&json!("$"), &json!(2))
    );
    assert_eq!(
        member
            .post("/api/v1/currencies", json!({"code": "SEK", "name": "x"}))
            .await
            .status,
        403
    );

    let body = json!({"base_code": "EUR", "quote_code": "USD", "rate": "1.25", "date": "2026-03-02", "source": "hand"});
    let made = boss.post("/api/v1/exchange-rates", body.clone()).await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(boss.post("/api/v1/exchange-rates", body).await.status, 409);
    let id = made.json["exchange_rate"]["id"].as_i64().unwrap();
    assert_eq!(
        boss.put(
            &format!("/api/v1/exchange-rates/{id}"),
            json!({"rate": 1.5})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        boss.put(&format!("/api/v1/exchange-rates/{id}"), json!({"rate": 0}))
            .await
            .status,
        400
    );
    let found = member
        .get("/api/v1/exchange-rates?base_code=eur&date=2026-03-02")
        .await
        .json;
    assert_eq!(
        (
            &found["exchange_rates"][0]["rate"],
            &found["exchange_rates"][0]["source"]
        ),
        (&json!(1.5), &json!("hand"))
    );

    let back = app
        .read(|r| {
            Ok((
                twb_prices::fx::convert(r, m("10"), "USD", "EUR", d("2026-03-02"))?,
                twb_prices::fx::convert(r, m("10"), "EUR", "USD", d("2026-03-02"))?,
                twb_prices::fx::convert(r, m("10"), "EUR", "GBP", d("2026-03-02"))?,
            ))
        })
        .await;
    assert_eq!(back, (Some(m("6.67")), Some(m("15")), None));
}

#[tokio::test]
async fn todays_rates_are_fetched_from_the_second_service_when_the_first_has_none() {
    let (app, _) = world().await;
    let boss = app.admin().await;
    sql(&app, "UPDATE currencies SET is_active = 0".into()).await;
    for code in ["EUR", "GBP"] {
        boss.post("/api/v1/currencies", json!({"code": code, "name": code}))
            .await;
        boss.put(
            &format!("/api/v1/currencies/{code}"),
            json!({"is_active": true}),
        )
        .await;
    }
    let router = Router::new()
        .route("/{date}", get(|| async { r#"{"success": false}"# }))
        .route(
            "/api/compat/exchangerate-host/{date}",
            get(|| async { r#"{"success": true, "rates": {"GBP": 0.85}}"# }),
        );
    app.stand_in(router).await;
    let done = boss.post("/api/v1/exchange-rates/fetch", json!({})).await;
    assert_eq!(done.json, json!({"updated": 1}), "{}", done.json);
    let found = boss.get("/api/v1/exchange-rates?quote_code=GBP").await.json;
    assert_eq!(found["exchange_rates"][0]["rate"], json!(0.85));
}

#[tokio::test]
async fn costs_can_be_added_changed_and_deleted() {
    let (app, _) = world().await;
    category(&app).await;
    sql(
        &app,
        format!(
            "INSERT INTO expense_categories (id, name, code, is_active, created_at, updated_at)
             VALUES (10, 'Equipment', 'equipment', 1, '{NOW}', '{NOW}'), (11, 'Hosting', 'hosting', 1, '{NOW}', '{NOW}')"
        ),
    )
    .await;
    let boss = app.admin().await;
    let other = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let base = "/api/v1/projects/1/costs";

    let empty = boss.get(base).await;
    assert_eq!(empty.status, 200);
    assert_eq!(empty.json["costs"].as_array().unwrap().len(), 0);

    let made = boss
        .post(
            base,
            json!({"description": "Laptop", "category": "EQUIPMENT", "amount": 1200, "cost_date": "2026-03-01", "billable": true}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let cost = &made.json["cost"];
    assert_eq!(cost["category_id"], 10);
    assert_eq!(cost["category"], "equipment");
    assert_eq!(cost["category_name"], "Equipment");
    let cost_id = cost["id"].as_i64().unwrap();

    let legacy = boss
        .post(
            base,
            json!({"description": "Misc", "category": "misc-stuff", "amount": 10, "cost_date": "2026-03-02", "billable": false}),
        )
        .await;
    assert_eq!(legacy.status, 201);
    assert_eq!(legacy.json["cost"]["category_id"], Value::Null);
    assert_eq!(legacy.json["cost"]["category"], "misc-stuff");

    let by_id = boss
        .post(
            base,
            json!({"description": "Server", "category_id": 11, "amount": 20, "cost_date": "2026-03-02"}),
        )
        .await;
    assert_eq!(by_id.status, 201);
    assert_eq!(by_id.json["cost"]["category"], "hosting");
    let by_id_id = by_id.json["cost"]["id"].as_i64().unwrap();

    for bad in [
        json!({"description": "No cat", "amount": 1, "cost_date": "2026-03-01"}),
        json!({"description": "Bad cat", "category_id": 99999, "amount": 1, "cost_date": "2026-03-01"}),
        json!({"description": "Zero", "category": "equipment", "amount": 0, "cost_date": "2026-03-01"}),
        json!({"description": "Bad date", "category": "equipment", "amount": 1, "cost_date": "nope"}),
    ] {
        let reply = boss.post(base, bad).await;
        assert_eq!(reply.status, 400, "{}", reply.json);
    }

    let list = boss.get(base).await;
    assert_eq!(list.json["costs"].as_array().unwrap().len(), 3);
    assert_eq!(list.json["total_costs"], 1230);
    assert_eq!(list.json["billable_costs"], 1220);
    assert_eq!(list.json["count"], 3);
    let by_category = boss.get(&format!("{base}?category=HOSTING")).await;
    assert_eq!(by_category.json["count"], 1);

    let patched = boss
        .patch(
            &format!("/api/v1/project-costs/{cost_id}"),
            json!({"notes": "Purchased", "category_id": 11}),
        )
        .await;
    assert_eq!(patched.status, 200, "{}", patched.json);
    assert_eq!(patched.json["cost"]["notes"], "Purchased");
    assert_eq!(patched.json["cost"]["category_id"], 11);

    let denied = other
        .patch(
            &format!("/api/v1/project-costs/{cost_id}"),
            json!({"notes": "mine"}),
        )
        .await;
    assert_eq!(denied.status, 403);

    // A cost on an issued invoice cannot change its money or be deleted.
    sql(
        &app,
        format!(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-2', 'Acme', 1, '2026-03-01', '2026-03-31', 'issued', 1, '{NOW}', '{NOW}');
             UPDATE project_costs SET invoiced = 1, invoice_id = last_insert_rowid() WHERE id = {by_id_id};"
        ),
    )
    .await;
    let locked = boss
        .patch(
            &format!("/api/v1/project-costs/{by_id_id}"),
            json!({"amount": 99}),
        )
        .await;
    assert_eq!(locked.status, 409);
    assert_eq!(locked.json["code"], "cost_invoiced");
    let locked_delete = boss
        .delete(&format!("/api/v1/project-costs/{by_id_id}"))
        .await;
    assert_eq!(locked_delete.status, 409);

    let removed = boss
        .delete(&format!("/api/v1/project-costs/{cost_id}"))
        .await;
    assert_eq!(removed.status, 200);
    assert_eq!(
        boss.get(&format!("/api/v1/project-costs/{cost_id}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn recurring_costs_generate_a_cost_and_move_to_their_next_date() {
    let (app, _) = world().await;
    category(&app).await;
    let boss = app.admin().await;
    let base = "/api/v1/projects/1/recurring-costs";

    let bad = boss
        .post(base, json!({"description": "Bad", "category_id": 1, "amount": 5, "frequency": "hourly", "next_run_date": "2026-03-01"}))
        .await;
    assert_eq!(bad.status, 400);

    let made = boss
        .post(
            base,
            json!({"description": "Monthly hosting", "category_id": 1, "amount": 20, "frequency": "monthly", "next_run_date": "2026-03-01"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let item = &made.json["recurring_cost"];
    assert_eq!(item["category_id"], 1);
    assert_eq!(item["category"], "travel");
    assert_eq!(item["frequency"], "monthly");
    let rid = item["id"].as_i64().unwrap();

    let list = boss.get(base).await;
    assert_eq!(list.json["recurring_costs"].as_array().unwrap().len(), 1);
    assert_eq!(
        boss.get(&format!("{base}?is_active=false")).await.json["recurring_costs"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let generated = boss
        .post(&format!("{base}/{rid}/generate-now"), json!({}))
        .await;
    assert_eq!(generated.status, 200, "{}", generated.json);
    assert_eq!(generated.json["success"], true);
    let cost_id = generated.json["cost_id"].as_i64().unwrap();
    let costs = boss.get("/api/v1/projects/1/costs").await;
    assert_eq!(costs.json["count"], 1);
    assert_eq!(costs.json["costs"][0]["id"], cost_id);
    assert_eq!(costs.json["costs"][0]["recurring_cost_id"], rid);
    let recurring = boss.get(&format!("/api/v1/recurring-costs/{rid}")).await;
    assert_eq!(
        recurring.json["recurring_cost"]["next_run_date"],
        "2026-04-01"
    );

    // The clock job runs due templates once; running twice adds nothing.
    app.set_now("2026-04-02T03:00:00Z");
    app.run_job("prices.recurring_costs").await;
    let costs = boss.get("/api/v1/projects/1/costs").await;
    assert_eq!(costs.json["count"], 2);
    app.run_job("prices.recurring_costs").await;
    let costs = boss.get("/api/v1/projects/1/costs").await;
    assert_eq!(costs.json["count"], 2);

    let patched = boss
        .patch(
            &format!("/api/v1/recurring-costs/{rid}"),
            json!({"amount": 25}),
        )
        .await;
    assert_eq!(patched.status, 200);
    assert_eq!(patched.json["recurring_cost"]["amount"], 25);
    let removed = boss.delete(&format!("/api/v1/recurring-costs/{rid}")).await;
    assert_eq!(removed.status, 200);
}

#[tokio::test]
async fn fixed_fees_are_added_monthly_and_locked_on_a_bill() {
    let (app, _) = world().await;
    sql(
        &app,
        format!(
            "UPDATE projects SET is_fixed_fee = 1 WHERE id = 1;
             INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, budget_threshold_percent, created_at, updated_at)
               VALUES (2, 'Hourly', 1, 1, 0, 'active', 80, '{NOW}', '{NOW}');"
        ),
    )
    .await;
    let boss = app.admin().await;
    let fees = "/api/v1/projects/1/fees";

    let on_hourly = boss
        .post(
            "/api/v1/projects/2/fees",
            json!({"name": "No", "fee_date": "2026-03-01", "amount": 10}),
        )
        .await;
    assert_eq!(on_hourly.status, 404);

    let zero = boss
        .post(
            fees,
            json!({"name": "Free", "fee_date": "2026-03-01", "amount": 0}),
        )
        .await;
    assert_eq!(zero.status, 201);
    assert_eq!(zero.json["fee"]["amount"], 0);
    let negative = boss
        .post(
            fees,
            json!({"name": "Bad", "fee_date": "2026-03-01", "amount": -1}),
        )
        .await;
    assert_eq!(negative.status, 400);
    let blank = boss
        .post(
            fees,
            json!({"name": "  ", "fee_date": "2026-03-01", "amount": 10}),
        )
        .await;
    assert_eq!(blank.status, 400);

    let monthly = boss
        .post(
            &format!("{fees}/monthly"),
            json!({"name": "Retainer", "amount": 500, "first_date": "2026-01-31", "months": 4}),
        )
        .await;
    assert_eq!(monthly.status, 201, "{}", monthly.json);
    let dates: Vec<String> = monthly.json["fees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["fee_date"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        dates,
        ["2026-01-31", "2026-02-28", "2026-03-31", "2026-04-30"]
    );
    let too_many = boss
        .post(
            &format!("{fees}/monthly"),
            json!({"name": "X", "amount": 1, "first_date": "2026-01-01", "months": 61}),
        )
        .await;
    assert_eq!(too_many.status, 400);

    let fee_id = monthly.json["fees"][0]["id"].as_i64().unwrap();
    let edited = boss
        .put(
            &format!("{fees}/{fee_id}"),
            json!({"name": "Retainer 2", "fee_date": "2026-01-30", "amount": 550}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["fee"]["amount"], 550);

    // Once the fee is on a bill line it stays, and the project cannot go back to hourly.
    sql(
        &app,
        format!(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-F', 'Acme', 1, '2026-03-01', '2026-03-31', 'draft', 1, '{NOW}', '{NOW}');
             INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, created_at)
             VALUES (last_insert_rowid(), 'Retainer', 10000, 5500000, 5500000, '{NOW}');
             UPDATE project_fees SET invoice_id = (SELECT max(id) FROM invoices), invoice_item_id = (SELECT max(id) FROM invoice_items) WHERE id = {fee_id};"
        ),
    )
    .await;
    let locked_edit = boss
        .put(
            &format!("{fees}/{fee_id}"),
            json!({"name": "New", "fee_date": "2026-01-30", "amount": 1}),
        )
        .await;
    assert_eq!(locked_edit.status, 400);
    assert_eq!(locked_edit.json["code"], "fee_billed");
    let locked_delete = boss.delete(&format!("{fees}/{fee_id}")).await;
    assert_eq!(locked_delete.status, 400);
    let fixed_code = app
        .write(|tx| {
            Ok(twb_prices::fees::check_fixed_fee_change(tx, 1, false)
                .err()
                .map(|e| e.code))
        })
        .await;
    assert_eq!(fixed_code, Some("has_billed_fees"));

    let list = app.read(|r| twb_prices::fees::of_project(r, 1)).await;
    assert_eq!(list.len(), 5);
    assert_eq!(twb_prices::fees::total(&list).unwrap(), m("2050"));
}

#[tokio::test]
async fn extra_goods_are_added_and_totals_add_up() {
    let (app, _) = world().await;
    let boss = app.admin().await;
    let other = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let base = "/api/v1/projects/1/goods";

    let made = boss
        .post(
            base,
            json!({"name": "Cable", "category": "material", "quantity": 2, "unit_price": "10.50", "billable": true}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let good = &made.json["good"];
    assert_eq!(good["total_amount"], 21);
    let good_id = good["id"].as_i64().unwrap();

    let free = boss
        .post(
            base,
            json!({"name": "Manual", "unit_price": 5, "billable": false}),
        )
        .await;
    assert_eq!(free.status, 201, "{}", free.json);
    let other_category = boss
        .post(base, json!({"name": "Odd job", "category": "other", "unit_price": 3, "currency_code": "USD"}))
        .await;
    assert_eq!(other_category.status, 201, "{}", other_category.json);
    assert_eq!(other_category.json["good"]["category"], "other");
    assert_eq!(other_category.json["good"]["currency_code"], "USD");
    let bad_stock = boss
        .post(
            base,
            json!({"name": "Ghost", "unit_price": 1, "stock_item_id": 99999}),
        )
        .await;
    assert_eq!(bad_stock.status, 400);
    let list = boss.get(base).await;
    assert_eq!(list.json["count"], 3);
    assert_eq!(list.json["total_amount"], 29);
    assert_eq!(list.json["billable_amount"], 24);

    for bad in [
        json!({"name": "Bad", "unit_price": -1}),
        json!({"name": "Bad", "unit_price": 1, "quantity": 0}),
        json!({"name": "Bad", "unit_price": 1, "category": "food"}),
        json!({"name": "", "unit_price": 1}),
    ] {
        assert_eq!(boss.post(base, bad).await.status, 400);
    }

    let edited = boss
        .put(
            &format!("{base}/{good_id}"),
            json!({"name": "Cable 2", "quantity": 3, "unit_price": 10}),
        )
        .await;
    assert_eq!(edited.status, 200, "{}", edited.json);
    assert_eq!(edited.json["good"]["total_amount"], 30);

    let denied = other.delete(&format!("{base}/{good_id}")).await;
    assert_eq!(denied.status, 403);

    sql(
        &app,
        format!(
            "INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('INV-G', 'Acme', 1, '2026-03-01', '2026-03-31', 'sent', 1, '{NOW}', '{NOW}');
             UPDATE extra_goods SET invoice_id = last_insert_rowid() WHERE id = {good_id};"
        ),
    )
    .await;
    let locked_update = boss
        .put(&format!("{base}/{good_id}"), json!({"unit_price": 5}))
        .await;
    assert_eq!(locked_update.status, 400);
    assert_eq!(locked_update.json["code"], "good_invoiced");
    let refused = boss.delete(&format!("{base}/{good_id}")).await;
    assert_eq!(refused.status, 400);
    let free_id = free.json["good"]["id"].as_i64().unwrap();
    assert_eq!(boss.delete(&format!("{base}/{free_id}")).await.status, 200);
}

#[tokio::test]
async fn rate_overrides_follow_their_rules() {
    let (app, _) = world().await;
    let boss = app.admin().await;
    let other = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let base = "/api/v1/projects/1/rate-overrides";

    let empty = boss.get(base).await;
    assert_eq!(empty.status, 200);
    assert!(empty.json["rate_overrides"].as_array().unwrap().is_empty());

    let made = boss
        .post(
            base,
            json!({"user_id": other.user_id, "hourly_rate": 120.5, "effective_from": "2024-01-01", "effective_to": "2024-06-30"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["rate_override"]["hourly_rate"], 120.5);
    let override_id = made.json["rate_override"]["id"].as_i64().unwrap();

    let got = boss
        .get(&format!("/api/v1/rate-overrides/{override_id}"))
        .await;
    assert_eq!(got.status, 200);
    assert_eq!(got.json["rate_override"]["username"], other.username);

    let patched = boss
        .patch(
            &format!("/api/v1/rate-overrides/{override_id}"),
            json!({"hourly_rate": 130}),
        )
        .await;
    assert_eq!(patched.status, 200);
    assert_eq!(patched.json["rate_override"]["hourly_rate"], 130);

    // Overlapping project overrides are taken; the one that starts latest wins on a day.
    let overlap = boss
        .post(
            base,
            json!({"user_id": other.user_id, "hourly_rate": 110, "effective_from": "2024-06-01", "effective_to": "2024-12-31"}),
        )
        .await;
    assert_eq!(overlap.status, 201, "{}", overlap.json);
    let on_day = |user_id: i64, day: &str| {
        let app = &app;
        let day = twb_core::Date::parse(day).unwrap();
        let query = twb_prices::PriceQuery {
            user_id,
            project_id: Some(1),
            client_id: Some(1),
            task_id: None,
            work_date: day,
        };
        async move {
            app.read(move |r| twb_prices::price_for(r, &query))
                .await
                .rate
                .map(|r| r.to_string())
        }
    };
    assert_eq!(
        on_day(other.user_id, "2024-06-15").await.as_deref(),
        Some("110")
    );
    assert_eq!(
        on_day(other.user_id, "2024-05-15").await.as_deref(),
        Some("130")
    );
    let next = boss
        .post(
            base,
            json!({"user_id": other.user_id, "hourly_rate": 111, "effective_from": "2024-07-01", "effective_to": "2024-12-31"}),
        )
        .await;
    assert_eq!(next.status, 201, "{}", next.json);
    assert_eq!(
        on_day(other.user_id, "2024-07-15").await.as_deref(),
        Some("111")
    );

    let negative = boss.post(base, json!({"hourly_rate": -5})).await;
    assert_eq!(negative.status, 400);
    assert!(negative.json["fields"]["hourly_rate"].as_str().is_some());
    let inverted = boss
        .post(
            base,
            json!({"hourly_rate": 80, "effective_from": "2024-06-01", "effective_to": "2024-01-01"}),
        )
        .await;
    assert_eq!(inverted.status, 400);
    assert!(inverted.json["fields"]["effective_to"].as_str().is_some());

    let wide = boss
        .post(
            base,
            json!({"hourly_rate": 90, "user_id": null, "effective_from": "2023-01-01"}),
        )
        .await;
    assert_eq!(wide.status, 201);
    assert_eq!(wide.json["rate_override"]["user_id"], Value::Null);
    let wide_id = wide.json["rate_override"]["id"].as_i64().unwrap();
    let cleared = boss
        .patch(
            &format!("/api/v1/rate-overrides/{wide_id}"),
            json!({"effective_from": null}),
        )
        .await;
    assert_eq!(cleared.status, 200, "{}", cleared.json);
    assert_eq!(cleared.json["rate_override"]["effective_from"], Value::Null);

    // A line can go back to "everybody".
    sql(
        &app,
        format!(
            "INSERT INTO projects (id, name, client_id, billable, is_fixed_fee, status, budget_threshold_percent, created_at, updated_at)
             VALUES (2, 'Second', 1, 1, 0, 'active', 80, '{NOW}', '{NOW}')"
        ),
    )
    .await;
    let own_line = boss
        .post(
            "/api/v1/projects/2/rate-overrides",
            json!({"user_id": other.user_id, "hourly_rate": 50}),
        )
        .await;
    assert_eq!(own_line.status, 201, "{}", own_line.json);
    let line_id = own_line.json["rate_override"]["id"].as_i64().unwrap();
    let everybody = boss
        .patch(
            &format!("/api/v1/rate-overrides/{line_id}"),
            json!({"user_id": null}),
        )
        .await;
    assert_eq!(everybody.status, 200, "{}", everybody.json);
    assert_eq!(everybody.json["rate_override"]["user_id"], Value::Null);

    let denied = other.post(base, json!({"hourly_rate": 100})).await;
    assert_eq!(denied.status, 403);
    let read_only = app.api_key(&boss, &["read:projects"]).await;
    assert_eq!(
        read_only
            .post(base, json!({"hourly_rate": 100}))
            .await
            .status,
        403
    );

    let removed = boss
        .delete(&format!("/api/v1/rate-overrides/{override_id}"))
        .await;
    assert_eq!(removed.status, 200);
    assert_eq!(
        boss.get(&format!("/api/v1/rate-overrides/{override_id}"))
            .await
            .status,
        404
    );
}

async fn entry(app: &TestApp, user: i64, seconds: i64, rate: &str, billable: bool) -> i64 {
    let rate = twb_core::Dec4::parse(rate).unwrap();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, work_date, start_time, end_time, duration_seconds,
                 billable, billable_rate, created_at, updated_at)
             VALUES (?1, 1, '2026-03-04', ?2, ?2, ?3, ?4, ?5, ?2, ?2)",
            twb_core::rusqlite::params![user, now, seconds, billable, rate],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

#[tokio::test]
async fn reprice_unbilled_changes_only_unbilled_entries() {
    let (app, ann) = world().await;
    let boss = app.admin().await;
    let member = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    sql(
        &app,
        "UPDATE projects SET hourly_rate = 1000000 WHERE id = 1".into(),
    )
    .await;

    let first = entry(&app, ann, 3600, "50", true).await;
    let second = entry(&app, ann, 7200, "50", true).await;
    let non_billable = entry(&app, ann, 3600, "50", false).await;
    let paid = entry(&app, ann, 3600, "50", true).await;
    let on_draft = entry(&app, ann, 3600, "50", true).await;
    sql(
        &app,
        format!(
            "UPDATE time_entries SET paid = 1 WHERE id = {paid};
             INSERT INTO invoices (invoice_number, client_name, client_id, issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('DRAFT-1', 'Acme', 1, '2026-03-01', '2026-03-31', 'draft', 1, '{NOW}', '{NOW}');
             INSERT INTO invoice_time_links (time_entry_id, invoice_id, hours, created_at)
             VALUES ({on_draft}, (SELECT max(id) FROM invoices), 10000, '{NOW}');"
        ),
    )
    .await;

    let denied = member.get("/api/v1/projects/1/reprice-unbilled").await;
    assert_eq!(denied.status, 403);
    let denied_post = member
        .post("/api/v1/projects/1/reprice-unbilled", json!({}))
        .await;
    assert_eq!(denied_post.status, 403);

    let preview = boss.get("/api/v1/projects/1/reprice-unbilled").await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["changed"], 3);
    assert_eq!(preview.json["skipped_billed"], 2);
    assert_eq!(preview.json["old_amount"], 150);
    assert_eq!(preview.json["new_amount"], 300);
    let unchanged: Option<twb_core::Dec4> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT billable_rate FROM time_entries WHERE id = ?1",
                [first],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(unchanged, Some(m("50")));

    let applied = boss
        .post("/api/v1/projects/1/reprice-unbilled", json!({}))
        .await;
    assert_eq!(applied.status, 200, "{}", applied.json);
    assert_eq!(applied.json["changed"], 3);
    let rate_of = |id: i64| {
        let app = &app;
        async move {
            app.read(move |r| {
                Ok(r.query_row(
                    "SELECT billable_rate FROM time_entries WHERE id = ?1",
                    [id],
                    |x| x.get::<_, Option<twb_core::Dec4>>(0),
                )?)
            })
            .await
        }
    };
    assert_eq!(rate_of(first).await, Some(m("100")));
    assert_eq!(rate_of(second).await, Some(m("100")));
    assert_eq!(rate_of(non_billable).await, Some(m("100")));
    assert_eq!(rate_of(paid).await, Some(m("50")));
    assert_eq!(rate_of(on_draft).await, Some(m("50")));

    let again = boss
        .post("/api/v1/projects/1/reprice-unbilled", json!({}))
        .await;
    assert_eq!(again.json["changed"], 0);
}

#[tokio::test]
async fn a_tasks_rate_is_used_when_no_override_applies() {
    let (app, ann) = world().await;
    let boss = app.admin().await;
    let admin_id = boss.user_id;
    sql(
        &app,
        "UPDATE projects SET hourly_rate = 600000 WHERE id = 1; UPDATE tasks SET hourly_rate = 1200000 WHERE id = 1;"
            .into(),
    )
    .await;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time, duration_seconds,
                 billable, created_at, updated_at)
             VALUES (?1, 1, 1, '2026-03-04', ?2, ?2, 3600, 1, ?2, ?2)",
            twb_core::rusqlite::params![admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let preview = boss.get("/api/v1/projects/1/reprice-unbilled").await;
    assert_eq!(preview.status, 200, "{}", preview.json);
    assert_eq!(preview.json["new_amount"], 120);

    // An override for the person wins over the task's rate.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time, duration_seconds,
                 billable, created_at, updated_at)
             VALUES (?1, 1, 1, '2026-03-04', ?2, ?2, 3600, 1, ?2, ?2)",
            twb_core::rusqlite::params![ann, now],
        )?;
        tx.execute(
            "INSERT INTO rate_overrides (project_id, user_id, hourly_rate, effective_from, created_at, updated_at)
             VALUES (1, ?1, 1500000, '2026-01-01', ?2, ?2)",
            twb_core::rusqlite::params![ann, now],
        )?;
        Ok(())
    })
    .await;
    let preview = boss.get("/api/v1/projects/1/reprice-unbilled").await;
    assert_eq!(preview.json["new_amount"], 270); // 120 + 150
}

#[tokio::test]
async fn a_read_only_person_cannot_add_or_change_project_and_recurring_costs() {
    let (app, _) = world().await;
    category(&app).await;
    let boss = app.admin().await;
    // Can see the project, cannot edit it.
    let reader = app
        .with_permissions(&["view_projects", "view_clients"])
        .await;
    let cost = reader
        .post(
            COSTS,
            json!({"description": "Taxi", "category_id": 1, "amount": 25, "cost_date": "2026-03-02"}),
        )
        .await;
    assert_eq!(cost.status, 403, "{}", cost.json);
    let recurring_body = json!({
        "description": "Hosting",
        "category_id": 1,
        "amount": 20,
        "frequency": "monthly",
        "next_run_date": "2026-03-01"
    });
    let recurring = reader
        .post("/api/v1/projects/1/recurring-costs", recurring_body.clone())
        .await;
    assert_eq!(recurring.status, 403, "{}", recurring.json);
    assert_eq!(
        value::<i64>(&app, "SELECT count(*) FROM project_costs".into()).await,
        0_i64
    );
    assert_eq!(
        value::<i64>(&app, "SELECT count(*) FROM recurring_project_costs".into()).await,
        0_i64
    );

    // An existing template of the project: the reader cannot change, generate or delete it.
    let made = boss
        .post("/api/v1/projects/1/recurring-costs", recurring_body)
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let rid = made.json["recurring_cost"]["id"].as_i64().unwrap();
    assert_eq!(
        reader
            .patch(
                &format!("/api/v1/recurring-costs/{rid}"),
                json!({"amount": 30})
            )
            .await
            .status,
        403
    );
    assert_eq!(
        reader
            .post(
                &format!("/api/v1/projects/1/recurring-costs/{rid}/generate-now"),
                json!({}),
            )
            .await
            .status,
        403
    );
    assert_eq!(
        reader
            .delete(&format!("/api/v1/recurring-costs/{rid}"))
            .await
            .status,
        403
    );
    // A person who may edit the project (not the creator) may change the template, as the old API did.
    let editor = app
        .with_permissions(&["view_projects", "view_clients", "edit_projects"])
        .await;
    let changed = editor
        .patch(
            &format!("/api/v1/recurring-costs/{rid}"),
            json!({"amount": 30}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
}

#[tokio::test]
async fn cost_category_lookup_ignores_case_outside_a_to_z() {
    let (app, ann) = world().await;
    sql(
        &app,
        format!(
            "INSERT INTO project_costs (project_id, user_id, description, category, amount, currency_code, billable, invoiced, cost_date, created_at, updated_at)
             VALUES (1, {ann}, 'Coffee', 'CAFÉ', 100000, 'EUR', 1, 0, '2026-03-02', '{NOW}', '{NOW}');
             INSERT INTO expense_categories (id, name, code, is_active, requires_receipt, requires_approval, created_at, updated_at)
             VALUES (2, 'CAFÉ', '', 1, 0, 0, '{NOW}', '{NOW}');"
        ),
    )
    .await;
    let boss = app.admin().await;
    let list = boss
        .get("/api/v1/projects/1/costs?category=caf%C3%A9")
        .await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["count"], 1, "{}", list.json);
    // A category typed in another case finds the linked category too.
    let made = boss
        .post(
            COSTS,
            json!({"description": "Lunch", "category": "café", "amount": 5, "cost_date": "2026-03-03"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    assert_eq!(made.json["cost"]["category_id"], 2, "{}", made.json);
    assert_eq!(made.json["cost"]["category"], "café");
}

#[tokio::test]
async fn a_person_without_see_prices_saves_other_fields_of_goods_fees_and_rates_without_a_price() {
    let (app, _) = world().await;
    let maker = app
        .with_permissions(&["view_projects", "edit_projects", "view_clients"])
        .await;
    let uid = maker.user_id;
    sql(
        &app,
        format!(
            "UPDATE projects SET is_fixed_fee = 1, created_by = {uid} WHERE id = 1;
             INSERT INTO extra_goods (id, project_id, name, category, quantity, unit_price, total_amount, currency_code, billable, created_by, created_at, updated_at)
             VALUES (1, 1, 'Paper', 'other', 20000, 50000, 100000, 'EUR', 1, {uid}, '{NOW}', '{NOW}');
             INSERT INTO project_fees (id, project_id, name, fee_date, amount, created_by, created_at)
             VALUES (1, 1, 'Setup', '2026-03-10', 25000, {uid}, '{NOW}');
             INSERT INTO rate_overrides (id, project_id, user_id, hourly_rate, effective_from, created_at, updated_at)
             VALUES (1, 1, NULL, 900000, '2026-01-01', '{NOW}', '{NOW}');"
        ),
    )
    .await;

    // The price fields are hidden from this person.
    let goods = maker.get("/api/v1/projects/1/goods").await;
    assert_eq!(goods.status, 200, "{}", goods.json);
    assert_eq!(goods.json["goods"][0]["unit_price"], Value::Null);
    let rates = maker.get("/api/v1/projects/1/rate-overrides").await;
    assert_eq!(rates.status, 200, "{}", rates.json);
    assert_eq!(rates.json["rate_overrides"][0]["hourly_rate"], Value::Null);

    // A good keeps its unit price; the new quantity changes only the total.
    let good = maker
        .put(
            "/api/v1/projects/1/goods/1",
            json!({"name": "Paper 2", "quantity": 3, "unit_price": null}),
        )
        .await;
    assert_eq!(good.status, 200, "{}", good.json);
    assert_eq!(good.json["good"]["name"], "Paper 2");
    let (price, total): (i64, i64) = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT unit_price, total_amount FROM extra_goods WHERE id = 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert_eq!((price, total), (50000, 150000));

    // A fee keeps its amount when the amount is null or empty.
    let fee = maker
        .put(
            "/api/v1/projects/1/fees/1",
            json!({"name": "Setup 2", "fee_date": "2026-03-11", "amount": null}),
        )
        .await;
    assert_eq!(fee.status, 200, "{}", fee.json);
    assert_eq!(fee.json["fee"]["name"], "Setup 2");
    let blank = maker
        .put(
            "/api/v1/projects/1/fees/1",
            json!({"name": "Setup 3", "fee_date": "2026-03-12", "amount": ""}),
        )
        .await;
    assert_eq!(blank.status, 200, "{}", blank.json);
    let amount: i64 = value(&app, "SELECT amount FROM project_fees WHERE id = 1".into()).await;
    assert_eq!(amount, 25000);

    // A rate keeps its hourly rate and takes the new end date.
    let rate = maker
        .patch(
            "/api/v1/rate-overrides/1",
            json!({"hourly_rate": null, "effective_to": "2026-12-31"}),
        )
        .await;
    assert_eq!(rate.status, 200, "{}", rate.json);
    let rate_now: i64 = value(
        &app,
        "SELECT hourly_rate FROM rate_overrides WHERE id = 1".into(),
    )
    .await;
    assert_eq!(rate_now, 900000);
    let end: Option<String> = value(
        &app,
        "SELECT effective_to FROM rate_overrides WHERE id = 1".into(),
    )
    .await;
    assert_eq!(end.as_deref(), Some("2026-12-31"));
}
