//! Rules from review rev5: scoped refs, CRM options, lead delete, close stage event, job and forecast.

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::{Client, TestApp};

async fn app() -> TestApp {
    TestApp::new(vec![
        twb_clients::area(),
        twb_calendar::area(),
        twb_crm::area(),
    ])
    .await
}

const LEADS: &str = "/api/v1/leads";
const DEALS: &str = "/api/v1/deals";

async fn new_client(who: &Client, name: &str) -> i64 {
    let reply = who.post("/api/v1/clients", json!({"name": name})).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["client"]["id"].as_i64().unwrap()
}

/// A deal may only point at a client the person can see; otherwise its name and contacts leak.
#[tokio::test]
async fn rev5_deal_contacts_leak_another_clients_contacts() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let client = new_client(&admin, "Secret Client").await;
    let contact = admin
        .post(
            &format!("/api/v1/clients/{client}/contacts"),
            json!({"first_name": "Ada", "last_name": "Lovelace", "email": "ada@example.test"}),
        )
        .await;
    assert_eq!(contact.status, 201, "{}", contact.json);
    assert_eq!(
        ann.get(&format!("/api/v1/clients/{client}")).await.status,
        404
    );

    // A member cannot attach another client's id, and the refusal does not name the client.
    let deal = ann
        .post(DEALS, json!({"name": "Probe", "client_id": client}))
        .await;
    assert!(
        deal.status == 400 || deal.status == 404,
        "member could attach another client's id: {} {}",
        deal.status,
        deal.json
    );
    assert!(
        !deal.json.to_string().contains("Secret Client"),
        "refusal leaked the client name: {}",
        deal.json
    );
    // A deal that already points at that client (made by the admin) still hides its contacts.
    let admin_deal = admin
        .post(
            DEALS,
            json!({"name": "Admin deal", "client_id": client, "owner_id": ann.user_id}),
        )
        .await;
    assert_eq!(admin_deal.status, 201, "{}", admin_deal.json);
    let deal_id = admin_deal.json["deal"]["id"].as_i64().unwrap();
    let read = ann.get(&format!("{DEALS}/{deal_id}")).await;
    assert!(
        !read.json.to_string().contains("Secret Client"),
        "deal reply leaked the hidden client name: {}",
        read.json
    );
    let contacts = ann.get(&format!("/api/deals/{deal_id}/contacts")).await;
    let text = contacts.json.to_string();
    assert!(
        contacts.status == 404 || !text.contains("ada@example.test"),
        "deal contacts returned another client's contact (status {}): {}",
        contacts.status,
        text
    );
}

/// Creating a deal with an out-of-scope client id must not reveal its name.
#[tokio::test]
async fn rev5_deal_create_leaks_hidden_client_name() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let client = new_client(&admin, "Secret Client").await;
    let deal = ann
        .post(DEALS, json!({"name": "Probe", "client_id": client}))
        .await;
    assert!(
        !deal.json.to_string().contains("Secret Client"),
        "deal reply leaked an out-of-scope client name (status {}): {}",
        deal.status,
        deal.json
    );
}

/// The CRM options door lists every sent quote, also those the person may not open.
#[tokio::test]
async fn rev5_crm_options_lists_all_sent_quotes() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;
    let client = new_client(&admin, "Client").await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO quotes (quote_number, client_id, title, status, created_by, created_at, updated_at)
             VALUES ('Q-SECRET-1', ?1, 'Secret quote', 'sent', ?2, ?3, ?3)",
            params![client, admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let options = ann.get("/api/v1/crm/options").await;
    assert_eq!(options.status, 200, "{}", options.json);
    let text = options.json.to_string();
    assert!(
        !text.contains("Q-SECRET-1") && !text.contains("Secret quote"),
        "crm options leaked a quote the member cannot open: {text}"
    );
}

/// Deleting a lead that a deal points at must work like the old program (unlink the deal).
#[tokio::test]
async fn rev5_delete_lead_fails_when_a_deal_points_at_it() {
    let app = app().await;
    let ann = app.member().await;
    let lead = ann
        .post(LEADS, json!({"first_name": "Ada", "last_name": "Lovelace"}))
        .await;
    let lead_id = lead.json["lead"]["id"].as_i64().unwrap();
    let converted = ann
        .post(
            &format!("{LEADS}/{lead_id}/convert-to-deal"),
            json!({"name": "Deal"}),
        )
        .await;
    assert_eq!(converted.status, 200, "{}", converted.json);
    let deleted = ann.delete(&format!("{LEADS}/{lead_id}")).await;
    assert_eq!(
        deleted.status, 200,
        "old program cleared deals.lead_id and removed the lead; got {} {}",
        deleted.status, deleted.json
    );
}

