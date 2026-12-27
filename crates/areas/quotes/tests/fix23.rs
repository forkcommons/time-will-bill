//! fix23: a saved quote contact address matches in every language's case, not only a to z
//! (review 13 finding 9).

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

const BASE: &str = "/api/v1/quotes";

async fn app() -> (TestApp, i64) {
    let app = TestApp::new(vec![
        twb_quotes::area(),
        twb_projects::area(),
        twb_stock::area(),
        twb_settings::area(),
    ])
    .await;
    let client = app
        .write(|tx| {
            tx.execute(
                "INSERT INTO clients (name, email, created_at, updated_at)
                 VALUES ('Example Client', 'client@example.test', ?1, ?1)",
                params![tx.now()],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    (app, client)
}

#[tokio::test]
async fn a_saved_contact_with_non_ascii_case_still_matches_a_quote_sender_without_see_prices() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = admin
        .post(
            BASE,
            json!({"client_id": client, "title": "Plan",
                   "items": [{"description": "Design", "quantity": 1, "unit_price": 100}]}),
        )
        .await;
    assert_eq!(quote.status, 201, "{}", quote.json);
    let id = quote.json["quote"]["id"].as_i64().unwrap();
    let sender = app.with_permissions(&["edit_quotes"]).await;
    let sender_id = sender.user_id;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, created_by, created_at, updated_at)
             VALUES (?1, 'Jorg', 'Contact', 'JÖRG@example.test', ?2, ?3, ?3)",
            params![client, sender_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let sent = sender
        .post(
            &format!("{BASE}/{id}/send-email"),
            json!({"recipient_email": "jörg@example.test"}),
        )
        .await;
    assert_eq!(
        sent.status, 200,
        "a saved contact with non-ASCII case must match: {}",
        sent.json
    );
    let other = sender
        .post(
            &format!("{BASE}/{id}/send-email"),
            json!({"recipient_email": "öster@example.test"}),
        )
        .await;
    assert_eq!(other.status, 403, "{}", other.json);
}
