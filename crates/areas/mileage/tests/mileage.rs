use twb_core::Dec4;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const MILEAGE: &str = "/api/v1/mileage";
const PER_DIEM: &str = "/api/v1/per-diems";
const RATES: &str = "/api/v1/per-diem-rates";

async fn app() -> TestApp {
    // The expenses area brings the events of the expenses that mileage makes.
    TestApp::new(vec![twb_mileage::area(), twb_expenses::area()]).await
}

/// A client and a project in the database (the clients and projects areas are not loaded in
/// these tests).
async fn client_project(app: &TestApp, name: &str) -> (i64, i64) {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, status, created_at, updated_at) VALUES (?1, 'active', ?2, ?2)",
            twb_core::rusqlite::params![name, now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, status, created_at, updated_at) VALUES (?1, ?2, 'active', ?3, ?3)",
            twb_core::rusqlite::params![format!("{name} project"), client_id, now],
        )?;
        let project_id = tx.last_insert_rowid();
        Ok((client_id, project_id))
    })
    .await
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

async fn create_rate(who: &Client, body: Value) -> i64 {
    let reply = who.post(RATES, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["rate"]["id"].as_i64().unwrap()
}

async fn create_per_diem(who: &Client, body: Value) -> i64 {
    let reply = who.post(PER_DIEM, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["per_diem"]["id"].as_i64().unwrap()
}

fn brussels_rate() -> Value {
    json!({
        "country": "BE",
        "city": "Brussels",
        "full_day_rate": "50",
        "half_day_rate": "25",
        "breakfast_rate": "5.5",
        "lunch_rate": "10",
        "dinner_rate": "30",
        "currency_code": "EUR",
        "effective_from": "2026-01-01"
    })
}

#[tokio::test]
async fn mileage_calculates_amount_miles_and_round_trip() {
    let app = app().await;
    let ann = app.manager().await;
    let (client_id, project_id) = client_project(&app, "Acme").await;

    let reply = ann
        .post(
            MILEAGE,
            json!({
                "trip_date": "2026-03-02",
                "purpose": "Site visit",
                "start_location": "Office",
                "end_location": "Site",
                "distance_km": "12.345",
                "rate_per_km": "0.355",
                "is_round_trip": true,
                "project_id": project_id,
                "client_id": client_id,
                "notes": "  first trip  "
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let entry = &reply.json["mileage"];
    assert_eq!(entry["calculated_amount"], json!(4.38));
    assert_eq!(entry["total_amount"], json!(8.76));
    // The old column kept distance to two decimals: 12.35 km each way.
    assert_eq!(entry["total_distance_km"], json!(24.7));
    assert_eq!(entry["distance_miles"], json!(7.67));
    assert_eq!(entry["status"], "pending");
    assert_eq!(entry["notes"], "first trip");
    assert_eq!(entry["project"], "Acme project");
    assert_eq!(entry["client"], "Acme");
    let id = entry["id"].as_i64().unwrap();

    let got = ann.get(&format!("{MILEAGE}/{id}")).await;
    assert_eq!(got.status, 200);
    assert_eq!(got.json["mileage"]["id"], id);

    // A currency with no decimals: 10 x 30 = 300.
    let yen = ann
        .post(
            MILEAGE,
            json!({
                "trip_date": "2026-03-03",
                "purpose": "Yen trip",
                "start_location": "A",
                "end_location": "B",
                "distance_km": "10",
                "rate_per_km": "30",
                "currency_code": "JPY"
            }),
        )
        .await;
    assert_eq!(yen.status, 201, "{}", yen.json);
    assert_eq!(yen.json["mileage"]["calculated_amount"], json!(300));
    assert_eq!(yen.json["mileage"]["total_amount"], json!(300));
    assert_eq!(yen.json["mileage"]["distance_miles"], json!(6.21));

    let list = ann.get(&format!("{MILEAGE}?status=pending&q=Site")).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["mileage"], list.json["items"]);
    assert_eq!(list.json["pagination"]["total"], 1);
    assert_eq!(list.json["pagination"]["page"], 1);
    assert_eq!(list.json["pagination"]["has_next"], false);

    let rates = ann.get(&format!("{MILEAGE}/default-rates")).await;
    assert_eq!(rates.status, 200);
    assert_eq!(rates.json["car"]["km"], json!(0.3));
    assert_eq!(rates.json["truck"]["mile"], json!(0.64));
}

#[tokio::test]
async fn mileage_can_make_an_expense_on_creation() {
    let app = app().await;
    let ann = app.manager().await;
    let (_, project_id) = client_project(&app, "Acme").await;
    let reply = ann
        .post(
            MILEAGE,
            json!({
                "trip_date": "2026-03-02",
                "purpose": "Site visit",
                "start_location": "Office",
                "end_location": "Site",
                "distance_km": "10.5",
                "rate_per_km": "0.30",
                "is_round_trip": true,
                "project_id": project_id,
                "create_expense": true
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let entry = &reply.json["mileage"];
    assert_eq!(entry["expense_title"], "Mileage: Office to Site");
    assert_eq!(entry["expense_amount"], json!(6.3));
    assert_eq!(entry["expense_total"], json!(6.3));
    let expense_id = entry["expense_id"].as_i64().unwrap();
    let stored: (i64, String, String, Dec4, String, bool) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT user_id, title, category, amount, status, billable FROM expenses WHERE id = ?1",
                [expense_id],
                |x| {
                    Ok((
                        x.get(0)?,
                        x.get(1)?,
                        x.get(2)?,
                        x.get(3)?,
                        x.get(4)?,
                        x.get(5)?,
                    ))
                },
            )?)
        })
        .await;
    assert_eq!(stored.0, ann.user_id);
    assert_eq!(stored.1, "Mileage: Office to Site");
    assert_eq!(stored.2, "travel");
    assert_eq!(stored.3, Dec4::parse("6.30").unwrap());
    assert_eq!(stored.4, "pending");
    // A mileage expense is meant to go on a bill (compare item 4).
    assert!(stored.5, "the mileage expense must be billable");
    // The expense was made through the expenses area: its own event and log entry are there.
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "expense.created" && payload["id"] == json!(expense_id)),
        "{events:?}"
    );
}

#[tokio::test]
async fn a_wrong_mileage_input_is_refused() {
    let app = app().await;
    let ann = app.member().await;
    let reply = ann.post(MILEAGE, json!({"purpose": "No date"})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["code"], "validation_error");
    assert!(reply.json["fields"]["trip_date"].is_string());
    assert!(reply.json["fields"]["distance_km"].is_string());

    let mut body = mileage_body();
    body["trip_date"] = json!("02/03/2026");
    let reply = ann.post(MILEAGE, body).await;
    assert_eq!(reply.status, 400);
    assert!(reply.json["fields"]["trip_date"].is_string());

    let mut body = mileage_body();
    body["distance_km"] = json!("ten");
    let reply = ann.post(MILEAGE, body).await;
    assert_eq!(reply.status, 400);
    assert!(reply.json["fields"]["distance_km"].is_string());

    let mut body = mileage_body();
    body["project_id"] = json!(9999);
    let reply = ann.post(MILEAGE, body).await;
    assert_eq!(reply.status, 400);
    assert!(reply.json["fields"]["project_id"].is_string());

    // A claim with the end before the start.
    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Backwards",
                "start_date": "2026-03-05",
                "end_date": "2026-03-01",
                "country": "BE"
            }),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(reply.json["fields"]["end_date"].is_string());

    // A bad time and a bad status on an update.
    let id = create_mileage(&ann, mileage_body()).await;
    let reply = ann
        .put(&format!("{MILEAGE}/{id}"), json!({"status": "lost"}))
        .await;
    assert_eq!(reply.status, 400);
    assert!(reply.json["fields"]["status"].is_string());
    let reply = ann
        .put(&format!("{PER_DIEM}/9999"), json!({"trip_purpose": "x"}))
        .await;
    assert_eq!(reply.status, 404);
}

