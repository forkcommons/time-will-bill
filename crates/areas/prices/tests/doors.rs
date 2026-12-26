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
async fn members_log_costs_but_see_no_amounts_and_change_only_their_own() {
    let (app, _) = world().await;
    category(&app).await;
    let (boss, ann) = (app.admin().await, app.member().await);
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
    assert_eq!(mine.json["cost"]["amount"], Value::Null);
    let list = ann.get(COSTS).await.json;
    assert_eq!(
        (&list["total_costs"], &list["costs"][0]["amount"]),
        (&Value::Null, &Value::Null)
    );
    // The amount that is hidden stays when the person changes something else of their own cost.
    let own = format!("/api/v1/project-costs/{}", mine.json["cost"]["id"]);
    assert_eq!(ann.put(&own, json!({"notes": "receipt"})).await.status, 200);
    assert_eq!(boss.get(&own).await.json["cost"]["amount"], json!(10));
    let other = format!("/api/v1/project-costs/{theirs}");
    assert_eq!(ann.put(&other, json!({"notes": "x"})).await.status, 403);
    assert_eq!(ann.delete(&other).await.status, 403);
    assert_eq!(app.anonymous().get(COSTS).await.status, 401);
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