/// Closing a deal as won must announce `deal.stage_changed` (declared event).
#[tokio::test]
async fn rev5_close_won_emits_no_stage_changed_event() {
    let app = app().await;
    let ann = app.member().await;
    let deal = ann
        .post(DEALS, json!({"name": "Close me", "stage": "proposal"}))
        .await;
    let id = deal.json["deal"]["id"].as_i64().unwrap();
    let won = ann
        .post(&format!("{DEALS}/{id}/close-won"), json!({}))
        .await;
    assert_eq!(won.status, 200, "{}", won.json);
    let names: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(
        names.iter().any(|n| n == "deal.stage_changed"),
        "events after close-won: {names:?}"
    );
}

/// Decision 44: as in the old program, deal and lead values are shown to the people who may
/// use the deals and leads of the office (owner or admin), also without `see_prices`.
#[tokio::test]
async fn rev5_deal_and_lead_values_are_visible_to_their_owner_as_in_the_old_program() {
    let app = app().await;
    let ann = app.member().await;
    let lead = ann
        .post(
            LEADS,
            json!({"first_name": "A", "last_name": "B", "estimated_value": "500"}),
        )
        .await;
    assert_eq!(lead.status, 201, "{}", lead.json);
    assert_eq!(lead.json["lead"]["estimated_value"], json!(500));
    let deal = ann
        .post(
            DEALS,
            json!({"name": "D", "value": "1000", "probability": 50}),
        )
        .await;
    assert_eq!(deal.status, 201, "{}", deal.json);
    assert_eq!(deal.json["deal"]["value"], json!(1000));
    assert_eq!(deal.json["deal"]["weighted_value"], json!(500));
}

/// The daily job keeps going after a board with an unknown type or period; an unknown period
/// counts all time and an unknown type has no scores, as in the old program.
#[tokio::test]
async fn rev5_gamification_job_tolerates_unknown_boards() {
    let app = app().await;
    let ann = app.member().await;
    let ann_id = ann.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO leaderboards (name, leaderboard_type, period, scope, is_active, created_at, updated_at)
             VALUES ('Odd', 'no_such_type', 'no_such_period', 'global', 1, ?1, ?1),
                    ('Odd period', 'time_tracked', 'no_such_period', 'global', 1, ?1, ?1),
                    ('Later', 'time_tracked', 'weekly', 'global', 1, ?1, ?1)",
            [now],
        )?;
        tx.execute(
            "INSERT INTO time_entries (user_id, work_date, start_time, end_time, duration_seconds, billable, created_at, updated_at)
             VALUES (?1, '2026-03-03', '2026-03-03T09:00:00Z', '2026-03-03T10:00:00Z', 3600, 1, ?2, ?2)",
            (ann_id, now),
        )?;
        Ok(())
    })
    .await;
    app.run_job("recalculate_gamification_leaderboards").await;
    let scored: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM leaderboard_entries e JOIN leaderboards b ON b.id = e.leaderboard_id
                 WHERE b.name = 'Later' AND e.user_id = ?1",
                [ann_id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(scored, 1, "the board after the odd ones was recalculated");
}

/// Forecast totals count only deals in an open stage, so they equal the stage rows.
#[tokio::test]
async fn rev5_forecast_totals_skip_closed_stages() {
    let app = app().await;
    let admin = app.admin().await;
    let open = admin
        .post(
            DEALS,
            json!({"name": "Open", "value": "100", "stage": "proposal", "probability": 50}),
        )
        .await;
    assert_eq!(open.status, 201, "{}", open.json);
    let admin_id = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO deals (name, stage, status, value, probability, currency_code, created_by, owner_id, created_at, updated_at)
             VALUES ('Stale closed stage', 'closed_won', 'open', 9990000, 100, 'EUR', ?1, ?1, ?2, ?2)",
            (admin_id, now),
        )?;
        Ok(())
    })
    .await;
    let reply = admin.get("/api/v1/deals/forecast").await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    assert_eq!(
        reply.json["forecast"]["total_open_value"],
        json!(100),
        "{}",
        reply.json
    );
    let stage_sum: f64 = reply.json["forecast"]["by_stage"]
        .as_object()
        .unwrap()
        .values()
        .map(|s| s["value"].as_f64().unwrap_or(0.0))
        .sum();
    assert_eq!(stage_sum, 100.0, "{}", reply.json);
}