#[tokio::test]
async fn mileage_permissions_own_row_and_admin_approval() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let admin = app.admin().await;
    let id = create_mileage(&ann, mileage_body()).await;

    // Another person may not see or change the row: 404.
    let reply = bob.get(&format!("{MILEAGE}/{id}")).await;
    assert_eq!(reply.status, 404);
    let reply = bob
        .put(&format!("{MILEAGE}/{id}"), json!({"purpose": "Mine now"}))
        .await;
    assert_eq!(reply.status, 404);
    let reply = bob.post(&format!("{MILEAGE}/{id}/delete"), json!({})).await;
    assert_eq!(reply.status, 404);
    let list = bob.get(MILEAGE).await;
    assert_eq!(list.json["total"], 0);

    // Nobody signed in: 401.
    let reply = app.anonymous().get(MILEAGE).await;
    assert_eq!(reply.status, 401);

    // Only an admin approves or rejects.
    let reply = ann
        .post(&format!("{MILEAGE}/{id}/approve"), json!({}))
        .await;
    assert_eq!(reply.status, 403);
    let reply = ann
        .post(
            &format!("{MILEAGE}/{id}/reject"),
            json!({"rejection_reason": "No"}),
        )
        .await;
    assert_eq!(reply.status, 403);

    let reply = admin
        .post(
            &format!("{MILEAGE}/{id}/approve"),
            json!({"approval_notes": "Looks right"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["mileage"]["status"], "approved");
    assert_eq!(reply.json["mileage"]["approved_by"], json!(admin.user_id));
    assert!(reply.json["mileage"]["approved_at"].is_string());
    assert!(
        reply.json["mileage"]["notes"]
            .as_str()
            .unwrap()
            .contains("Approval notes: Looks right")
    );
    // Approved twice is refused.
    let reply = admin
        .post(&format!("{MILEAGE}/{id}/approve"), json!({}))
        .await;
    assert_eq!(reply.status, 409);
    // The owner cannot edit an approved entry; an admin can.
    let reply = ann
        .put(&format!("{MILEAGE}/{id}"), json!({"purpose": "Changed"}))
        .await;
    assert_eq!(reply.status, 409);
    let reply = admin
        .put(
            &format!("{MILEAGE}/{id}"),
            json!({"purpose": "Changed by admin"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["mileage"]["purpose"], "Changed by admin");

    // Reimburse only an approved entry.
    let pending = create_mileage(&ann, mileage_body()).await;
    let reply = admin
        .post(&format!("{MILEAGE}/{pending}/reimburse"), json!({}))
        .await;
    assert_eq!(reply.status, 409);
    let reply = admin
        .post(&format!("{MILEAGE}/{id}/reimburse"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["mileage"]["status"], "reimbursed");
    assert_eq!(reply.json["mileage"]["reimbursed"], true);

    // Reject needs a reason and only works while pending.
    let reply = admin
        .post(
            &format!("{MILEAGE}/{pending}/reject"),
            json!({"rejection_reason": "  "}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(reply.json["fields"]["rejection_reason"].is_string());
    let reply = admin
        .post(
            &format!("{MILEAGE}/{pending}/reject"),
            json!({"rejection_reason": "No receipt"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["mileage"]["status"], "rejected");
    assert_eq!(reply.json["mileage"]["rejection_reason"], "No receipt");

    // The old API DELETE rejects (it does not delete the row).
    let other = create_mileage(&ann, mileage_body()).await;
    let reply = ann.delete(&format!("{MILEAGE}/{other}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let reply = ann.get(&format!("{MILEAGE}/{other}")).await;
    assert_eq!(reply.json["mileage"]["status"], "rejected");
}

#[tokio::test]
async fn mileage_editing_bulk_actions_and_delete() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let admin = app.admin().await;
    let id = create_mileage(&ann, mileage_body()).await;

    let reply = ann
        .put(
            &format!("{MILEAGE}/{id}"),
            json!({"distance_km": "20", "rate_per_km": "0.5", "is_round_trip": true, "notes": null}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["mileage"]["calculated_amount"], json!(10));
    assert_eq!(reply.json["mileage"]["total_amount"], json!(20));
    assert_eq!(reply.json["mileage"]["total_distance_km"], json!(40));
    assert_eq!(reply.json["mileage"]["distance_miles"], json!(12.43));
    assert!(reply.json["mileage"]["notes"].is_null());

    let second = create_mileage(&ann, mileage_body()).await;
    let bobs = create_mileage(&bob, mileage_body()).await;
    // Only an admin may approve; the bulk door does what the single door does.
    let bulk = json!({"mileage_ids": [id, second, bobs], "status": "approved"});
    let reply = ann
        .post(&format!("{MILEAGE}/bulk-status"), bulk.clone())
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 0);
    assert_eq!(reply.json["skipped"], 3);
    let reply = admin.post(&format!("{MILEAGE}/bulk-status"), bulk).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 3);
    assert_eq!(reply.json["skipped"], 0);

    let reply = ann
        .post(
            &format!("{MILEAGE}/bulk-delete"),
            json!({"ids": [id, bobs]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 1);
    assert_eq!(reply.json["skipped"], 1);
    assert_eq!(ann.get(&format!("{MILEAGE}/{id}")).await.status, 404);
    assert_eq!(bob.get(&format!("{MILEAGE}/{bobs}")).await.status, 200);

    // The web delete door.
    let reply = ann
        .post(&format!("{MILEAGE}/{second}/delete"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(ann.get(&format!("{MILEAGE}/{second}")).await.status, 404);

    // An admin's bulk delete goes through all rows.
    let third = create_mileage(&ann, mileage_body()).await;
    let reply = admin
        .post(
            &format!("{MILEAGE}/bulk-delete"),
            json!({"mileage_ids": [third, bobs]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 2);
    assert_eq!(reply.json["skipped"], 0);
}

#[tokio::test]
async fn a_member_sees_their_own_mileage_money_and_not_another_persons() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.admin().await;
    let (_, project_id) = client_project(&app, "Acme").await;

    let reply = ann
        .post(
            MILEAGE,
            json!({
                "trip_date": "2026-03-02",
                "purpose": "Site visit",
                "start_location": "Office",
                "end_location": "Site",
                "distance_km": "10.5",
                "rate_per_km": "0.30",
                "project_id": project_id
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    // A person without see_prices sees the money they entered themselves.
    assert_eq!(reply.json["mileage"]["calculated_amount"], json!(3.15));
    assert_eq!(reply.json["mileage"]["rate_per_km"], json!(0.3));
    let id = reply.json["mileage"]["id"].as_i64().unwrap();
    assert_eq!(reply.json["mileage"]["distance_km"], json!(10.5));

    let list = ann.get(MILEAGE).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["items"][0]["calculated_amount"], json!(3.15));
    assert_eq!(list.json["items"][0]["total_amount"], json!(3.15));
    assert_eq!(list.json["items"][0]["rate_per_km"], json!(0.3));
    let one = ann.get(&format!("{MILEAGE}/{id}")).await;
    assert_eq!(one.status, 200);
    assert_eq!(one.json["mileage"]["total_amount"], json!(3.15));

    // The summary counts the own approved rows only.
    let summary = ann.get(&format!("{MILEAGE}/summary")).await;
    assert_eq!(summary.status, 200);
    assert_eq!(summary.json["total_amount"], json!(0));
    assert_eq!(summary.json["total_entries"], 1);
    let reply = boss
        .post(&format!("{MILEAGE}/{id}/approve"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let summary = ann.get(&format!("{MILEAGE}/summary")).await;
    assert_eq!(summary.json["total_amount"], json!(3.15));
    let boss_summary = boss.get(&format!("{MILEAGE}/summary")).await;
    assert_eq!(boss_summary.json["total_amount"], json!(3.15));

    // Another member does not see the row, the money, or the list total.
    assert_eq!(bob.get(&format!("{MILEAGE}/{id}")).await.status, 404);
    let bobs = bob.get(MILEAGE).await;
    assert_eq!(bobs.json["total"], 0);
    let bob_summary = bob.get(&format!("{MILEAGE}/summary")).await;
    assert_eq!(bob_summary.json["total_amount"], json!(0));

    // CSV export: the member's file has the rate and the amount of their own rows.
    let csv = ann.get(&format!("{MILEAGE}/export/csv")).await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    let header = text.lines().next().unwrap_or_default();
    assert!(header.contains("Distance (km)"), "{text}");
    assert!(header.contains("Rate per km"), "{text}");
    assert!(header.contains("Amount"), "{text}");
    assert!(text.contains("3.15"), "{text}");
    let bob_csv = bob.get(&format!("{MILEAGE}/export/csv")).await.text();
    assert!(!bob_csv.contains("Site visit"), "{bob_csv}");
    let boss_csv = boss.get(&format!("{MILEAGE}/export/csv")).await;
    let boss_header = boss_csv
        .text()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    assert!(boss_header.contains("Rate per km"), "{boss_header}");
    assert!(boss_header.contains("Amount"), "{boss_header}");

    // PDF export works for both; the member's own PDF shows the money.
    let pdf = ann.get(&format!("{MILEAGE}/export/pdf")).await;
    assert_eq!(pdf.status, 200);
    assert!(pdf.body.starts_with(b"%PDF"), "not a PDF");
    let boss_pdf = boss.get(&format!("{MILEAGE}/export/pdf")).await;
    assert_eq!(boss_pdf.status, 200);
    assert!(boss_pdf.body.starts_with(b"%PDF"));
}

#[tokio::test]
async fn mileage_api_keys_need_their_scope() {
    let app = app().await;
    let ann = app.manager().await;
    let read = app.api_key(&ann, &["read:mileage"]).await;
    let write = app.api_key(&ann, &["write:mileage"]).await;

    let reply = read.get(MILEAGE).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let reply = read.post(MILEAGE, mileage_body()).await;
    assert_eq!(reply.status, 403);

    let reply = write.post(MILEAGE, mileage_body()).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["mileage"]["id"].as_i64().unwrap();
    let reply = write.get(&format!("{MILEAGE}/{id}")).await;
    assert_eq!(reply.status, 403);
    let reply = read.get(&format!("{MILEAGE}/{id}")).await;
    assert_eq!(reply.status, 200);

    // The per diem API doors need read:per_diem / write:per_diem.
    let reply = read.get(PER_DIEM).await;
    assert_eq!(reply.status, 403);
    let pd_read = app.api_key(&ann, &["read:per_diem"]).await;
    let reply = pd_read.get(PER_DIEM).await;
    assert_eq!(reply.status, 200);
    // The rates list also needs the permission of the rates screen.
    let reply = pd_read.get(RATES).await;
    assert_eq!(reply.status, 403);
    let admin = app.admin().await;
    let rates_read = app.api_key(&admin, &["read:per_diem"]).await;
    let reply = rates_read.get(RATES).await;
    assert_eq!(reply.status, 200);
    let reply = pd_read.delete(&format!("{RATES}/1")).await;
    assert_eq!(reply.status, 403);
}

#[tokio::test]
async fn per_diem_rates_are_found_by_city_then_country() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;

    let brussels = create_rate(&admin, brussels_rate()).await;
    let belgium = create_rate(
        &admin,
        json!({
            "country": "BE",
            "full_day_rate": "50",
            "half_day_rate": "25",
            "effective_from": "2026-01-01"
        }),
    )
    .await;
    // A rate that ends before the search date is not found.
    create_rate(
        &admin,
        json!({
            "country": "BE",
            "city": "Old Town",
            "full_day_rate": "10",
            "half_day_rate": "5",
            "effective_from": "2020-01-01",
            "effective_to": "2020-12-31"
        }),
    )
    .await;
    // Inactive rates stay off the list.
    create_rate(
        &admin,
        json!({
            "country": "NL",
            "full_day_rate": "10",
            "half_day_rate": "5",
            "effective_from": "2026-01-01",
            "is_active": false
        }),
    )
    .await;

    let found = admin
        .get(&format!(
            "{RATES}/search?country=BE&city=Brussels&date=2026-03-04"
        ))
        .await;
    assert_eq!(found.status, 200, "{}", found.json);
    assert_eq!(found.json["id"], brussels);
    assert_eq!(found.json["full_day_rate"], json!(50));

    let country = admin
        .get(&format!(
            "{RATES}/search?country=BE&city=Antwerp&date=2026-03-04"
        ))
        .await;
    assert_eq!(country.status, 200, "{}", country.json);
    assert_eq!(country.json["id"], belgium);

    // An expired city rate falls back to the country rate; another country has none.
    let old_town = admin
        .get(&format!(
            "{RATES}/search?country=BE&city=Old%20Town&date=2026-03-04"
        ))
        .await;
    assert_eq!(old_town.status, 200);
    assert_eq!(old_town.json["id"], belgium);
    let none = admin
        .get(&format!("{RATES}/search?country=FR&date=2026-03-04"))
        .await;
    assert_eq!(none.status, 404);
    let missing = ann.get(&format!("{RATES}/search")).await;
    assert_eq!(missing.status, 400);

    // The rates list needs per_diem_rates.view (old /per-diem/rates screen rule).
    assert_eq!(ann.get(RATES).await.status, 403);
    let list = admin.get(RATES).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 3);
    assert_eq!(list.json["rates"], list.json["items"]);
    // The inactive NL rate is not listed.
    assert!(
        list.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["country"] != "NL")
    );

    // A member cannot make or change rates.
    let reply = ann.post(RATES, brussels_rate()).await;
    assert_eq!(reply.status, 403);
    let reply = ann
        .put(
            &format!("{RATES}/{brussels}"),
            json!({"full_day_rate": "99"}),
        )
        .await;
    assert_eq!(reply.status, 403);
    let reply = ann.delete(&format!("{RATES}/{brussels}")).await;
    assert_eq!(reply.status, 403);

    // Update and delete.
    let reply = admin
        .put(
            &format!("{RATES}/{belgium}"),
            json!({"full_day_rate": "55.25"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["rate"]["full_day_rate"], json!(55.25));
    assert_eq!(reply.json["rate"]["half_day_rate"], json!(25));
    let reply = admin.delete(&format!("{RATES}/{belgium}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(admin.get(&format!("{RATES}/{belgium}")).await.status, 404);
}

#[tokio::test]
async fn per_diem_claim_amounts_days_and_expense() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    let (_, project_id) = client_project(&app, "Acme").await;
    let rate_id = create_rate(&admin, brussels_rate()).await;

    // Days and deductions given: 2 x 50 + 1 x 25 - 1 x 5.5 - 1 x 10 = 109.50.
    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Brussels trip",
                "start_date": "2026-06-01",
                "end_date": "2026-06-03",
                "country": "BE",
                "city": "Brussels",
                "full_days": 2,
                "half_days": 1,
                "breakfast_provided": 1,
                "lunch_provided": 1,
                "dinner_provided": 0,
                "breakfast_deduction": "5.5",
                "lunch_deduction": "10",
                "full_day_rate": "50",
                "half_day_rate": "25",
                "project_id": project_id,
                "create_expense": true
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let claim = &reply.json["per_diem"];
    assert_eq!(claim["calculated_amount"], json!(109.5));
    assert_eq!(claim["total_days"], json!(2.5));
    assert_eq!(claim["trip_duration"], 3);
    assert_eq!(claim["expense_title"], "Per Diem: Brussels, BE");
    assert_eq!(claim["expense_amount"], json!(109.5));
    assert_eq!(claim["status"], "pending");
    let expense_id = claim["expense_id"].as_i64().unwrap();
    let billable: bool = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT billable FROM expenses WHERE id = ?1",
                [expense_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(billable, "the per diem expense must be billable");
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "expense.created" && payload["id"] == json!(expense_id)),
        "{events:?}"
    );

    // Never below zero: 1 half day 25 - dinner 30 = 0.
    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Short trip",
                "start_date": "2026-06-04",
                "end_date": "2026-06-05",
                "country": "BE",
                "full_days": 0,
                "half_days": 1,
                "dinner_provided": 1,
                "dinner_deduction": "30",
                "full_day_rate": "50",
                "half_day_rate": "25"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["per_diem"]["calculated_amount"], json!(0));
    assert_eq!(reply.json["per_diem"]["total_days"], json!(0.5));

    // No rates given: the rate of the location is looked up and its meal deductions apply.
    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Looked up",
                "start_date": "2026-06-08",
                "end_date": "2026-06-08",
                "country": "BE",
                "city": "Brussels",
                "full_days": 1,
                "breakfast_provided": 1
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let claim = &reply.json["per_diem"];
    assert_eq!(claim["per_diem_rate_id"], rate_id);
    assert_eq!(claim["full_day_rate"], json!(50));
    assert_eq!(claim["breakfast_deduction"], json!(5.5));
    assert_eq!(claim["calculated_amount"], json!(44.5));

    // A location without a rate is refused with the old text.
    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Nowhere",
                "start_date": "2026-06-08",
                "end_date": "2026-06-08",
                "country": "FR",
                "full_days": 1
            }),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply.json["fields"]["country"]
            .as_str()
            .unwrap()
            .contains("No per diem rate found")
    );

    // Automatic days from the dates and times (one day, 8 hours or more = full day).
    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Auto days",
                "start_date": "2026-06-09",
                "end_date": "2026-06-09",
                "country": "BE",
                "city": "Brussels",
                "auto_calculate_days": true,
                "departure_time": "08:00",
                "return_time": "17:00"
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["per_diem"]["full_days"], 1);
    assert_eq!(reply.json["per_diem"]["half_days"], 0);
    assert_eq!(reply.json["per_diem"]["departure_time"], "08:00:00");

    // The old calculate-days door.
    let calc = ann
        .post(
            &format!("{PER_DIEM}/calculate-days"),
            json!({
                "start_date": "2026-06-01",
                "end_date": "2026-06-03",
                "departure_time": "13:00",
                "return_time": "11:00"
            }),
        )
        .await;
    assert_eq!(calc.status, 200, "{}", calc.json);
    assert_eq!(calc.json, json!({"full_days": 1, "half_days": 2}));

    // A rate used by a claim cannot be deleted.
    let reply = admin.delete(&format!("{RATES}/{rate_id}")).await;
    assert_eq!(reply.status, 409);
    assert!(reply.json["error"].as_str().unwrap().contains("being used"));
}

#[tokio::test]
async fn per_diem_permissions_and_approval() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let rate_id = create_rate(&admin, brussels_rate()).await;
    let body = json!({
        "trip_purpose": "Brussels trip",
        "start_date": "2026-06-01",
        "end_date": "2026-06-03",
        "country": "BE",
        "city": "Brussels",
        "full_days": 2,
        "half_days": 1
    });
    let id = create_per_diem(&ann, body.clone()).await;

    // Another person cannot see or change it.
    assert_eq!(bob.get(&format!("{PER_DIEM}/{id}")).await.status, 404);
    assert_eq!(
        bob.put(&format!("{PER_DIEM}/{id}"), json!({"trip_purpose": "Mine"}))
            .await
            .status,
        404
    );
    let list = bob.get(PER_DIEM).await;
    assert_eq!(list.json["total"], 0);

    // Only an admin approves or rejects.
    assert_eq!(
        ann.post(&format!("{PER_DIEM}/{id}/approve"), json!({}))
            .await
            .status,
        403
    );
    let reply = admin
        .post(
            &format!("{PER_DIEM}/{id}/approve"),
            json!({"approval_notes": "OK"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["per_diem"]["status"], "approved");
    assert!(
        reply.json["per_diem"]["notes"]
            .as_str()
            .unwrap()
            .contains("Approval notes: OK")
    );
    // Approved claims cannot be edited by the owner.
    let reply = ann
        .put(
            &format!("{PER_DIEM}/{id}"),
            json!({"trip_purpose": "Changed"}),
        )
        .await;
    assert_eq!(reply.status, 409);

    // Reject needs a reason.
    let second = create_per_diem(&ann, body.clone()).await;
    let reply = admin
        .post(
            &format!("{PER_DIEM}/{second}/reject"),
            json!({"rejection_reason": ""}),
        )
        .await;
    assert_eq!(reply.status, 400);
    let reply = admin
        .post(
            &format!("{PER_DIEM}/{second}/reject"),
            json!({"rejection_reason": "Late"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["per_diem"]["status"], "rejected");

    // Update recalculates the amount.
    let third = create_per_diem(
        &ann,
        json!({
            "trip_purpose": "Edit me",
            "start_date": "2026-06-10",
            "end_date": "2026-06-10",
            "country": "BE",
            "city": "Brussels",
            "full_days": 1,
            "half_days": 0
        }),
    )
    .await;
    let reply = ann
        .put(
            &format!("{PER_DIEM}/{third}"),
            json!({"full_days": 2, "half_days": 1, "notes": "more days"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["per_diem"]["calculated_amount"], json!(125));
    assert_eq!(reply.json["per_diem"]["total_days"], json!(2.5));

    // Old API DELETE rejects; web delete removes.
    let reply = ann.delete(&format!("{PER_DIEM}/{third}")).await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        ann.get(&format!("{PER_DIEM}/{third}")).await.json["per_diem"]["status"],
        "rejected"
    );

    // The old model rule mark_as_reimbursed.
    let mark = app
        .write(move |tx| twb_mileage::store::mark_per_diem_reimbursed(tx, id))
        .await;
    assert!(mark.reimbursed);
    assert_eq!(mark.status, twb_mileage::rules::Status::Reimbursed);
    assert!(mark.reimbursed_at.is_some());

    // Only an admin may approve; the bulk door does what the single door does.
    let a = create_per_diem(&ann, body.clone()).await;
    let b = create_per_diem(&bob, body).await;
    let reply = ann
        .post(
            &format!("{PER_DIEM}/bulk-status"),
            json!({"per_diem_ids": [a, b], "status": "approved"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 0);
    assert_eq!(reply.json["skipped"], 2);
    let reply = admin
        .post(
            &format!("{PER_DIEM}/bulk-status"),
            json!({"per_diem_ids": [a, b], "status": "approved"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 2);
    assert_eq!(reply.json["skipped"], 0);
    let reply = ann
        .post(
            &format!("{PER_DIEM}/bulk-delete"),
            json!({"per_diem_ids": [a, b]}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["updated"], 1);
    assert_eq!(reply.json["skipped"], 1);
    let _ = rate_id;
}

#[tokio::test]
async fn a_member_sees_their_own_per_diem_money_and_rates_stay_hidden() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let bob = app.member().await;
    let boss = app.admin().await;
    create_rate(&admin, brussels_rate()).await;
    let body = json!({
        "trip_purpose": "Brussels trip",
        "start_date": "2026-06-01",
        "end_date": "2026-06-03",
        "country": "BE",
        "city": "Brussels",
        "full_days": 2,
        "half_days": 1
    });
    let id = create_per_diem(&ann, body.clone()).await;
    // A member sees the money of their own claim.
    let reply = ann.get(&format!("{PER_DIEM}/{id}")).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["per_diem"]["calculated_amount"], json!(125));
    assert_eq!(reply.json["per_diem"]["full_day_rate"], json!(50));
    let list = ann.get(PER_DIEM).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["per_diem"], list.json["items"]);
    assert_eq!(list.json["items"][0]["calculated_amount"], json!(125));
    // The summary counts only approved claims; the pending one shows 0.
    let summary = ann.get(&format!("{PER_DIEM}/summary")).await;
    assert_eq!(summary.json["total_amount"], json!(0));
    assert_eq!(summary.json["total_claims"], 1);
    // Another member does not see the claim.
    assert_eq!(bob.get(&format!("{PER_DIEM}/{id}")).await.status, 404);
    let bobs = bob.get(PER_DIEM).await;
    assert_eq!(bobs.json["total"], 0);
    // A member without the rates permission cannot list rates; one with it but without
    // see_prices hears the rates of the list without the money.
    assert_eq!(ann.get(RATES).await.status, 403);
    let rates_reader = app.with_permissions(&["per_diem_rates.view"]).await;
    let rates = rates_reader.get(RATES).await;
    assert_eq!(rates.status, 200, "{}", rates.json);
    assert!(
        rates.json["items"][0]["full_day_rate"].is_null(),
        "{}",
        rates.json
    );

    // The admin approves one; the sum counts only approved claims, with prices.
    let reply = boss
        .post(&format!("{PER_DIEM}/{id}/approve"), json!({}))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["per_diem"]["calculated_amount"], json!(125));
    let summary = boss.get(&format!("{PER_DIEM}/summary")).await;
    assert_eq!(summary.json["total_amount"], json!(125));
    let own_summary = ann.get(&format!("{PER_DIEM}/summary")).await;
    assert_eq!(own_summary.json["total_amount"], json!(125));

    // Exports.
    let csv = boss
        .get(&format!("{PER_DIEM}/export/csv?status=approved"))
        .await;
    assert_eq!(csv.status, 200);
    let text = csv.text();
    assert!(text.contains("Brussels trip"), "{text}");
    assert!(text.contains("Amount"));
    let member_csv = ann.get(&format!("{PER_DIEM}/export/csv")).await;
    let header = member_csv
        .text()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    assert!(header.contains("Amount"), "{header}");
    let pdf = boss
        .get(&format!("{PER_DIEM}/export/pdf?status=approved"))
        .await;
    assert_eq!(pdf.status, 200);
    assert!(pdf.body.starts_with(b"%PDF"));
    let member_pdf = ann.get(&format!("{PER_DIEM}/export/pdf")).await;
    assert_eq!(member_pdf.status, 200);
    assert!(member_pdf.body.starts_with(b"%PDF"));

    // Mark as reimbursed: an admin only, and the claim is reimbursed afterwards.
    assert_eq!(
        ann.post(&format!("{PER_DIEM}/{id}/reimburse"), json!({}))
            .await
            .status,
        403
    );
    let paid = boss
        .post(&format!("{PER_DIEM}/{id}/reimburse"), json!({}))
        .await;
    assert_eq!(paid.status, 200, "{}", paid.json);
    assert_eq!(paid.json["per_diem"]["status"], "reimbursed");
    assert_eq!(paid.json["per_diem"]["reimbursed"], true);
    assert!(paid.json["per_diem"]["reimbursed_at"].is_string());
}

#[tokio::test]
async fn gps_track_starts_points_stops_and_makes_an_expense() {
    let app = app().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    let (_, project_id) = client_project(&app, "Acme").await;

    let reply = ann
        .post(
            &format!("{MILEAGE}/gps/start"),
            json!({"latitude": 50.0, "longitude": 4.0, "location": "A"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let track_id = reply.json["track_id"].as_i64().unwrap();

    // Another person cannot touch the track.
    let reply = bob
        .post(
            &format!("{MILEAGE}/gps/{track_id}/point"),
            json!({"latitude": 50.01, "longitude": 4.0}),
        )
        .await;
    assert_eq!(reply.status, 404);

    // Points need a latitude and a longitude.
    let reply = ann
        .post(
            &format!("{MILEAGE}/gps/{track_id}/point"),
            json!({"latitude": 50.01}),
        )
        .await;
    assert_eq!(reply.status, 400);

    // An expense needs a stopped track.
    let reply = ann
        .post(&format!("{MILEAGE}/gps/{track_id}/expense"), json!({}))
        .await;
    assert_eq!(reply.status, 400);

    for lat in ["50.01", "50.02"] {
        let reply = ann
            .post(
                &format!("{MILEAGE}/gps/{track_id}/point"),
                json!({"latitude": lat.parse::<f64>().unwrap(), "longitude": 4.0}),
            )
            .await;
        assert_eq!(reply.status, 200, "{}", reply.json);
        assert!(
            !reply.json["track"]["track_points"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    let reply = ann
        .post(
            &format!("{MILEAGE}/gps/{track_id}/stop"),
            json!({"latitude": 50.02, "longitude": 4.0, "location": "B"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    let km = reply.json["distance_km"].as_f64().unwrap();
    // The points 50.01 -> 50.02 (0.01 degrees of latitude) are about 1.11 km apart.
    assert!((km - 1.11).abs() < 0.05, "{km}");
    assert!((reply.json["distance_miles"].as_f64().unwrap() - 0.69).abs() < 0.05);
    let track = &reply.json["track"];
    assert!(track["ended_at"].is_string());
    assert_eq!(track["duration_seconds"], 0);

    // Stopping twice is refused.
    let reply = ann
        .post(&format!("{MILEAGE}/gps/{track_id}/stop"), json!({}))
        .await;
    assert_eq!(reply.status, 400);

    // The expense: distance x 0.5 by default, category travel.
    let reply = ann
        .post(
            &format!("{MILEAGE}/gps/{track_id}/expense"),
            json!({"project_id": project_id}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(reply.json["success"], true);
    assert_eq!(reply.json["expense"]["title"], "Mileage: A → B");
    assert_eq!(reply.json["expense"]["category"], "travel");
    let expected = (km * 0.5 * 100.0).round() / 100.0;
    assert!(
        (reply.json["expense"]["amount"].as_f64().unwrap() - expected).abs() < 0.02,
        "{}",
        reply.json["expense"]
    );
    assert_eq!(
        reply.json["track"]["expense_id"],
        reply.json["expense"]["id"]
    );
    assert!(reply.json["track"]["expense_id"].is_i64());
}

#[tokio::test]
async fn export_of_user_helpers_give_the_old_shape() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    create_rate(&admin, brussels_rate()).await;
    create_mileage(&ann, mileage_body()).await;
    create_per_diem(
        &ann,
        json!({
            "trip_purpose": "Brussels trip",
            "start_date": "2026-06-01",
            "end_date": "2026-06-03",
            "country": "BE",
            "city": "Brussels",
            "full_days": 2,
            "half_days": 1
        }),
    )
    .await;
    let user_id = ann.user_id;
    let (mileage, per_diem) = app
        .read(move |r| {
            Ok((
                twb_mileage::store::export_of_user_mileage(r, user_id)?,
                twb_mileage::store::export_of_user_per_diem(r, user_id)?,
            ))
        })
        .await;
    assert_eq!(mileage.len(), 1);
    let m = serde_json::to_value(&mileage[0]).unwrap();
    assert_eq!(m["distance"], json!(10.5));
    assert_eq!(m["unit"], "km");
    assert_eq!(m["purpose"], "Site visit");
    assert_eq!(m["date"], "2026-03-02");
    assert_eq!(per_diem.len(), 1);
    let p = serde_json::to_value(&per_diem[0]).unwrap();
    assert_eq!(p["amount"], json!(125));
    assert_eq!(p["description"], "Brussels trip");
    assert_eq!(p["date"], "2026-06-01");
}

#[tokio::test]
async fn pending_lists_and_total_distance_cover_the_old_helpers() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    let bob = app.manager().await;
    create_rate(&admin, brussels_rate()).await;
    let first = create_mileage(&ann, mileage_body()).await;
    let second = create_mileage(&ann, mileage_body()).await;
    let bobs = create_mileage(&bob, mileage_body()).await;
    admin
        .post(&format!("{MILEAGE}/{first}/approve"), json!({}))
        .await;
    let _ = second;
    let claim = create_per_diem(
        &ann,
        json!({
            "trip_purpose": "Pending claim",
            "start_date": "2026-06-01",
            "end_date": "2026-06-03",
            "country": "BE",
            "city": "Brussels",
            "full_days": 2
        }),
    )
    .await;
    let (pending, all_pending, pending_claims, all_claims, distance, all_mileage) = app
        .read(move |r| {
            Ok((
                twb_mileage::store::pending_mileage(r, Some(ann.user_id))?,
                twb_mileage::store::pending_mileage(r, None)?,
                twb_mileage::store::pending_per_diems(r, Some(ann.user_id))?,
                twb_mileage::store::pending_per_diems(r, None)?,
                twb_mileage::store::total_distance_km(r, Some(ann.user_id), None, None)?,
                twb_mileage::store::export_all_mileage(r)?,
            ))
        })
        .await;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, second);
    assert_eq!(all_pending.len(), 2); // the second of Ann and Bob's entry
    assert_eq!(pending_claims.len(), 1);
    assert_eq!(pending_claims[0].id, claim);
    assert_eq!(all_claims.len(), 1);
    // Only the approved entry counts for the distance.
    assert_eq!(distance, Dec4::parse("10.5").unwrap());
    assert_eq!(all_mileage.len(), 3);
    let _ = bobs;

    // The summary uses the same distance and counts the entries of the list.
    let summary = ann.get(&format!("{MILEAGE}/summary")).await;
    assert_eq!(summary.status, 200, "{}", summary.json);
    assert_eq!(summary.json["total_distance"], json!(10.5));
    assert_eq!(summary.json["total_entries"], 2);
    let all = app.read(twb_mileage::store::export_all_per_diem).await;
    assert_eq!(all.len(), 1);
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
    client.username = "editedadmin".to_owned();
    client
}

#[tokio::test]
async fn only_an_approved_per_diem_claim_is_marked_reimbursed() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    let _rate = create_rate(&admin, brussels_rate()).await;
    let id = create_per_diem(
        &ann,
        json!({
            "trip_purpose": "Brussels trip",
            "start_date": "2026-06-01",
            "end_date": "2026-06-03",
            "country": "BE",
            "city": "Brussels",
            "full_days": 2,
            "half_days": 1
        }),
    )
    .await;
    let rejected = admin
        .post(&format!("{PER_DIEM}/{id}/reimburse"), json!({}))
        .await;
    assert_eq!(rejected.status, 409, "{}", rejected.json);
    let still = ann.get(&format!("{PER_DIEM}/{id}")).await;
    assert_eq!(still.json["per_diem"]["status"], "pending");
    assert_eq!(still.json["per_diem"]["reimbursed"], false);

    let approved = admin
        .post(&format!("{PER_DIEM}/{id}/approve"), json!({}))
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    let paid = admin
        .post(&format!("{PER_DIEM}/{id}/reimburse"), json!({}))
        .await;
    assert_eq!(paid.status, 200, "{}", paid.json);
    assert_eq!(paid.json["per_diem"]["status"], "reimbursed");
    let at = paid.json["per_diem"]["reimbursed_at"].clone();
    assert!(at.is_string());
    app.set_now("2026-03-04T11:00:00Z");
    let again = admin
        .post(&format!("{PER_DIEM}/{id}/reimburse"), json!({}))
        .await;
    assert_eq!(again.status, 409, "{}", again.json);
    let after = ann.get(&format!("{PER_DIEM}/{id}")).await;
    assert_eq!(after.json["per_diem"]["reimbursed_at"], at);
}

#[tokio::test]
async fn an_edited_admin_without_see_prices_cannot_touch_another_persons_money() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let edited = limited_admin(&app).await;
    let _rate = create_rate(&admin, brussels_rate()).await;

    let mileage_id = create_mileage(&ann, mileage_body()).await;
    let approved = admin
        .post(&format!("{MILEAGE}/{mileage_id}/approve"), json!({}))
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    let refused = edited
        .post(&format!("{MILEAGE}/{mileage_id}/reimburse"), json!({}))
        .await;
    assert_eq!(refused.status, 404, "{}", refused.json);
    let kept = admin.get(&format!("{MILEAGE}/{mileage_id}")).await;
    assert_eq!(kept.json["mileage"]["status"], "approved");

    let claim_id = create_per_diem(
        &ann,
        json!({
            "trip_purpose": "Brussels trip",
            "start_date": "2026-06-01",
            "end_date": "2026-06-03",
            "country": "BE",
            "city": "Brussels",
            "full_days": 2,
            "half_days": 1
        }),
    )
    .await;
    let approved = admin
        .post(&format!("{PER_DIEM}/{claim_id}/approve"), json!({}))
        .await;
    assert_eq!(approved.status, 200, "{}", approved.json);
    let refused = edited
        .post(&format!("{PER_DIEM}/{claim_id}/reimburse"), json!({}))
        .await;
    assert_eq!(refused.status, 404, "{}", refused.json);
    let kept = admin.get(&format!("{PER_DIEM}/{claim_id}")).await;
    assert_eq!(kept.json["per_diem"]["status"], "approved");

    // A GPS track of another person cannot make an expense here.
    let started = ann
        .post(
            "/api/v1/mileage/gps/start",
            json!({"latitude": 50.85, "longitude": 4.35, "location": "Office"}),
        )
        .await;
    assert_eq!(started.status, 201, "{}", started.json);
    let track_id = started.json["track_id"].as_i64().unwrap();
    ann.post(
        &format!("/api/v1/mileage/gps/{track_id}/point"),
        json!({"latitude": 50.90, "longitude": 4.40}),
    )
    .await;
    let stopped = ann
        .post(
            &format!("/api/v1/mileage/gps/{track_id}/stop"),
            json!({"latitude": 50.95, "longitude": 4.45, "location": "Site"}),
        )
        .await;
    assert_eq!(stopped.status, 200, "{}", stopped.json);
    let refused = edited
        .post(
            &format!("/api/v1/mileage/gps/{track_id}/expense"),
            json!({}),
        )
        .await;
    assert_eq!(refused.status, 404, "{}", refused.json);
}

#[tokio::test]
async fn long_places_and_a_zero_amount_do_not_fail_mileage_or_per_diem() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.manager().await;
    let _rate = create_rate(&admin, brussels_rate()).await;
    let long = "x".repeat(260);
    let reply = ann
        .post(
            MILEAGE,
            json!({
                "trip_date": "2026-03-02",
                "purpose": "Long places",
                "start_location": long,
                "end_location": long,
                "distance_km": "10",
                "rate_per_km": "0.30",
                "create_expense": true
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let expense_id = reply.json["mileage"]["expense_id"].as_i64().unwrap();
    let title_len: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT length(title) FROM expenses WHERE id = ?1",
                [expense_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(title_len, 200);

    // Zero amount: the entry stays, without an expense.
    let reply = ann
        .post(
            MILEAGE,
            json!({
                "trip_date": "2026-03-03",
                "purpose": "Zero trip",
                "start_location": "Office",
                "end_location": "Site",
                "distance_km": "0",
                "rate_per_km": "0.30",
                "create_expense": true
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert!(reply.json["mileage"]["expense_id"].is_null());

    let reply = ann
        .post(
            PER_DIEM,
            json!({
                "trip_purpose": "Zero claim",
                "start_date": "2026-06-04",
                "end_date": "2026-06-05",
                "country": "BE",
                "city": "Brussels",
                "full_days": 0,
                "half_days": 1,
                "dinner_provided": 1,
                "dinner_deduction": "30",
                "full_day_rate": "50",
                "half_day_rate": "25",
                "create_expense": true
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    assert!(reply.json["per_diem"]["expense_id"].is_null());
}
