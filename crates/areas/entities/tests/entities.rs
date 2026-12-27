//! The doors of the Legal entities and Client legal entities modules, through the real API.

use twb_core::axum::http::Method;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::TestApp;

use twb_entities::forms;
use twb_entities::store;

async fn app() -> TestApp {
    TestApp::new(vec![twb_entities::area()]).await
}

async fn add_client(app: &TestApp, name: &str, created_by: Option<i64>) -> i64 {
    let name = name.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO clients (name, email, address, created_by, created_at, updated_at)
             VALUES (?1, 'billing@example.test', '1 Example Street', ?2, ?3, ?3)",
            params![name, created_by, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn add_invoice(
    app: &TestApp,
    number: &str,
    entity_id: Option<i64>,
    client_id: i64,
    client_entity_id: Option<i64>,
    account_id: Option<i64>,
) -> i64 {
    let number = number.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, client_entity_id,
                 billing_entity_id, payment_account_id, issue_date, due_date, status, created_by,
                 created_at, updated_at)
             VALUES (?1, 'Test Client', ?2, ?3, ?4, ?5, '2026-11-30', '2026-12-30', 'draft', 1, ?6, ?6)",
            params![number, client_id, client_entity_id, entity_id, account_id, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

async fn disable(app: &TestApp, ids: &[&str]) {
    let text =
        serde_json::to_string(&ids.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
    app.write(move |tx| tx.set_setting("disabled_module_ids", &text))
        .await;
}

async fn new_entity(admin: &twb_core::testing::Client, body: Value) -> Value {
    let reply = admin.post("/api/v1/legal-entities", body).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json
}

#[tokio::test]
async fn an_admin_creates_edits_archives_and_deletes_a_legal_entity() {
    let app = app().await;
    let admin = app.admin().await;

    // A wrong input is refused and names its field.
    let reply = admin
        .post(
            "/api/v1/legal-entities",
            json!({"legal_name": "No short name"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["fields"]["short_name"], "Short name is required");
    let reply = admin
        .post(
            "/api/v1/legal-entities",
            json!({"short_name": "X", "default_tax_rate": "abc"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["fields"]["default_tax_rate"],
        "Invalid tax rate format"
    );

    // Create: country is made upper case; the VAT category is checked; number_format makes the default series.
    let record = new_entity(
        &admin,
        json!({
            "short_name": "Second Entity Ltd",
            "legal_name": "Second Entity Ltd",
            "country": "gb",
            "number_format": "INV-{SEQ}",
            "default_vat_category": "o",
            "default_tax_rate": "21",
            "default_terms": "Payment within 30 days."
        }),
    )
    .await;
    let entity = &record["billing_entity"];
    let id = entity["id"].as_i64().unwrap();
    assert_eq!(entity["country"], "GB");
    assert_eq!(entity["default_vat_category"], "O");
    assert_eq!(entity["default_tax_rate"], 21);
    assert_eq!(
        record["numbering"]["default"]["series"]["number_format"],
        "INV-{SEQ}"
    );
    assert_eq!(
        record["numbering"]["default"]["series"]["printed_format"],
        "{NUMBER}"
    );
    assert_eq!(record["numbering"]["default"]["next"]["number"], "INV-1");
    assert_eq!(record["templates"]["default_ref"], "visual");
    assert_eq!(record["is_used"], false);
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, payload)| name == "billing_entity.created" && payload["id"] == id)
    );

    // List and detail.
    let list = admin.get("/api/v1/legal-entities").await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["total"], 1);
    assert_eq!(list.json["billing_entities"], list.json["items"]);
    assert_eq!(list.json["items"][0]["short_name"], "Second Entity Ltd");
    assert_eq!(list.json["items"][0]["account_count"], 0);
    let detail = admin.get(&format!("/api/v1/legal-entities/{id}")).await;
    assert_eq!(detail.status, 200);
    assert_eq!(
        detail.json["billing_entity"]["legal_name"],
        "Second Entity Ltd"
    );

    // Update details and numbering together; default notes stay.
    app.write(move |tx| {
        tx.execute(
            "UPDATE billing_entities SET default_notes = 'Kept as it was' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{id}"),
            json!({
                "short_name": "Second Entity Ltd",
                "legal_name": "Second Entity Ltd",
                "country": "GB",
                "vat_number": "GB123456789",
                "numbering": {
                    "posted": true,
                    "number_format": "ACME-{YYYY}-{SEQ}",
                    "printed_format": "{SEQ}",
                    "reset_yearly": false,
                    "next_seqs": {"0": "12"}
                }
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["billing_entity"]["vat_number"], "GB123456789");
    assert_eq!(
        reply.json["billing_entity"]["default_notes"],
        "Kept as it was"
    );
    let numbering = &reply.json["numbering"];
    assert_eq!(
        numbering["default"]["series"]["number_format"],
        "ACME-{YYYY}-{SEQ}"
    );
    assert_eq!(numbering["default"]["series"]["printed_format"], "{SEQ}");
    assert_eq!(numbering["default"]["next"]["number"], "ACME-2026-12");
    assert_eq!(numbering["default"]["next"]["printed"], "12");
    assert_eq!(numbering["plain_next"], 12);

    // Saving with the same numbering leaves it as it is.
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{id}"),
            json!({
                "short_name": "Second Entity Ltd",
                "legal_name": "Second Entity Ltd",
                "country": "GB",
                "vat_number": "GB1",
                "numbering": {
                    "posted": true,
                    "number_format": "ACME-{YYYY}-{SEQ}",
                    "printed_format": "{SEQ}",
                    "reset_yearly": false,
                    "next_seqs": {"0": "12"}
                }
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["billing_entity"]["vat_number"], "GB1");
    assert_eq!(reply.json["numbering"]["plain_next"], 12);

    // A numbering error saves nothing and shows what is wrong at its field.
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{id}"),
            json!({
                "short_name": "Second Entity Ltd",
                "legal_name": "Second Entity Ltd",
                "vat_number": "GB999",
                "numbering": {
                    "posted": true,
                    "number_format": "ACME-{SEQ}-{WEEK}",
                    "printed_format": "{SEQ}",
                    "next_seqs": {"0": "3"}
                }
            }),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply.json["fields"]["number_format"]
            .as_str()
            .unwrap()
            .contains("Unknown token(s): {WEEK}")
    );
    assert_eq!(reply.json["numbering_errors"][0]["field"], "number_format");
    let after = admin.get(&format!("/api/v1/legal-entities/{id}")).await;
    assert_eq!(after.json["billing_entity"]["vat_number"], "GB1");
    assert_eq!(
        after.json["numbering"]["default"]["series"]["number_format"],
        "ACME-{YYYY}-{SEQ}"
    );

    // Default series checks: {MM} with restart, missing year token, next taken / below last given.
    for (body, expected) in [
        (
            json!({"reset_yearly": true, "number_format": "ACME-{MM}-{SEQ}", "next_seqs": {"2026": "1"}}),
            "{MM} is not allowed",
        ),
        (
            json!({"reset_yearly": true, "number_format": "ACME-{SEQ}", "next_seqs": {"2026": "1"}}),
            "needs {YYYY} or {YY}",
        ),
    ] {
        let mut full =
            json!({"short_name": "Second Entity Ltd", "legal_name": "Second Entity Ltd"});
        full["numbering"] = json!({"posted": true, "printed_format": "{SEQ}", "number_format": body["number_format"], "reset_yearly": body["reset_yearly"], "next_seqs": body["next_seqs"]});
        let reply = admin
            .put(&format!("/api/v1/legal-entities/{id}"), full)
            .await;
        assert_eq!(reply.status, 400, "{}", reply.text());
        assert!(
            reply.text().contains(expected),
            "expected {expected} in {}",
            reply.text()
        );
    }
    // Restart every year on: Next per year; plain_next follows this year's counter.
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{id}"),
            json!({
                "short_name": "Second Entity Ltd",
                "legal_name": "Second Entity Ltd",
                "numbering": {
                    "posted": true,
                    "number_format": "ACME-{YYYY}-{SEQ}",
                    "printed_format": "{SEQ}",
                    "reset_yearly": true,
                    "next_seqs": {"2026": "1", "2027": "1"}
                }
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let numbering = &reply.json["numbering"];
    assert_eq!(numbering["default"]["series"]["reset_yearly"], true);
    assert_eq!(numbering["plain_next"], 1);
    assert_eq!(numbering["reset_years"], json!([[2026, 1], [2027, 1]]));

    // Archive and restore.
    let reply = admin
        .post(&format!("/api/v1/legal-entities/{id}/archive"), json!({}))
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["billing_entity"]["status"], "archived");
    let reply = admin
        .post(&format!("/api/v1/legal-entities/{id}/archive"), json!({}))
        .await;
    assert_eq!(reply.json["billing_entity"]["status"], "active");

    // Delete: an unused entity goes; a used one says to archive it instead.
    let client = add_client(&app, "Used Client", None).await;
    add_invoice(&app, "INV-1", Some(id), client, None, None).await;
    let reply = admin.delete(&format!("/api/v1/legal-entities/{id}")).await;
    assert_eq!(reply.status, 409);
    assert_eq!(reply.json["code"], "in_use");
    assert_eq!(reply.json["error"], "Used on invoices, archive it instead");
    let other = new_entity(&admin, json!({"short_name": "Unused Ltd"})).await;
    let other_id = other["billing_entity"]["id"].as_i64().unwrap();
    let reply = admin
        .delete(&format!("/api/v1/legal-entities/{other_id}"))
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        admin
            .get(&format!("/api/v1/legal-entities/{other_id}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn the_admin_pages_need_manage_settings() {
    let app = app().await;
    let member = app.member().await;
    assert_eq!(member.get("/api/v1/legal-entities").await.status, 403);
    let boss = app.with_permissions(&["manage_settings"]).await;
    assert_eq!(boss.get("/api/v1/legal-entities").await.status, 200);
}

#[tokio::test]
async fn an_admin_saves_accounts_and_deletes_only_unused_ones() {
    let app = app().await;
    let admin = app.admin().await;
    let record = new_entity(
        &admin,
        json!({"short_name": "Acme Ltd", "legal_name": "ACME LTD"}),
    )
    .await;
    let id = record["billing_entity"]["id"].as_i64().unwrap();

    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{id}/accounts"),
            json!({"currency": "eur", "iban": "GB82 WEST 1234 5698 7654 32", "bank_name": "Other Bank", "details_text": "IBAN: {IBAN}"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let account = &reply.json["payment_account"];
    let account_id = account["id"].as_i64().unwrap();
    assert_eq!(account["currency"], "EUR");
    assert_eq!(account["iban"], "GB82WEST12345698765432");
    assert_eq!(account["printed_text"], "IBAN: GB82WEST12345698765432");
    assert_eq!(account["label"], "Other Bank · EUR · GB82…5432");
    assert_eq!(account["iban_short"], "GB82…5432");
    assert_eq!(account["is_active"], true);
    assert_eq!(account["is_used"], false);
    assert_eq!(reply.json["entity"]["short_name"], "Acme Ltd");

    // Duplicate IBAN and currency is refused; empty currency or IBAN is refused.
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{id}/accounts"),
            json!({"currency": "EUR", "iban": "GB82WEST12345698765432"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "An account with this IBAN and currency already exists"
    );
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{id}/accounts"),
            json!({"currency": "EU", "iban": ""}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "Currency and IBAN are required");

    // A second account, as "Save and add another" does.
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{id}/accounts"),
            json!({"currency": "USD", "iban": "DE89 3704 0044 0532 0130 00"}),
        )
        .await;
    assert_eq!(reply.status, 201);
    let second_id = reply.json["payment_account"]["id"].as_i64().unwrap();

    let list = admin
        .get(&format!("/api/v1/legal-entities/{id}/accounts"))
        .await;
    assert_eq!(list.json["accounts"].as_array().unwrap().len(), 2);
    let page = admin
        .get(&format!(
            "/api/v1/legal-entities/{id}/accounts/{account_id}"
        ))
        .await;
    assert_eq!(page.status, 200);
    assert_eq!(page.json["payment_account"]["bank_name"], "Other Bank");

    // Save an account; archive and restore it.
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{id}/accounts/{account_id}"),
            json!({"currency": "eur", "iban": "GB82WEST12345698765432", "bank_name": "Renamed Bank", "status": "archived", "details_text": "New {IBAN}"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["payment_account"]["bank_name"], "Renamed Bank");
    assert_eq!(reply.json["payment_account"]["status"], "archived");
    assert_eq!(reply.json["payment_account"]["is_active"], false);
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{id}/accounts/{account_id}/archive"),
            json!({}),
        )
        .await;
    assert_eq!(reply.json["payment_account"]["status"], "active");

    // Used account cannot be deleted; unused one can.
    let client = add_client(&app, "Client", None).await;
    add_invoice(&app, "INV-9", Some(id), client, None, Some(account_id)).await;
    let reply = admin
        .delete(&format!(
            "/api/v1/legal-entities/{id}/accounts/{account_id}"
        ))
        .await;
    assert_eq!(reply.status, 409);
    assert_eq!(
        reply.json["error"],
        "Used on an invoice, archive it instead"
    );
    let reply = admin
        .delete(&format!("/api/v1/legal-entities/{id}/accounts/{second_id}"))
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        admin
            .get(&format!("/api/v1/legal-entities/{id}/accounts/{second_id}"))
            .await
            .status,
        404
    );
    // An account of another entity is 404.
    let other = new_entity(&admin, json!({"short_name": "Other Ltd"})).await;
    let other_id = other["billing_entity"]["id"].as_i64().unwrap();
    assert_eq!(
        admin
            .get(&format!(
                "/api/v1/legal-entities/{other_id}/accounts/{account_id}"
            ))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn a_logo_is_uploaded_checked_replaced_and_removed() {
    let app = app().await;
    let admin = app.admin().await;
    let record = new_entity(&admin, json!({"short_name": "Logo Ltd"})).await;
    let id = record["billing_entity"]["id"].as_i64().unwrap();
    let png = b"\x89PNG\r\n\x1a\nlogo bytes";

    let upload = |name: &str, bytes: &[u8]| {
        let boundary = "twbboundary";
        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"logo\"; filename=\"{name}\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        (boundary.to_owned(), body)
    };

    let (boundary, body) = upload("my-logo.png", png);
    let reply = admin
        .send(
            Method::POST,
            &format!("/api/v1/legal-entities/{id}/logo"),
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let path = reply.json["billing_entity"]["logo_filename"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(path.starts_with("logos/") && path.ends_with(".png"));

    // The picture is served back.
    let picture = admin
        .get(&format!("/api/v1/legal-entities/{id}/logo"))
        .await;
    assert_eq!(picture.status, 200);
    assert_eq!(picture.body, png);

    // A wrong ending or a file that is not a picture is refused.
    let (boundary, body) = upload("logo.exe", png);
    let reply = admin
        .send(
            Method::POST,
            &format!("/api/v1/legal-entities/{id}/logo"),
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["fields"]["logo"],
        "Logo must be a PNG or JPG image"
    );
    let (boundary, body) = upload("logo.png", b"<html>not a picture</html>");
    let reply = admin
        .send(
            Method::POST,
            &format!("/api/v1/legal-entities/{id}/logo"),
            &format!("multipart/form-data; boundary={boundary}"),
            body,
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["fields"]["logo"],
        "Logo must be a PNG or JPG image"
    );
    let detail = admin.get(&format!("/api/v1/legal-entities/{id}")).await;
    assert_eq!(
        detail.json["billing_entity"]["logo_filename"], path,
        "kept the old logo"
    );

    // Remove.
    let reply = admin
        .delete(&format!("/api/v1/legal-entities/{id}/logo"))
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json["billing_entity"]["logo_filename"], Value::Null);
    assert_eq!(
        admin
            .get(&format!("/api/v1/legal-entities/{id}/logo"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn a_series_by_client_is_checked_and_saved() {
    let app = app().await;
    let admin = app.admin().await;
    let record = new_entity(
        &admin,
        json!({"short_name": "Acme Ltd", "legal_name": "ACME LTD"}),
    )
    .await;
    let entity_id = record["billing_entity"]["id"].as_i64().unwrap();
    let client = add_client(&app, "Client A", None).await;
    let bill_to = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "INSERT INTO client_entities (client_id, legal_name, country, created_at, updated_at)
                 VALUES (?1, 'Client A Holding Ltd', 'DE', ?2, ?2)",
                params![client, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;

    // The New series page data.
    let choices = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity_id}/series/choices"
        ))
        .await;
    assert_eq!(choices.status, 200);
    assert_eq!(choices.json["series"], Value::Null);
    assert_eq!(choices.json["next_seq"], 1);
    assert_eq!(choices.json["client_entities_on"], true);
    assert_eq!(choices.json["clients"][0]["name"], "Client A");
    assert_eq!(
        choices.json["client_entities"][&client.to_string()][0]["legal_name"],
        "Client A Holding Ltd"
    );

    // Save a series for a Bill to: next_seq_0 5 means the counter starts at 4.
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{entity_id}/series"),
            json!({"client_id": client, "client_entity_id": bill_to, "number_format": "HOLD-{SEQ}", "printed_format": "{SEQ}", "next_seq_0": 5}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let series_id = reply.json["series"]["id"].as_i64().unwrap();
    assert_eq!(reply.json["series"]["client_entity_id"], bill_to);
    assert_eq!(reply.json["series"]["printed_format"], "{SEQ}");

    // The entity page shows the series by client.
    let detail = admin
        .get(&format!("/api/v1/legal-entities/{entity_id}"))
        .await;
    let numbering = &detail.json["numbering"];
    assert_eq!(numbering["default"], Value::Null);
    assert_eq!(numbering["plain_next"], 1);
    assert_eq!(numbering["rows"].as_array().unwrap().len(), 1);
    let row = &numbering["rows"][0];
    assert_eq!(row["client"], "Client A");
    assert_eq!(row["bill_to"], "Client A Holding Ltd");
    assert_eq!(row["next"], 5);
    assert_eq!(
        row["used_for"],
        "Invoices to Client A billed to Client A Holding Ltd"
    );
    assert_eq!(row["idle"], false);
    assert_eq!(row["last"], Value::Null);

    // The Edit series page shows the preview.
    let page = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity_id}/series/{series_id}"
        ))
        .await;
    assert_eq!(page.status, 200);
    assert_eq!(page.json["next_seq"], 5);
    assert_eq!(page.json["preview"]["number"], "HOLD-5");
    assert_eq!(page.json["preview"]["printed"], "5");

    // Errors: a second series for the same client and Bill to; a format shared with another entity.
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{entity_id}/series"),
            json!({"client_id": client, "client_entity_id": bill_to, "number_format": "OTHER-{SEQ}", "next_seq_0": 1}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["fields"]["client_entity_id"],
        "This client already has a series for this Bill to: edit that one"
    );
    let other = new_entity(&admin, json!({"short_name": "Other Ltd"})).await;
    let other_id = other["billing_entity"]["id"].as_i64().unwrap();
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"client_id": client, "number_format": "HOLD-{SEQ}", "next_seq_0": 1}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply.json["fields"]["number_format"]
            .as_str()
            .unwrap()
            .contains("Numbers are unique across all invoices")
    );

    // Wrong inputs of the series form.
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"client_id": client, "number_format": "NO-SEQ", "next_seq_0": 1}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(reply.text().contains("A series for a client needs {SEQ}"));
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"client_id": client, "number_format": "AB-{SEQ}-{WEEK}", "next_seq_0": 1}),
        )
        .await;
    assert!(reply.text().contains("Unknown token(s): {WEEK}"));
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"client_id": client, "number_format": "AB-{SEQ}", "next_seq_0": 0}),
        )
        .await;
    assert!(reply.text().contains("Next {SEQ} must be 1 or more"));
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"number_format": "AB-{SEQ}"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["error"], "Choose a client");
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"client_id": client, "client_entity_id": 999999, "number_format": "X-{SEQ}", "next_seq_0": 1}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "That legal entity is not one of this client's"
    );

    // Next cannot go below the last number given, and offers "Use N" past it.
    app.write(move |tx| {
        let now = tx.now();
        for number in ["HOLD-5", "HOLD-6"] {
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_name, client_id, client_entity_id,
                     billing_entity_id, number_series_id, issue_date, due_date, status, created_by,
                     created_at, updated_at)
                 VALUES (?1, 'Client A', ?2, ?3, ?4, ?5, '2026-11-30', '2026-12-30', 'issued', 1, ?6, ?6)",
                params![number, client, bill_to, entity_id, series_id, now],
            )?;
        }
        Ok(())
    })
    .await;
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{entity_id}/series/{series_id}"),
            json!({"client_id": client, "client_entity_id": bill_to, "number_format": "HOLD-{SEQ}", "next_seq_0": 2}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply
            .text()
            .contains("Next {SEQ} must be above 6, the last number given in this series."),
        "{}",
        reply.text()
    );
    assert_eq!(reply.json["numbering_errors"][0]["use"], "7");

    // Drafts holding numbers from there on are named ("X to Y are already taken.").
    app.write(move |tx| {
        let now = tx.now();
        for (number, status) in [("HOLD-7", "draft"), ("HOLD-8", "draft")] {
            tx.execute(
                "INSERT INTO invoices (invoice_number, client_name, client_id, client_entity_id,
                     billing_entity_id, issue_date, due_date, status, created_by, created_at, updated_at)
                 VALUES (?1, 'Client A', ?2, ?3, ?4, '2026-11-30', '2026-12-30', ?5, 1, ?6, ?6)",
                params![number, client, bill_to, entity_id, status, now],
            )?;
        }
        Ok(())
    })
    .await;
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{entity_id}/series/{series_id}"),
            json!({"client_id": client, "client_entity_id": bill_to, "number_format": "HOLD-{SEQ}", "next_seq_0": 7}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply.text().contains("HOLD-7 to HOLD-8 are already taken."),
        "{}",
        reply.text()
    );
    assert_eq!(reply.json["numbering_errors"][0]["use"], "9");

    // Overlapping formats warn but can be saved.
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"client_id": client, "number_format": "HOLD-{SEQ}", "next_seq_0": 100}),
        )
        .await;
    assert_eq!(reply.status, 400, "same format is an error, not a warning");
    let reply = admin
        .post(
            &format!("/api/v1/legal-entities/{other_id}/series"),
            json!({"client_id": client, "number_format": "HOLD-{YY}{SEQ}", "next_seq_0": 100}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    assert!(
        reply.json["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["message"]
                .as_str()
                .unwrap()
                .contains("can make the same numbers as")),
        "{}",
        reply.text()
    );

    // Archive the first series, then open a new one for the same Bill to.
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{entity_id}/series/{series_id}"),
            json!({"client_id": client, "client_entity_id": bill_to, "number_format": "HOLD-{SEQ}", "printed_format": "{SEQ}", "next_seq_0": 10, "status": "archived"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["series"]["status"], "archived");
    let second = admin
        .post(
            &format!("/api/v1/legal-entities/{entity_id}/series"),
            json!({"client_id": client, "client_entity_id": bill_to, "number_format": "NEW-{SEQ}", "next_seq_0": 1}),
        )
        .await;
    assert_eq!(second.status, 201, "{}", second.text());
    // Restoring the archived one while another is active is refused.
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{entity_id}/series/{series_id}"),
            json!({"client_id": client, "client_entity_id": bill_to, "number_format": "HOLD-{SEQ}", "next_seq_0": 10, "status": "active"}),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply.text().contains("Archive the active series first"),
        "{}",
        reply.text()
    );

    // With Client legal entities off, the edit form keeps the Bill to the series was made for.
    disable(&app, &["client_entities"]).await;
    let page = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity_id}/series/{series_id}"
        ))
        .await;
    assert_eq!(page.json["client_entities_on"], false);
    assert_eq!(page.json["kept_bill_to"], "Client A Holding Ltd");
    let reply = admin
        .put(
            &format!("/api/v1/legal-entities/{entity_id}/series/{series_id}"),
            json!({"client_id": client, "number_format": "HOLD-{SEQ}", "printed_format": "{SEQ}", "next_seq_0": 10, "status": "archived"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["series"]["client_entity_id"], bill_to);
    let detail = admin
        .get(&format!("/api/v1/legal-entities/{entity_id}"))
        .await;
    assert_eq!(detail.json["numbering"]["client_entities_on"], false);
    let held_row = detail.json["numbering"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["series"]["id"] == series_id)
        .unwrap();
    assert_eq!(held_row["idle"], true);
    assert!(
        held_row["used_for"]
            .as_str()
            .unwrap()
            .starts_with("Archived:")
    );
    let waiting = detail.json["numbering"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["series"]["id"] == second.json["series"]["id"])
        .unwrap();
    assert!(
        waiting["used_for"]
            .as_str()
            .unwrap()
            .starts_with("None for now: made for invoices billed to")
    );

    // The default series is edited on the entity page, not the series page.
    disable(&app, &[]).await;
    let with_default = new_entity(
        &admin,
        json!({"short_name": "Default Ltd", "number_format": "DEF-{SEQ}"}),
    )
    .await;
    let default_entity = with_default["billing_entity"]["id"].as_i64().unwrap();
    let default_series = with_default["numbering"]["default"]["series"]["id"]
        .as_i64()
        .unwrap();
    let reply = admin
        .get(&format!(
            "/api/v1/legal-entities/{default_entity}/series/{default_series}"
        ))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json["error"],
        "The default series is edited on the entity page"
    );
}

