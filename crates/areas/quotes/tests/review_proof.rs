//! Tests from review 7 that stay: the faults they once showed must not come back.
use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const BASE: &str = "/api/v1/quotes";

async fn app() -> (TestApp, i64) {
    let app = TestApp::new(vec![
        twb_quotes::area(),
        twb_projects::area(),
        twb_stock::area(),
        twb_settings::area(),
    ])
    .await;
    let client = make_client(&app, "Review Client").await;
    (app, client)
}

async fn make_client(app: &TestApp, name: &str) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO clients (name, email, created_at, updated_at) VALUES (?1, 'client@example.test', ?2, ?2)",
            params![name, tx.now()],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn new_quote(who: &Client, body: Value) -> Value {
    let reply = who.post(BASE, body).await;
    assert_eq!(reply.status, 201, "{}", reply.json);
    reply.json["quote"].clone()
}

#[tokio::test]
async fn a_portal_quote_reply_has_only_the_client_fields() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Portal leak",
            "notes": "INTERNAL: margin is thin, do not show client",
            "terms": "Public terms",
            "visible_to_client": true,
            "items": [{"description": "Design", "quantity": 1, "unit_price": 100}]
        }),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    let portal = app.member().await;
    let portal_id = portal.user_id;
    app.write(move |tx| {
        tx.execute(
            "UPDATE users SET client_id = ?1, client_portal_enabled = 1 WHERE id = ?2",
            params![client, portal_id],
        )?;
        Ok(())
    })
    .await;
    let reply = portal
        .get(&format!("/api/v1/client-portal/quotes/{id}"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let seen = &reply.json["quote"];
    assert_eq!(seen["title"], "Portal leak");
    assert_eq!(seen["total_amount"], 100);
    assert_eq!(seen["items"][0]["unit_price"], 100);
    assert_eq!(seen["notes"], Value::Null);
    assert!(seen.get("created_by").is_none());
    assert!(seen.get("approval_status").is_none());
    assert!(seen.get("signature_data").is_none() || seen["signature_data"].is_null());
    // The list reply is the same small type.
    let list = portal.get("/api/v1/client-portal/quotes").await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert!(list.json["quotes"][0].get("notes").is_none());
    assert!(list.json["quotes"][0].get("created_by").is_none());
    // Accepting returns the small type too.
    let accepted = portal
        .post(
            &format!("/api/v1/client-portal/quotes/{id}/accept"),
            json!({}),
        )
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.json);
    assert_eq!(accepted.json["quote"]["status"], "accepted");
    assert!(accepted.json["quote"].get("notes").is_none());
    assert!(accepted.json["quote"].get("created_by").is_none());
}

