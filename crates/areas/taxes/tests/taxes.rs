//! The doors of the tax rules, and which rate applies.

use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};
use twb_core::{Date, Dec4};
use twb_taxes::store;

async fn app() -> TestApp {
    TestApp::new(vec![twb_taxes::area()]).await
}

async fn new_rule(admin: &Client, body: Value) -> i64 {
    let reply = admin.post("/api/v1/tax-rules", body).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    assert_eq!(reply.json["message"], "Tax rule created successfully");
    reply.json["tax_rule"]["id"].as_i64().unwrap()
}

/// A client (id 1) with a project (id 1).
async fn seed(app: &TestApp) {
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, created_at, updated_at, custom_fields)
             VALUES (1, 'Acme', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        tx.execute(
            "INSERT INTO projects (id, name, client_id, created_at, updated_at)
             VALUES (1, 'Lease', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn an_admin_makes_lists_changes_and_deletes_a_tax_rule() {
    let app = app().await;
    seed(&app).await;
    let admin = app.admin().await;
    let first = new_rule(&admin, json!({"name": "Sales tax", "rate_percent": "8,875", "country": "US", "region": "NY", "tax_code": "ST"})).await;
    app.set_now("2026-03-05T10:00:00Z");
    let second = new_rule(
        &admin,
        json!({"name": " VAT ", "rate_percent": 21, "client_id": 1, "project_id": "1", "compound": "1", "inclusive": false,
               "start_date": "2026-01-01", "end_date": "2026-12-31"}),
    )
    .await;

    let list = admin.get("/api/v1/tax-rules").await.json;
    assert_eq!(list["total"], 2);
    let rules = list["tax_rules"].as_array().unwrap();
    assert_eq!(rules[0]["id"], second, "newest first");
    assert_eq!(rules[0]["name"], "VAT");
    assert_eq!(rules[0]["client_name"], "Acme");
    assert_eq!(rules[0]["project_name"], "Lease");
    assert_eq!(rules[0]["compound"], true);
    assert_eq!(rules[0]["active"], true);
    assert_eq!(rules[1]["rate_percent"], 8.875);
    assert_eq!(rules[1]["region"], "NY");

    let reply = admin
        .patch(
            &format!("/api/v1/tax-rules/{second}"),
            json!({"rate_percent": "19", "client_id": null, "end_date": ""}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let rule = admin.get(&format!("/api/v1/tax-rules/{second}")).await.json;
    assert_eq!(rule["rate_percent"], 19);
    assert_eq!(rule["client_id"], Value::Null);
    assert_eq!(rule["end_date"], Value::Null);
    assert_eq!(
        rule["start_date"], "2026-01-01",
        "a key that was not sent stays"
    );

    let reply = admin
        .put(
            &format!("/api/v1/tax-rules/{second}"),
            json!({"active": false}),
        )
        .await;
    assert_eq!(reply.json["message"], "Tax rule updated successfully");
    let reply = admin.delete(&format!("/api/v1/tax-rules/{first}")).await;
    assert_eq!(reply.json["message"], "Tax rule deleted successfully");
    assert_eq!(admin.get("/api/v1/tax-rules").await.json["total"], 1);
    assert_eq!(
        admin
            .get(&format!("/api/v1/tax-rules/{first}"))
            .await
            .status,
        404
    );
    assert_eq!(
        admin
            .delete(&format!("/api/v1/tax-rules/{first}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn a_wrong_tax_rule_is_refused_and_changes_nothing() {
    let app = app().await;
    let admin = app.admin().await;
    let reply = admin.post("/api/v1/tax-rules", json!({})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "Missing required fields: name, rate_percent"
    );
    for body in [
        json!({"name": "x", "rate_percent": "abc"}),
        json!({"name": "x", "rate_percent": 101}),
        json!({"name": "x", "rate_percent": 5, "compound": "maybe"}),
        json!({"name": "x", "rate_percent": 5, "start_date": "31/12/2026"}),
        json!({"name": "x", "rate_percent": 5, "client_id": 99}),
        json!({"name": "x", "rate_percent": 5, "start_date": "2026-02-01", "end_date": "2026-01-01"}),
    ] {
        let reply = admin.post("/api/v1/tax-rules", body.clone()).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.text());
    }
    let id = new_rule(&admin, json!({"name": "Zero", "rate_percent": 0})).await;
    let reply = admin
        .patch(
            &format!("/api/v1/tax-rules/{id}"),
            json!({"name": "  ", "rate_percent": 7}),
        )
        .await;
    assert_eq!(reply.status, 400);
    let rule = admin.get(&format!("/api/v1/tax-rules/{id}")).await.json;
    assert_eq!(
        (rule["name"].clone(), rule["rate_percent"].clone()),
        (json!("Zero"), json!(0))
    );
}

#[tokio::test]
async fn only_an_admin_or_an_admin_key_may_see_or_change_tax_rules() {
    let app = app().await;
    let admin = app.admin().await;
    let id = new_rule(&admin, json!({"name": "VAT", "rate_percent": 21})).await;
    let one = format!("/api/v1/tax-rules/{id}");
    for person in [app.member().await, app.manager().await] {
        assert_eq!(person.get("/api/v1/tax-rules").await.status, 403);
        assert_eq!(person.get(&one).await.status, 403);
        assert_eq!(person.get("/api/v1/tax-rules/choices").await.status, 403);
        assert_eq!(
            person
                .post("/api/v1/tax-rules", json!({"name": "x", "rate_percent": 1}))
                .await
                .status,
            403
        );
        assert_eq!(
            person.patch(&one, json!({"rate_percent": 1})).await.status,
            403
        );
        assert_eq!(person.delete(&one).await.status, 403);
    }
    assert_eq!(app.anonymous().get("/api/v1/tax-rules").await.status, 401);
    let key = app.api_key(&admin, &["admin:all"]).await;
    assert_eq!(key.get("/api/v1/tax-rules").await.status, 200);
    let weak = app.api_key(&admin, &["read:invoices"]).await;
    assert_eq!(weak.get("/api/v1/tax-rules").await.status, 403);
    assert_eq!(admin.get(&one).await.json["rate_percent"], 21);
}

#[tokio::test]
async fn the_choices_of_a_rule_are_the_clients_and_projects() {
    let app = app().await;
    seed(&app).await;
    let reply = app
        .admin()
        .await
        .get("/api/v1/tax-rules/choices")
        .await
        .json;
    assert_eq!(reply["clients"], json!([{"id": 1, "name": "Acme"}]));
    assert_eq!(reply["projects"], json!([{"id": 1, "name": "Lease"}]));
}

async fn rate_on(app: &TestApp, project: Option<i64>, day: &'static str) -> Dec4 {
    app.read(move |r| store::default_rate(r, project, Date::parse(day)?))
        .await
}

#[tokio::test]
async fn a_rule_of_the_project_wins_then_the_client_then_the_custom_fields() {
    let app = app().await;
    seed(&app).await;
    let admin = app.admin().await;
    let d = |t: &str| Dec4::parse(t).unwrap();
    let day = "2026-03-04";
    assert_eq!(rate_on(&app, Some(1), day).await, Dec4::ZERO);
    assert_eq!(rate_on(&app, None, day).await, Dec4::ZERO);

    let set = |table: &'static str, json: &'static str| {
        let app = &app;
        async move {
            app.write(move |tx| {
                tx.execute(
                    &format!("UPDATE {table} SET custom_fields = ?1 WHERE id = 1"),
                    [json],
                )?;
                Ok(())
            })
            .await;
        }
    };
    set("clients", r#"{"default_tax_rate": "6"}"#).await;
    assert_eq!(rate_on(&app, Some(1), day).await, d("6"));
    set("projects", r#"{"tax_rate": 7.5}"#).await;
    assert_eq!(rate_on(&app, Some(1), day).await, d("7.5"));

    new_rule(
        &admin,
        json!({"name": "client", "rate_percent": 9, "client_id": 1}),
    )
    .await;
    assert_eq!(rate_on(&app, Some(1), day).await, d("9"));
    new_rule(&admin, json!({"name": "project low", "rate_percent": 12, "project_id": 1, "start_date": "2026-03-01"})).await;
    new_rule(&admin, json!({"name": "project high", "rate_percent": 21, "project_id": 1, "end_date": "2026-03-31"})).await;
    new_rule(
        &admin,
        json!({"name": "off", "rate_percent": 99, "project_id": 1, "active": false}),
    )
    .await;
    assert_eq!(
        rate_on(&app, Some(1), day).await,
        d("21"),
        "of two the highest"
    );
    assert_eq!(
        rate_on(&app, Some(1), "2026-04-01").await,
        d("12"),
        "the higher rule has ended"
    );
    assert_eq!(rate_on(&app, Some(1), "2026-02-28").await, d("21"));

    let of_client = app
        .read(|r| store::rule_rate(r, None, Some(1), Date::parse("2026-03-04")?))
        .await;
    assert_eq!(
        of_client,
        Some(d("9")),
        "a bill without a project takes the rule of the client"
    );
}
