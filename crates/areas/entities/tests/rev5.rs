//! Rules from review rev5: number preview scope, client legal entity scope, form context scope.

use twb_core::Date;
use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::Value;
use twb_core::serde_json::json;
use twb_core::testing::TestApp;

async fn app() -> TestApp {
    TestApp::new(vec![twb_entities::area()]).await
}

async fn add_client(app: &TestApp, name: &str, created_by: Option<i64>) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![name, created_by, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_series(app: &TestApp, entity_id: i64, client_id: i64, format: &str) -> i64 {
    let format = format.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO billing_entity_number_series (billing_entity_id, client_id, number_format,
                 printed_format, reset_yearly, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, '{SEQ}', 0, 'active', ?4, ?4)",
            params![entity_id, client_id, format, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

/// A user with `view_own_clients` (only own clients) must not get another client's series
/// label or latest invoice from the entities number-preview door.
#[tokio::test]
async fn rev5_number_preview_leaks_other_clients_to_any_signed_in_user() {
    let app = app().await;
    let admin = app.admin().await;
    let user = app.with_permissions(&["view_own_clients"]).await;
    let entity_reply = admin
        .post(
            "/api/v1/legal-entities",
            json!({"short_name": "Acme Ltd", "number_format": "INV-{SEQ}"}),
        )
        .await;
    assert_eq!(entity_reply.status, 201, "{}", entity_reply.json);
    let entity = entity_reply.json["billing_entity"]["id"].as_i64().unwrap();
    let client_b = add_client(&app, "Client B", Some(admin.user_id)).await;
    add_series(&app, entity, client_b, "B-{SEQ}").await;

    let reply = user
        .get(&format!(
            "/api/v1/legal-entities/{entity}/number-preview?client_id={client_b}&issue_date=2026-11-30"
        ))
        .await;
    let leaked = reply.status == 200 && reply.json.to_string().contains("Client B");
    assert!(
        !leaked,
        "number-preview leaked out-of-scope client B (status {}): {}",
        reply.status, reply.json
    );
}

/// An out-of-scope client on the client legal entities doors must be 404, not 403.
#[tokio::test]
async fn rev5_out_of_scope_client_returns_403() {
    let app = app().await;
    let admin = app.admin().await;
    let user = app.with_permissions(&["view_own_clients"]).await;
    let client_b = add_client(&app, "Client B", Some(admin.user_id)).await;
    let card = user
        .get(&format!("/api/v1/clients/{client_b}/legal-entities"))
        .await;
    assert_eq!(
        card.status, 404,
        "out-of-scope client should be 404, got {} {}",
        card.status, card.json
    );
}

/// The billing form context embeds the latest invoice number and client name of every client,
/// not only the ones of the selected projects.
#[tokio::test]
async fn rev5_form_context_leaks_every_clients_latest_invoice() {
    let app = app().await;
    let admin = app.admin().await;
    let entity_reply = admin
        .post(
            "/api/v1/legal-entities",
            json!({"short_name": "Acme Ltd", "number_format": "INV-{SEQ}"}),
        )
        .await;
    let entity = entity_reply.json["billing_entity"]["id"].as_i64().unwrap();
    let client_b = add_client(&app, "Client B", Some(admin.user_id)).await;
    let admin_id = admin.user_id;
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, billing_entity_id,
                 issue_date, due_date, status, created_by, created_at, updated_at)
             VALUES ('B-0042', 'Client B', ?1, ?2, '2026-11-30', '2026-12-30', 'issued', ?3, ?4, ?4)",
            params![client_b, entity, admin_id, now],
        )?;
        Ok(())
    })
    .await;
    let issue = Date::parse("2026-11-30").unwrap();
    let text = app
        .read(move |r| {
            let context = twb_entities::forms::form_context(r, &[], Some(issue), None)?;
            Ok(serde_json::to_string(&context).unwrap_or_default())
        })
        .await;
    assert!(
        !text.contains("B-0042") && !text.contains("Client B"),
        "form_context for no projects still carries another client's last invoice: {text}"
    );
}

/// #41: the default series is logged and announced when the entity is made and when it changes.
#[tokio::test]
async fn rev5_default_series_is_logged_and_announced() {
    let app = app().await;
    let admin = app.admin().await;
    let made = admin
        .post(
            "/api/v1/legal-entities",
            json!({"short_name": "Acme Ltd", "number_format": "INV-{SEQ}"}),
        )
        .await;
    assert_eq!(made.status, 201, "{}", made.json);
    let id = made.json["billing_entity"]["id"].as_i64().unwrap();
    let events: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(
        events.iter().any(|n| n == "billing_entity_series.created"),
        "{events:?}"
    );
    let logs: i64 = app
        .read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM audit_logs WHERE entity_type = 'billing_entity_number_series'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(logs, 1);
    let updated = admin
        .put(
            &format!("/api/v1/legal-entities/{id}"),
            json!({
                "short_name": "Acme Ltd",
                "numbering": {
                    "posted": true,
                    "number_format": "ACME-{SEQ}",
                    "printed_format": "{SEQ}",
                    "reset_yearly": false,
                    "next_seqs": {"0": "5"}
                }
            }),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    let events: Vec<String> = app.events().await.into_iter().map(|(n, _)| n).collect();
    assert!(
        events.iter().any(|n| n == "billing_entity_series.updated"),
        "{events:?}"
    );
    // #43: the admin events have an audience, not everyone signed in.
    let audiences: Vec<Option<String>> = app
        .read(|r| {
            let mut q =
                r.prepare("SELECT audience FROM core_events WHERE name LIKE 'billing_entity.%'")?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert!(!audiences.is_empty());
    assert!(audiences.iter().all(Option::is_some), "{audiences:?}");
}

/// #42: a logo for a missing entity is 404 before any file; GIF/WebP are refused; a missing client
/// on a series names the client field.
#[tokio::test]
async fn rev5_entity_file_and_series_errors_are_clear() {
    let app = app().await;
    let admin = app.admin().await;
    let png = b"\x89PNG\r\n\x1a\nlogo bytes";
    let upload = |name: &str, bytes: &[u8]| {
        let boundary = "X";
        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"logo\"; filename=\"{name}\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        (boundary, body)
    };
    let (boundary, body) = upload("logo.png", png);
    let missing = admin
        .send(
            Method::POST,
            "/api/v1/legal-entities/9999/logo",
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(missing.status, 404, "{}", missing.text());

    let made = admin
        .post("/api/v1/legal-entities", json!({"short_name": "Acme Ltd"}))
        .await;
    let id = made.json["billing_entity"]["id"].as_i64().unwrap();
    let (boundary, body) = upload("logo.gif", b"GIF89a....");
    let gif = admin
        .send(
            Method::POST,
            &format!("/api/v1/legal-entities/{id}/logo"),
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(gif.status, 400, "{}", gif.text());
    assert_eq!(
        gif.json["fields"]["logo"],
        "Logo must be a PNG or JPG image"
    );

    let series = admin
        .post(
            &format!("/api/v1/legal-entities/{id}/series"),
            json!({"client_id": 9999, "number_format": "S-{SEQ}"}),
        )
        .await;
    assert_eq!(series.status, 400, "{}", series.json);
    assert!(
        series.json["fields"]["client_id"].is_string(),
        "the missing client was misreported: {}",
        series.json
    );
}

#[allow(dead_code)]
fn _unused(_v: Value) {}