#[tokio::test]
async fn client_legal_entities_are_managed_with_edit_rights() {
    let app = app().await;
    let admin = app.admin().await;
    let client_a = add_client(&app, "Client A", None).await;
    let client_b = add_client(&app, "Client B", None).await;
    let base_a = format!("/api/v1/clients/{client_a}/legal-entities");

    let list = admin.get(&base_a).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["client"]["name"], "Client A");
    assert_eq!(list.json["can_edit"], true);
    assert_eq!(list.json["entities"].as_array().unwrap().len(), 0);

    let new_page = admin.get(&format!("{base_a}/new")).await;
    assert_eq!(new_page.status, 200);
    assert_eq!(new_page.json["client"]["name"], "Client A");

    // Legal name is required; typed values come back on the error.
    let reply = admin
        .post(&base_a, json!({"legal_name": "", "vat_number": "KEEP-ME"}))
        .await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json["fields"]["legal_name"], "Legal name is required");

    let reply = admin
        .post(
            &base_a,
            json!({"legal_name": "New Entity GmbH", "country": "de", "vat_number": "DE123"}),
        )
        .await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    let entity = &reply.json["client_entity"];
    let entity_id = entity["id"].as_i64().unwrap();
    assert_eq!(entity["country"], "DE");
    assert_eq!(entity["label"], "New Entity GmbH · DE");
    assert_eq!(entity["is_active"], true);
    assert_eq!(entity["is_used"], false);
    let events = app.events().await;
    assert!(
        events
            .iter()
            .any(|(name, _)| name == "client_entity.created")
    );

    let page = admin.get(&format!("{base_a}/{entity_id}")).await;
    assert_eq!(page.status, 200);
    assert_eq!(page.json["entity"]["legal_name"], "New Entity GmbH");

    let reply = admin
        .put(
            &format!("{base_a}/{entity_id}"),
            json!({"legal_name": "Renamed GmbH", "status": "active"}),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json["client_entity"]["legal_name"], "Renamed GmbH");

    let reply = admin
        .post(&format!("{base_a}/{entity_id}/archive"), json!({}))
        .await;
    assert_eq!(reply.json["client_entity"]["status"], "archived");
    let reply = admin
        .post(&format!("{base_a}/{entity_id}/archive"), json!({}))
        .await;
    assert_eq!(reply.json["client_entity"]["status"], "active");

    // An entity of another client is 404.
    assert_eq!(
        admin
            .get(&format!(
                "/api/v1/clients/{client_b}/legal-entities/{entity_id}"
            ))
            .await
            .status,
        404
    );

    // Used entity cannot be deleted; an unused one can.
    let invoice = add_invoice(&app, "INV-1", None, client_b, None, None).await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET client_entity_id = ?1 WHERE id = ?2",
            params![entity_id, invoice],
        )?;
        Ok(())
    })
    .await;
    let reply = admin.delete(&format!("{base_a}/{entity_id}")).await;
    assert_eq!(reply.status, 409);
    assert_eq!(reply.json["error"], "Used on invoices, archive it instead");
    let other = admin
        .post(&base_a, json!({"legal_name": "Unused Ltd"}))
        .await;
    let unused_id = other.json["client_entity"]["id"].as_i64().unwrap();
    let reply = admin.delete(&format!("{base_a}/{unused_id}")).await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        admin.get(&format!("{base_a}/{unused_id}")).await.status,
        404
    );

    // Edit rights: a viewer sees the card but cannot open the edit pages; no access at all; edit rights.
    let viewer = app.with_permissions(&["view_clients"]).await;
    let list = viewer.get(&base_a).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json["can_edit"], false);
    assert_eq!(viewer.get(&format!("{base_a}/new")).await.status, 403);
    assert_eq!(
        viewer.get(&format!("{base_a}/{entity_id}")).await.status,
        403
    );
    assert_eq!(
        viewer
            .post(&base_a, json!({"legal_name": "X"}))
            .await
            .status,
        403
    );
    // Out of scope is "not found", the same as missing.
    let blind = app.with_permissions(&[]).await;
    assert_eq!(blind.get(&base_a).await.status, 404);
    let editor = app
        .with_permissions(&["view_clients", "edit_clients"])
        .await;
    assert_eq!(editor.get(&base_a).await.status, 200);
    assert_eq!(editor.get(&format!("{base_a}/new")).await.status, 200);
    let own = app
        .with_permissions(&["view_own_clients", "edit_own_clients"])
        .await;
    let own_client = add_client(&app, "Own Client", Some(own.user_id)).await;
    let other_client = add_client(&app, "Other Client", Some(editor.user_id)).await;
    assert_eq!(
        own.get(&format!("/api/v1/clients/{own_client}/legal-entities"))
            .await
            .status,
        200
    );
    assert_eq!(
        own.get(&format!("/api/v1/clients/{other_client}/legal-entities"))
            .await
            .status,
        404
    );
    let reply = own
        .post(
            &format!("/api/v1/clients/{other_client}/legal-entities"),
            json!({"legal_name": "X"}),
        )
        .await;
    assert_eq!(reply.status, 404);

    // Module off: the routes do not exist.
    disable(&app, &["client_entities"]).await;
    let reply = admin.get(&base_a).await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json["code"], "module_disabled");
    let _ = entity_id;
    let _ = client_b;
}

