//! fix23: a saved contact address matches in every language's case, not only a to z
//! (review 13 finding 9).

use twb_core::rusqlite::params;
use twb_core::serde_json::json;
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/invoices";

async fn app() -> TestApp {
    let app = TestApp::new(vec![
        twb_settings::area(),
        twb_users::area(),
        twb_taxes::area(),
        twb_entities::area(),
        twb_approvals::area(),
        twb_clients::area(),
        twb_prices::area(),
        twb_expenses::area(),
        twb_stock::area(),
        twb_bills::area(),
    ])
    .await;
    app.write(|tx| {
        tx.execute(
            "INSERT INTO clients (id, name, email, created_at, updated_at, custom_fields)
             VALUES (1, 'Acme', 'pay@acme.test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', NULL)",
            [],
        )?;
        Ok(())
    })
    .await;
    app
}

async fn sent_bill(who: &Client) -> i64 {
    let reply = who
        .post(
            BASE,
            json!({
                "client_id": 1,
                "tax_rate": "0",
                "lines": [{"description": "Work", "quantity": "1", "unit_price": "100"}]
            }),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    let id = reply.json["invoice"]["id"].as_i64().expect("id");
    let sent = who
        .post(
            &format!("{BASE}/{id}/status"),
            json!({"new_status": "sent"}),
        )
        .await;
    assert_eq!(sent.status, 200, "{}", sent.json);
    id
}

#[tokio::test]
async fn a_saved_contact_with_non_ascii_case_still_matches_a_sender_without_see_prices() {
    let app = app().await;
    let admin = app.admin().await;
    let member = app.member().await;
    let bill = sent_bill(&admin).await;
    let member_id = member.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET created_by = ?1 WHERE id = ?2",
            params![member_id, bill],
        )?;
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, email, created_by, created_at, updated_at)
             VALUES (1, 'Jorg', 'Contact', 'JÖRG@example.test', ?1, ?2, ?2)",
            params![member_id, tx.now()],
        )?;
        Ok(())
    })
    .await;
    let sent = member
        .post(
            &format!("{BASE}/{bill}/send-email"),
            json!({"recipient_email": "jörg@example.test"}),
        )
        .await;
    assert_eq!(
        sent.status, 200,
        "a saved contact with non-ASCII case must match: {}",
        sent.json
    );
    let other = member
        .post(
            &format!("{BASE}/{bill}/send-email"),
            json!({"recipient_email": "öster@example.test"}),
        )
        .await;
    assert_eq!(other.status, 403, "{}", other.json);
}
