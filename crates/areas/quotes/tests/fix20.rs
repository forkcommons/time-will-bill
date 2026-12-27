//! fix20: a person without see_prices sends a quote only to an address saved for that client.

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
async fn a_quote_goes_only_to_the_clients_saved_addresses_without_see_prices() {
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
             VALUES (?1, 'Sam', 'Contact', 'contact@example.test', ?2, ?3, ?3)",
            params![client, sender_id, tx.now()],
        )?;
        Ok(())
    })
    .await;

    let own = sender
        .post(&format!("{BASE}/{id}/send-email"), json!({}))
        .await;
    assert_eq!(own.status, 200, "{}", own.json);
    let contact = sender
        .post(
            &format!("{BASE}/{id}/send-email"),
            json!({"recipient_email": "contact@example.test"}),
        )
        .await;
    assert_eq!(contact.status, 200, "{}", contact.json);
    let arbitrary = sender
        .post(
            &format!("{BASE}/{id}/send-email"),
            json!({"recipient_email": "elsewhere@example.test"}),
        )
        .await;
    assert_eq!(arbitrary.status, 403, "{}", arbitrary.json);
    let before = app.mails().await.len();
    // With see_prices an arbitrary address is still allowed.
    let by_admin = admin
        .post(
            &format!("{BASE}/{id}/send-email"),
            json!({"recipient_email": "elsewhere@example.test"}),
        )
        .await;
    assert_eq!(by_admin.status, 200, "{}", by_admin.json);
    assert_eq!(app.mails().await.len(), before + 1);
}