#[tokio::test]
async fn module_switches_turn_the_routes_off() {
    let app = app().await;
    let admin = app.admin().await;
    disable(&app, &["billing_entities"]).await;
    let reply = admin.get("/api/v1/legal-entities").await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json["code"], "module_disabled");
    assert_eq!(
        admin
            .post("/api/v1/legal-entities", json!({"short_name": "X"}))
            .await
            .status,
        403
    );
    disable(&app, &[]).await;
    assert_eq!(admin.get("/api/v1/legal-entities").await.status, 200);
}

#[tokio::test]
async fn client_entity_helpers_follow_the_old_rules() {
    let app = app().await;
    let admin = app.admin().await;
    let client = add_client(&app, "Client A", None).await;
    let entity = admin
        .post(
            &format!("/api/v1/clients/{client}/legal-entities"),
            json!({"legal_name": "Example Holding S.L.", "registration_number": "B12345678", "vat_number": "ESB12345678", "country": "ES", "address": "Calle Mayor 1", "email": "billing@example.test"}),
        )
        .await;
    let entity_id = entity.json["client_entity"]["id"].as_i64().unwrap();
    let second = admin
        .post(
            &format!("/api/v1/clients/{client}/legal-entities"),
            json!({"legal_name": "Example Trading Ltd", "country": "CY"}),
        )
        .await;
    let second_id = second.json["client_entity"]["id"].as_i64().unwrap();

    // Snapshot and label.
    let e = app
        .read(move |r| store::get_client_entity(r, client, entity_id))
        .await;
    assert_eq!(e.label(), "Example Holding S.L. · ES");
    assert_eq!(e.buyer_snapshot().vat_number, "ESB12345678");
    let lines = forms::buyer_lines(Some(&e.buyer_snapshot()));
    assert_eq!(
        lines,
        vec![
            ("Registration number".to_owned(), "B12345678".to_owned()),
            ("VAT".to_owned(), "ESB12345678".to_owned())
        ]
    );
    assert!(forms::buyer_lines(None).is_empty());

    // default_entity_id: latest invoice, archived skipped, only entity, none.
    let active = [entity_id, second_id].into_iter().collect();
    let by_client = [(7, Some(second_id))].into_iter().collect();
    assert_eq!(
        forms::default_entity_id(7, &active, &by_client),
        Some(second_id)
    );
    let by_client = [(7, None)].into_iter().collect();
    assert_eq!(forms::default_entity_id(7, &active, &by_client), None);
    let only = [entity_id].into_iter().collect();
    let by_client = [(7, Some(second_id))].into_iter().collect();
    assert_eq!(
        forms::default_entity_id(7, &only, &by_client),
        Some(entity_id)
    );
    let by_client = std::collections::BTreeMap::new();
    assert_eq!(
        forms::default_entity_id(7, &only, &by_client),
        Some(entity_id)
    );
    assert_eq!(forms::default_entity_id(7, &active, &by_client), None);

    // Client form context: latest invoice names the default; archived entities are not offered;
    // the draft's current entity is offered even when archived.
    let inv = add_invoice(&app, "T-1", None, client, Some(second_id), None).await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET issue_date = '2026-10-31' WHERE id = ?1",
            [inv],
        )?;
        Ok(())
    })
    .await;
    let ctx = app
        .read(move |r| forms::client_form_context(r, &[(1, client)], None, Some(client)))
        .await;
    assert!(ctx.client_entities_enabled);
    let data = ctx.client_entity_data.as_ref().unwrap();
    assert_eq!(data.by_client[&client.to_string()].len(), 2);
    assert_eq!(data.clients[&client.to_string()].name, "Client A");
    assert_eq!(
        data.clients[&client.to_string()].email,
        "billing@example.test"
    );
    assert_eq!(data.project_clients[&"1".to_owned()], client);
    assert_eq!(data.defaults[&"1".to_owned()], Some(second_id));

    app.write(move |tx| {
        tx.execute(
            "UPDATE client_entities SET status = 'archived' WHERE id = ?1",
            [entity_id],
        )?;
        Ok(())
    })
    .await;
    let ctx = app
        .read(move |r| forms::client_form_context(r, &[(1, client)], None, None))
        .await;
    let data = ctx.client_entity_data.as_ref().unwrap();
    let ids: Vec<i64> = data.by_client[&client.to_string()]
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, vec![second_id]);
    let current = app
        .read(move |r| {
            forms::client_form_context(
                r,
                &[(1, client)],
                Some((Some(1), client, Some(entity_id))),
                Some(client),
            )
        })
        .await;
    let data = current.client_entity_data.as_ref().unwrap();
    assert_eq!(data.current, Some(entity_id));
    assert!(
        data.by_client[&client.to_string()]
            .iter()
            .any(|e| e.id == entity_id)
    );

    // resolve_from_form_client: not this client; archived (unless its own draft).
    let other = add_client(&app, "Other Client", None).await;
    let bad = app
        .read(move |r| forms::resolve_from_form_client(r, Some(entity_id), other, None))
        .await;
    assert_eq!(
        bad.error,
        Some("The Bill to legal entity does not belong to the invoice's client")
    );
    let archived = app
        .read(move |r| forms::resolve_from_form_client(r, Some(entity_id), client, None))
        .await;
    assert_eq!(archived.error, Some("The Bill to legal entity is archived"));
    let kept = app
        .read(move |r| forms::resolve_from_form_client(r, Some(entity_id), client, Some(entity_id)))
        .await;
    assert!(kept.entity.is_some() && kept.error.is_none());
    let none = app
        .read(move |r| forms::resolve_from_form_client(r, None, client, None))
        .await;
    assert!(none.entity.is_none() && none.error.is_none());

    // apply_bill_to copies the buyer snapshot.
    let applied = forms::apply_bill_to(Some(&e));
    assert_eq!(applied.client_entity_id, Some(entity_id));
    assert_eq!(
        applied.buyer_snapshot.as_ref().unwrap().legal_name,
        "Example Holding S.L."
    );
    assert_eq!(forms::apply_bill_to(None).client_entity_id, None);

    // latest_choices: later invoice wins; a client without invoices is absent.
    let inv2 = add_invoice(&app, "T-2", None, client, None, None).await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE invoices SET issue_date = '2026-11-30' WHERE id = ?1",
            [inv2],
        )?;
        Ok(())
    })
    .await;
    let latest = app
        .read(move |r| forms::latest_choices(r, &[client, 999]))
        .await;
    assert_eq!(latest[&client], None);
    assert!(!latest.contains_key(&999));

    // Module off: an empty context.
    disable(&app, &["client_entities"]).await;
    let ctx = app
        .read(move |r| forms::client_form_context(r, &[(1, client)], None, None))
        .await;
    assert!(!ctx.client_entities_enabled);
    assert!(ctx.client_entity_data.is_none());
}