#[tokio::test]
async fn editing_a_quote_without_see_prices_keeps_its_prices() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({
            "client_id": client,
            "title": "Priced quote",
            "items": [{"description": "Consulting", "quantity": 2, "unit_price": 100}]
        }),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    assert_eq!(quote["total_amount"], 200);

    let editor = app
        .with_permissions(&["create_quotes", "edit_quotes"])
        .await;
    let reply = editor
        .post(
            &format!("{BASE}/{id}/edit"),
            json!({
                "title": "Priced quote (edited)",
                "items": [{"description": "Consulting", "quantity": 2, "unit_price": 100}]
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let after = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(after.json["quote"]["total_amount"], 200);
    assert_eq!(after.json["quote"]["items"][0]["unit_price"], 100);

    // A null price sent back must not overwrite the stored price.
    let reply = editor
        .post(
            &format!("{BASE}/{id}/edit"),
            json!({
                "title": "Priced quote (still priced)",
                "discount_amount": null,
                "items": [{"id": after.json["quote"]["items"][0]["id"], "description": "Consulting", "quantity": 2, "unit_price": null}]
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let after = admin.get(&format!("{BASE}/{id}")).await;
    assert_eq!(after.json["quote"]["total_amount"], 200);
    assert_eq!(after.json["quote"]["items"][0]["unit_price"], 100);

    // Creating a quote with a price and a discount keeps them for the same person.
    let created = editor
        .post(
            BASE,
            json!({
                "client_id": client,
                "title": "Created by editor",
                "discount_type": "fixed",
                "discount_amount": 10,
                "items": [{"description": "Work", "quantity": 1, "unit_price": 50}]
            }),
        )
        .await;
    assert_eq!(created.status, 201, "{}", created.json);
    let made = admin
        .get(&format!("{BASE}/{}", created.json["quote"]["id"]))
        .await;
    assert_eq!(made.json["quote"]["total_amount"], 40);
}

fn multipart(fields: &[(&str, &str)], filename: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----twbreviewproof";
    let mut body: Vec<u8> = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: text/plain\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn a_quote_image_reply_hides_the_server_file_path() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({"client_id": client, "title": "Image path quote"}),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    let png: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 255, 255, 63, 0,
        5, 254, 2, 254, 167, 53, 129, 132, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let boundary = "----twbreviewproofimg";
    let mut body: Vec<u8> = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dot.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let up = admin
        .send(
            Method::POST,
            &format!("{BASE}/{id}/images"),
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(up.status, 201, "{}", up.json);
    assert!(up.json["image"].get("file_path").is_none());
    let got = admin.get(&format!("{BASE}/{id}")).await;
    assert!(got.json["images"][0].get("file_path").is_none());
    assert_eq!(got.json["images"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_non_creator_with_edit_quotes_cannot_download_a_private_attachment() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({"client_id": client, "title": "Private attachment quote"}),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    let (content_type, body) = multipart(
        &[("is_visible_to_client", "false")],
        "secret.txt",
        b"top secret",
    );
    let up = admin
        .send(
            Method::POST,
            &format!("{BASE}/{id}/attachments"),
            &content_type,
            body,
        )
        .await;
    assert_eq!(up.status, 201, "{}", up.json);
    let attachment_id = up.json["attachment"]["id"].as_i64().unwrap();

    let other = app.with_permissions(&["edit_quotes"]).await;
    let reply = other
        .get(&format!(
            "/api/v1/quotes/attachments/{attachment_id}/download"
        ))
        .await;
    assert_eq!(reply.status, 404);
    assert_ne!(reply.text(), "top secret");
    // The creator and an admin can still download it.
    let owner = admin
        .get(&format!(
            "/api/v1/quotes/attachments/{attachment_id}/download"
        ))
        .await;
    assert_eq!(owner.status, 200);
    assert_eq!(owner.text(), "top secret");
}

#[tokio::test]
async fn bulk_delete_removes_the_attachment_files() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(
        &admin,
        json!({"client_id": client, "title": "Bulk delete files"}),
    )
    .await;
    let id = quote["id"].as_i64().unwrap();
    let (content_type, body) = multipart(&[], "note.txt", b"file body");
    let up = admin
        .send(
            Method::POST,
            &format!("{BASE}/{id}/attachments"),
            &content_type,
            body,
        )
        .await;
    assert_eq!(up.status, 201, "{}", up.json);
    let path: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT file_path FROM quote_attachments WHERE quote_id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(app.app.files().read(&path).await.is_ok());
    let deleted = admin
        .post(
            &format!("{BASE}/bulk-action"),
            json!({"action": "delete", "quote_ids": [id]}),
        )
        .await;
    assert_eq!(deleted.status, 200, "{}", deleted.json);
    assert_eq!(deleted.json["success_count"], 1);
    assert!(
        app.app.files().read(&path).await.is_err(),
        "the file of the deleted quote must be gone"
    );
}

#[tokio::test]
async fn a_user_without_see_prices_cannot_download_the_quote_pdf() {
    let (app, client) = app().await;
    let admin = app.admin().await;
    let quote = new_quote(&admin, json!({"client_id": client, "title": "Priced"})).await;
    let id = quote["id"].as_i64().unwrap();
    let member = app.member().await;
    let reply = member.get(&format!("{BASE}/{id}/pdf")).await;
    assert_eq!(reply.status, 403, "{}", reply.json);
    assert!(
        reply.json["error"]
            .as_str()
            .unwrap_or("")
            .contains("prices")
    );
}