#[tokio::test]
async fn preview_pdf_needs_an_invoice_and_prints_the_visual_layout() {
    let app = app().await;
    let admin = app.admin().await;
    let record = new_entity(
        &admin,
        json!({"short_name": "Acme Ltd", "legal_name": "ACME LTD", "address": "Example Street 1", "vat_number": "GB123"}),
    )
    .await;
    let entity_id = record["billing_entity"]["id"].as_i64().unwrap();
    let client = add_client(&app, "Client A", None).await;

    // No invoice yet: the Visual layout needs a real invoice.
    let reply = admin
        .get(&format!("/api/v1/legal-entities/{entity_id}/preview-pdf"))
        .await;
    assert_eq!(reply.status, 409);
    assert_eq!(reply.json["code"], "no_invoice");
    assert_eq!(
        reply.json["error"],
        "Create an invoice first: the Visual layout is previewed on a real invoice."
    );

    // An invoice of the entity with a line and a 20% tax.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoices (invoice_number, client_name, client_id, billing_entity_id,
                 issue_date, due_date, subtotal, tax_rate, tax_amount, total_amount, currency_code,
                 status, created_by, created_at, updated_at)
             VALUES ('ACME-1', 'Client A', ?1, ?2, '2026-11-30', '2026-12-30', 1000000, 200000, 200000,
                 1200000, 'EUR', 'draft', 1, ?3, ?3)",
            params![client, entity_id, now],
        )?;
        let invoice_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, kind, created_at)
             VALUES (?1, 'Work', 10000, 1000000, 1000000, 'manual', ?2)",
            params![invoice_id, now],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .get(&format!("/api/v1/legal-entities/{entity_id}/preview-pdf"))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(&reply.body[..5], b"%PDF-");
    assert!(
        reply
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains("application/pdf")
    );

    // An HTML template prints its own HTML and CSS.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoice_html_templates (name, html, created_at, updated_at)
             VALUES ('My template', '<p>Hi {{ buyer.name }}</p>', ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    app.write(move |tx| {
        tx.execute(
            "UPDATE billing_entities SET pdf_template = 'html:1' WHERE id = ?1",
            [entity_id],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity_id}/preview-pdf?template=html:1"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(&reply.body[..5], b"%PDF-");

    // A broken HTML template names the line and the hint.
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoice_html_templates (name, html, created_at, updated_at)
             VALUES ('Broken', '<p>{% if x %}</p>', ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    let bad = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity_id}/preview-pdf?template=html:2"
        ))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.text());
    assert_eq!(bad.json["code"], "validation_error");
}

/// HTML (`html:<id>`) and built-in (`builtin:<name>`) templates print without any invoice.
#[tokio::test]
async fn html_template_preview_prints_the_chosen_template() {
    let app = app().await;
    let admin = app.admin().await;
    let record = new_entity(
        &admin,
        json!({"short_name": "Acme Ltd", "legal_name": "ACME LTD"}),
    )
    .await;
    let entity_id = record["billing_entity"]["id"].as_i64().unwrap();
    app.write(move |tx| {
        let now = tx.now();
        tx.execute(
            "INSERT INTO invoice_html_templates (name, html, created_at, updated_at)
             VALUES ('My template', '<p>Hi {{ buyer.name }}</p>', ?1, ?1)",
            [now],
        )?;
        Ok(())
    })
    .await;
    let reply = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity_id}/preview-pdf?template=html:1"
        ))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(&reply.body[..5], b"%PDF-");

    let builtin = admin
        .get(&format!(
            "/api/v1/legal-entities/{entity_id}/preview-pdf?template=builtin:simple"
        ))
        .await;
    assert_eq!(builtin.status, 200, "{}", builtin.text());
    assert_eq!(&builtin.body[..5], b"%PDF-");
}
